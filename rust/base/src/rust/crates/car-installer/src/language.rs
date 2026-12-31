//! The Welcome field and its drop list share one Combo. The client,
//! including both cards, is the available work area for the list.
use crate::{view::View, window::Action::Language};
use car_platform::ui::{
    Pixels, Point, Rect,
    dpi::Dpi,
    frame::Bounds,
    screen::{Monitor, Screens},
    to_pixels,
    window::{Event, Pointer, Press},
};
use car_ui::{
    access::{self, Chosen, Focus, Key, Node, Role, Said},
    clock::Clock,
    combo::{Combo, Command, DropList},
    controls::Input,
    layout::Measuring,
    scroll::Wheel,
    theme::{Role as Face, Token},
    tree::{Change, Label, Paint, Widget},
};

// List rows have their own stable keys outside the tree's node indices.
const ROW: u64 = u64::MAX - 0xffff;
pub(crate) fn item(key: Key) -> Option<usize> {
    let index = key.0.checked_sub(ROW)?;
    (index < car_words::l10n::OFFERED.len() as u64).then_some(index as usize)
}
impl View {
    pub(crate) fn measure_list(&self, m: Measuring<'_>) -> Option<DropList> {
        let id = self.node(Language)?;
        let field = self.tree.get::<Combo>(id)?;
        let r = self.room;
        let area = Pixels::new(0, 0, r.width, r.height);
        let screens = Screens(vec![Monitor {
            whole: area,
            work: area,
            dpi: Dpi::new((r.scale * 96.).round() as u32),
            first: true,
        }]);
        let width = field
            .items()
            .iter()
            .map(|name| Label::new(name, Face::Body, Token::Ink).widths(&m).ideal)
            .fold(0., f32::max);
        DropList::place(
            &screens,
            self.tree.pixels(id),
            r.flow,
            field.items().len(),
            8,
            m.measure.font_height(Face::Body.style(m.text)),
            width,
        )
    }
    pub(crate) fn update_list(&mut self) {
        if let (Some(id), Some(place)) = (self.node(Language), self.list) {
            self.tree.change::<Combo>(id, |field| {
                if field.is_open() && field.position().is_none() {
                    field.arrange(place)
                }
                Some(Change::Look)
            });
            self.tree.change_all(Change::Look)
        }
    }
    pub(crate) fn paint_list(&mut self, p: &Paint<'_, '_>) {
        let Some(field) = self
            .node(Language)
            .and_then(|id| self.tree.get::<Combo>(id))
        else {
            return;
        };
        let Some(d) = field.position() else { return };
        let ((alpha, rise), moving) = p.clock.asks(|| field.frame(p.clock));
        if alpha > 0 {
            let at = Point::new(
                d.card.x as f32 / d.scale,
                (d.card.y + rise) as f32 / d.scale,
            );
            p.painter.shifted(at, |painter| {
                painter.faded(f32::from(alpha) / 255., |painter| {
                    field.paint_list(&Paint { painter, ..*p })
                })
            });
        }
        if moving {
            self.tree.change_all(Change::Look)
        }
    }
    pub(crate) fn read_list<'a>(
        &'a self,
        c: &Clock,
        nodes: &mut Vec<Node<'a>>,
        focus: &mut Option<Key>,
    ) {
        let Some(id) = self.node(Language) else {
            return;
        };
        let Some(field) = self.tree.get::<Combo>(id).filter(|f| f.is_open()) else {
            return;
        };
        let Some(d) = field.position() else { return };
        let pixel = |n| to_pixels(n, d.scale);
        let rect = |r: Rect| {
            Pixels::new(
                d.card.x + pixel(r.x),
                d.card.y + pixel(r.y),
                pixel(r.w),
                pixel(r.h),
            )
        };
        let mut rows = vec![];
        for (i, name) in field.items().iter().enumerate() {
            let at = rect(d.item(i, field.offset(c)));
            let key = Key(ROW + i as u64);
            let mut said = Said::new(Role::Row, name);
            said.chosen = Some(if field.selected() == Some(i) {
                Chosen::Yes
            } else {
                Chosen::No
            });
            said.press = Some(access::Press);
            said.focus = Focus::Can;
            if field.highlight() == i {
                *focus = Some(key)
            }
            rows.push(Node {
                key,
                parent: Some(id.key()),
                said,
                at,
                shown: at.common(rect(d.column)),
                scroll: None,
            })
        }
        if let Some(index) = nodes.iter().position(|n| n.key == id.key()) {
            nodes.splice(index + 1..index + 1, rows);
        }
    }
    /// Handle list input before testing the controls underneath. An
    /// outside press dismisses the list and cannot click through.
    pub(crate) fn list_event(
        &mut self,
        event: &Event,
        c: &Clock,
        wheel: Wheel,
        focused: bool,
    ) -> Option<Option<bool>> {
        let id = self.node(Language)?;
        let field = self.tree.get::<Combo>(id)?;
        let open = field.is_open();
        if !open && !focused {
            return None;
        }
        let flow = self.room.flow;
        let mut capture = None;
        let command = match *event {
            Event::Key(k) if k.down && k.code == 115 && !k.held.alt => Some(Command::F4),
            Event::Key(k) if k.down && k.held.alt && matches!(k.code, 38 | 40) => {
                Some(Command::AltArrow)
            }
            Event::Key(k) if k.down && matches!(k.code, 33 | 34) => {
                Some(Command::Page(k.code == 34))
            }
            Event::Text(ch) if !ch.is_control() && ch != ' ' => Some(Command::Letter(ch)),
            _ => None,
        };
        if let Some(cmd) = command {
            self.tree.change::<Combo>(id, |field| {
                field.command(c, cmd);
                Some(Change::Look)
            });
        } else if open {
            let d = field.position()?;
            let local = |p: Point| {
                Point::new(
                    p.x - d.card.x as f32 / d.scale,
                    p.y - d.card.y as f32 / d.scale,
                )
            };
            let input = match *event {
                Event::Pointer(Pointer::Moved(p)) => Input::Move(local(p)),
                Event::Pointer(Pointer::Down {
                    at,
                    press: Press::Left,
                    ..
                }) => {
                    let p = local(at);
                    if !Rect::new(0., 0., d.card.w as f32 / d.scale, d.card.h as f32 / d.scale)
                        .contains(p)
                    {
                        self.tree.change::<Combo>(id, |field| {
                            field.outside(c, true);
                            Some(Change::Look)
                        });
                        self.update_list();
                        return Some(Some(false));
                    }
                    capture = Some(true);
                    Input::Down(p)
                }
                Event::Pointer(Pointer::Up {
                    at,
                    press: Press::Left,
                }) => {
                    capture = Some(false);
                    Input::Up(local(at))
                }
                Event::Pointer(Pointer::Wheel {
                    notches,
                    across: false,
                    ..
                }) => {
                    self.tree.change::<Combo>(id, |field| {
                        field.wheel((notches * 120.) as i32, wheel);
                        Some(Change::Look)
                    });
                    self.update_list();
                    return Some(None);
                }
                Event::Pointer(Pointer::Left) => Input::Leave,
                Event::Focus(false)
                | Event::Key(car_platform::ui::window::Key {
                    code: 9,
                    down: true,
                    ..
                }) => {
                    self.tree.change::<Combo>(id, |field| {
                        field.close(
                            c,
                            matches!(event,Event::Key(k) if !k.held.alt && !k.held.control),
                        );
                        Some(Change::Look)
                    });
                    self.update_list();
                    return None;
                }
                _ => return None,
            };
            self.tree.change::<Combo>(id, |field| {
                field.pointer(c, flow, input);
                Some(Change::Look)
            });
        } else {
            return None;
        }
        self.update_list();
        Some(capture)
    }
}
