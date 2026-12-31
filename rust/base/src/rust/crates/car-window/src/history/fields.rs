//! A SoftCombo stays focused while the non-activating list takes keys and pointer input.
use super::*;
use car_platform::ui::{
    Pixels, Point, Rect,
    dpi::Dpi,
    screen::{Monitor, Screens},
    window::{Pointer, Press},
};
use car_ui::{
    access,
    clock::Clock,
    combo::{Combo, Command, DropList, Event as Pick},
    controls::{By, Control, Input, Where},
    layout::{Measuring, Widths},
    scroll::Wheel,
    tree::{Paint, Room, Tree},
};
use std::{cell::RefCell, rc::Rc};

type Shared = Rc<RefCell<Combo>>;
struct Face {
    combo: Shared,
    name: String,
}
impl Widget for Face {
    fn combo(&self) -> Option<Shared> {
        Some(self.combo.clone())
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn said(&self) -> access::Said<'_> {
        let c = self.combo.borrow();
        let mut a = access::Said::new(access::Role::Combo, &self.name);
        a.focus = access::Focus::Can;
        a.opened = c.said().opened;
        a.value = access::Value::Text(c.value().to_owned().into(), access::Edit::ReadOnly);
        a
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        self.combo.borrow().widths(m)
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        self.combo.borrow().height(m, width)
    }
    fn overhang(&self) -> f32 {
        self.combo.borrow().overhang()
    }
    fn paint(&self, p: &Paint<'_, '_>, rect: Rect) {
        self.combo.borrow().paint(p, rect)
    }
}
struct Drops {
    fields: Vec<Shared>,
    reach: f32,
}
impl Widget for Drops {
    fn overhang(&self) -> f32 {
        self.reach
    }
    fn paint(&self, p: &Paint<'_, '_>, _: Rect) {
        for f in &self.fields {
            let c = f.borrow();
            if c.owner.is_some() {
                continue;
            }
            let Some(drop) = c.position() else { continue };
            let (alpha, rise) = c.frame(p.clock);
            if alpha == 0 {
                continue;
            }
            let at = Point::new(
                drop.card.x as f32 / drop.scale,
                (drop.card.y + rise) as f32 / drop.scale,
            );
            p.painter.faded(alpha as f32 / 255., |paint| {
                paint.shifted(at, |painter| c.paint_list(&Paint { painter, ..*p }))
            });
        }
    }
}
#[derive(Default, Clone, Copy)]
struct FaceMetrics {
    line: f32,
    widest: f32,
}
#[derive(Default)]
pub(super) struct Fields {
    metrics: Vec<FaceMetrics>,
    ids: Vec<NodeId>,
    combos: Vec<Shared>,
    overlay: Option<NodeId>,
    focus: Option<usize>,
    hover: Option<usize>,
    pub capture: bool,
}
pub(super) fn fixed(width: f32) -> Style {
    Style::default().least(width, 0.).widest(width)
}
pub(super) fn width(c: &Combo, m: Measuring<'_>, least: f32) -> f32 {
    least.max(c.choice_width(&m))
}
impl Fields {
    pub fn add(&mut self, tree: &mut Tree, row: NodeId, c: Combo, width: f32) -> NodeId {
        let name = c.name().to_owned();
        let combo = Rc::new(RefCell::new(c));
        let face = Face {
            name,
            combo: combo.clone(),
        };
        let id = tree.add(row, fixed(width), Some(Box::new(face))).unwrap();
        self.ids.push(id);
        self.combos.push(combo);
        self.metrics.push(FaceMetrics::default());
        id
    }
    pub fn measure(&mut self, m: Measuring<'_>) {
        for (metrics, c) in self.metrics.iter_mut().zip(&self.combos) {
            let widths = c.borrow().widths(&m);
            metrics.line = m.measure.font_height(Role::Body.style(m.text));
            metrics.widest = widths.ideal - widths.least;
        }
    }
    pub fn mount(&mut self, t: &mut Tree, host: NodeId, room: Room) {
        let reach = room.width.max(room.height) as f32 / room.scale;
        self.overlay = t.add(
            host,
            Style::default(),
            Some(Box::new(Drops {
                fields: self.combos.clone(),
                reach,
            })),
        );
    }
    pub fn combo(&self, i: usize) -> std::cell::RefMut<'_, Combo> {
        self.combos[i].borrow_mut()
    }
    pub fn id(&self, i: usize) -> NodeId {
        self.ids[i]
    }
    pub fn index(&self, id: Option<NodeId>) -> Option<usize> {
        self.ids.iter().position(|k| Some(*k) == id)
    }
    fn opened(&self) -> Option<usize> {
        self.combos.iter().position(|c| c.borrow().is_open())
    }
    fn mark(&self, t: &mut Tree, i: usize) {
        t.mark(self.ids[i]);
        if let Some(id) = self.overlay {
            t.mark(id)
        }
    }
    pub fn focus(&mut self, t: &mut Tree, room: Room, clock: &Clock, id: Option<NodeId>) {
        let focus = self.index(id);
        if self.focus == focus {
            return;
        }
        for (i, input) in [
            (self.focus, Input::Blur),
            (focus, Input::Focus(By::Keyboard)),
        ] {
            if let Some(i) = i {
                let at = Where {
                    clock,
                    flow: room.flow,
                    scale: room.scale,
                    rect: t.rect(self.ids[i]),
                };
                self.combo(i).handle(at, input);
                self.mark(t, i)
            }
        }
        self.focus = focus
    }
    pub fn arrange(&self, t: &mut Tree, room: Room, i: usize) {
        let mut c = self.combo(i);
        if !c.is_open() {
            return;
        }
        let work = Pixels::new(0, 0, room.width, room.height);
        let screens = Screens(vec![Monitor {
            whole: work,
            work,
            dpi: Dpi::new((96. * room.scale).round() as u32),
            first: true,
        }]);
        let FaceMetrics { line, widest } = self.metrics[i];
        if let Some(d) = DropList::place(
            &screens,
            t.pixels(self.ids[i]),
            room.flow,
            c.items().len(),
            10,
            line,
            widest,
        ) {
            c.arrange(d)
        }
        drop(c);
        self.mark(t, i)
    }
    pub fn access(&self, t: &mut Tree, room: Room, clock: &Clock, i: usize, act: access::Act) {
        self.combo(i).perform(clock, act, None);
        self.arrange(t, room, i);
        self.mark(t, i);
    }
    pub fn route(
        &mut self,
        t: &mut Tree,
        room: Room,
        clock: &Clock,
        e: &Event,
        focused: Option<NodeId>,
    ) -> (bool, Option<(usize, Pick)>, Option<NodeId>) {
        let opened = self.opened();
        let hit = |p| self.ids.iter().position(|&id| t.rect(id).contains(p));
        let field = match *e {
            Event::Pointer(
                Pointer::Down { at, .. } | Pointer::Moved(at) | Pointer::Up { at, .. },
            ) => hit(at),
            Event::Pointer(_) => None,
            _ => self.index(focused),
        };
        if matches!(e, Event::Pointer(Pointer::Moved(_) | Pointer::Left)) && self.hover != field {
            if let Some(i) = self.hover {
                let at = Where {
                    clock,
                    rect: t.rect(self.ids[i]),
                    scale: room.scale,
                    flow: room.flow,
                };
                self.combo(i).handle(at, Input::Leave);
                t.mark(self.ids[i]);
            }
            self.hover = field
        }
        let Some(i) = opened.or(field) else {
            return (false, None, None);
        };
        let id = self.ids[i];
        let at = Where {
            clock,
            rect: t.rect(id),
            scale: room.scale,
            flow: room.flow,
        };
        let mut focus = None;
        let mut used = true;
        let mut capture = self.capture;
        let mut c = self.combo(i);
        let event = match *e {
            Event::Focus(false) | Event::Uncaptured | Event::Seen(false) => {
                capture = false;
                used = false;
                c.close(clock, false)
            }
            Event::Key(k) if k.down => match k.code {
                9 if opened.is_some() => {
                    used = false;
                    // To another page the choice does not go along (SoftCombo.cs:393).
                    c.command(
                        clock,
                        if k.held.control || k.held.alt {
                            Command::Outside
                        } else {
                            Command::Tab
                        },
                    )
                }
                115 => c.command(clock, Command::F4),
                38 | 40 if k.held.alt => c.command(clock, Command::AltArrow),
                33 | 34 => c.command(clock, Command::Page(k.code == 34)),
                code => {
                    if let Some(k) = table::key_code(code) {
                        let r = c.handle(at, Input::KeyDown(k));
                        used = r.taken;
                        r.event
                    } else {
                        return (false, None, None);
                    }
                }
            },
            Event::Text(ch) if ch != ' ' => c.command(clock, Command::Letter(ch)),
            Event::Pointer(Pointer::Wheel {
                notches,
                across: false,
                ..
            }) if opened.is_some() => {
                c.wheel((notches * 120.).round() as i32, Wheel::system());
                None
            }
            Event::Pointer(
                p @ (Pointer::Down { at: point, .. }
                | Pointer::Moved(point)
                | Pointer::Up { at: point, .. }),
            ) => {
                let down = matches!(p, Pointer::Down { .. });
                if down
                    && matches!(
                        p,
                        Pointer::Down {
                            press: Press::Left,
                            ..
                        }
                    )
                    && field == Some(i)
                {
                    focus = Some(id);
                    c.handle(at, Input::Down(point)).event
                } else if let Some(d) = c.position().filter(|_| c.is_open()) {
                    let (x, y) = (
                        (point.x * room.scale).round() as i32,
                        (point.y * room.scale).round() as i32,
                    );
                    let local = Point::new(
                        (x - d.card.x) as f32 / d.scale,
                        (y - d.card.y - c.frame(clock).1) as f32 / d.scale,
                    );
                    let inside =
                        Rect::new(0., 0., d.card.w as f32 / d.scale, d.card.h as f32 / d.scale)
                            .contains(local);
                    if down
                        && (!inside
                            || !matches!(
                                p,
                                Pointer::Down {
                                    press: Press::Left,
                                    ..
                                }
                            ))
                    {
                        capture = false;
                        c.close(clock, false)
                    } else if inside || capture {
                        let input = match p {
                            Pointer::Down { .. } => {
                                capture = true;
                                Input::Down(local)
                            }
                            Pointer::Up {
                                press: Press::Left, ..
                            } => {
                                capture = false;
                                Input::Up(local)
                            }
                            _ => Input::Move(local),
                        };
                        c.pointer_at(clock, room.flow, input, (x, y))
                    } else {
                        if matches!(p, Pointer::Up { .. }) {
                            c.handle(at, Input::Up(point));
                        }
                        c.pointer(clock, room.flow, Input::Leave)
                    }
                } else {
                    let input = match p {
                        Pointer::Moved(p) => Input::Move(p),
                        Pointer::Up {
                            press: Press::Left, ..
                        } => Input::Up(point),
                        _ => return (false, None, None),
                    };
                    c.handle(at, input).event
                }
            }
            _ => return (false, None, None),
        };
        drop(c);
        self.capture = capture && self.combo(i).is_open();
        if event == Some(Pick::Opened) {
            self.arrange(t, room, i)
        }
        self.mark(t, i);
        (used, event.map(|event| (i, event)), focus)
    }
}
