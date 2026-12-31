//! The unsaved period choice. Both field and last paint use one W1 Combo.
use super::rows;
use crate::page::{Effect, Label, View};
use car_platform::ui::{
    Point, Rect,
    dpi::Dpi,
    screen::{Monitor, Screens},
    window::{Event, Pointer, Press},
};
use car_ui::{
    access::{self, Act, Said},
    combo::{Combo, Command, DropList, Event as Pick},
    controls::{By, Control, Input, Key, Where},
    layout::{Edges, Kind, Measuring, Place, Style, Widths},
    scroll::Wheel,
    theme::{Role, Token},
    tree::{NodeId, Paint, Widget},
};
use std::{cell::RefCell, rc::Rc};

const NAME: &str = "stats.period";
#[derive(Default)]
pub(super) struct Period {
    choice: usize,
    field: Option<NodeId>,
    combo: Option<Rc<RefCell<Combo>>>,
    focused: bool,
    pointer_focus: bool,
    access: Vec<Act>,
}
struct Field(String, Rc<RefCell<Combo>>);
impl Widget for Field {
    fn combo(&self) -> Option<car_ui::combo::Shared> {
        Some(self.1.clone())
    }
    fn name(&self) -> &str {
        &self.0
    }
    fn said(&self) -> Said<'_> {
        let combo = self.1.borrow();
        let mut said = Said::new(access::Role::Combo, self.name());
        said.focus = access::Focus::Can;
        said.opened = combo.said().opened;
        said.value = access::Value::Text(combo.value().to_owned().into(), access::Edit::ReadOnly);
        said
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        self.1.borrow().height(m, width)
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        self.1.borrow().widths(m)
    }
    fn overhang(&self) -> f32 {
        4.
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        self.1.borrow().paint(p, r)
    }
}
// Page::View has no HWND. Clip the non-activating drop to the page and
// paint it last. All three items use DropList's regular hit rectangles.
struct Drop(Rc<RefCell<Combo>>);
impl Widget for Drop {
    fn overhang(&self) -> f32 {
        if self.0.borrow().position().is_some() {
            2048.
        } else {
            0.
        }
    }
    fn paint(&self, p: &Paint<'_, '_>, _: Rect) {
        let c = self.0.borrow();
        if c.owner.is_some() {
            return;
        }
        let Some(d) = c.position() else { return };
        let (alpha, rise) = c.frame(p.clock);
        if alpha == 0 {
            return;
        }
        let by = Point::new(
            d.card.x as f32 / d.scale,
            (d.card.y + rise) as f32 / d.scale,
        );
        p.painter
            .moved(by, |a| a.faded(alpha as f32 / 255., |_| c.paint_list(p)))
    }
}
impl Period {
    pub fn build(&mut self, v: &mut View<'_>, parent: NodeId) {
        self.focused = false;
        self.pointer_focus = false;
        self.access.clear();
        let top = rows::group(
            v,
            parent,
            Style::of(Kind::Row {
                gap: 12. + 3. / v.room.scale,
                place: Place::Centre,
            })
            .pad(Edges {
                bottom: 12. + 3. / v.room.scale,
                ..Default::default()
            }),
        );
        let name = v.word(NAME);
        v.tree
            .add(
                top,
                Style::default(),
                Some(Box::new(Label::new(&name, Role::Body, Token::Ink))),
            )
            .unwrap();
        let mut c = Combo::new(
            &name,
            ["stats.days7", "stats.days30", "stats.all"]
                .map(|k| v.word(k))
                .to_vec(),
            Some(self.choice),
        );
        c.locale = v.locale.to_owned();
        let wide = 180f32.max(c.widths(&v.measure).ideal);
        let shared = Rc::new(RefCell::new(c));
        let field = v
            .tree
            .add(
                top,
                Style::default().least(wide, 0.).widest(wide),
                Some(Box::new(Field(name, shared.clone()))),
            )
            .unwrap();
        v.nodes.name(NAME, field);
        v.nodes.stops.push(field);
        self.field = Some(field);
        self.combo = Some(shared);
    }
    pub fn overlay(&self, v: &mut View<'_>, parent: NodeId) {
        v.tree
            .add(
                parent,
                Style::default(),
                Some(Box::new(Drop(self.combo.clone().unwrap()))),
            )
            .unwrap();
    }
    fn arrange(v: &View<'_>, id: NodeId, c: &mut Combo) {
        let work = v.tree.pixels(v.host);
        let monitor = Monitor {
            whole: work,
            work,
            first: true,
            dpi: Dpi::new((96. * v.room.scale).round() as u32),
        };
        let line = v
            .measure
            .measure
            .font_height(Role::Body.style(v.measure.text));
        let widest = c
            .items()
            .iter()
            .map(|t| {
                Label::new(t, Role::Body, Token::Ink)
                    .widths(&v.measure)
                    .ideal
            })
            .fold(0., f32::max);
        if let Some(d) = DropList::place(
            &Screens(vec![monitor]),
            v.tree.pixels(id),
            v.room.flow,
            3,
            10,
            line,
            widest,
        ) {
            c.arrange(d)
        }
    }
    pub fn access(&mut self, act: Act) {
        self.access.push(act)
    }
    pub fn update(&mut self, v: &mut View<'_>) {
        let id = self.field.unwrap();
        let focus = v.nodes.focused == Some(id);
        if self.focused == focus && self.access.is_empty() {
            return;
        }
        let mut c = self.combo.as_ref().unwrap().borrow_mut();
        if self.focused != focus {
            self.focused = focus;
            let by = if std::mem::take(&mut self.pointer_focus) {
                By::Pointer
            } else {
                By::Keyboard
            };
            c.handle(
                where_at(v, id),
                if focus { Input::Focus(by) } else { Input::Blur },
            );
        }
        for a in self.access.drain(..) {
            if c.perform(v.clock, a, None) == Some(Pick::Opened) {
                Self::arrange(v, id, &mut c)
            }
        }
        v.tree.mark(v.host)
    }
    pub fn perform(
        &mut self,
        a: Act,
        item: Option<usize>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) {
        let Some(c) = &self.combo else { return };
        if let Some(Pick::Changed(i) | Pick::Picked(i)) = c.borrow_mut().perform(v.clock, a, item)
            && self.choice != i
        {
            self.choice = i;
            out.push(Effect::Period([Some(7), Some(30), None][i]));
        }
        v.tree.mark(v.host);
    }
    pub fn input(&mut self, event: &Event, v: &mut View<'_>, out: &mut Vec<Effect>) -> bool {
        let id = self.field.unwrap();
        let at = where_at(v, id);
        let clock = v.clock;
        let mut c = self.combo.as_ref().unwrap().borrow_mut();
        let open = c.is_open();
        let mut taken = true;
        let field = at.rect;
        let hit = |pt: Point| field.contains(pt) && v.tree.rect(v.host).contains(pt);
        let drop = c.position().filter(|_| open);
        let cursor = |p: Point| {
            (
                (p.x * v.room.scale).round() as i32,
                (p.y * v.room.scale).round() as i32,
            )
        };
        let local = |pt: Point| {
            let d = drop?;
            let pos = Point::new(
                pt.x - d.card.x as f32 / d.scale,
                pt.y - (d.card.y + c.frame(clock).1) as f32 / d.scale,
            );
            Rect::new(0., 0., d.card.w as f32 / d.scale, d.card.h as f32 / d.scale)
                .contains(pos)
                .then_some(pos)
        };
        let result = match *event {
            Event::Pointer(Pointer::Down {
                at: p,
                press: Press::Left,
                ..
            }) if hit(p) => {
                self.pointer_focus = true;
                out.push(Effect::Focus(NAME));
                c.handle(at, Input::Down(p)).event
            }
            Event::Pointer(Pointer::Down { at: p, .. }) if open => {
                if let Some(pt) = local(p) {
                    c.pointer_at(clock, at.flow, Input::Down(pt), cursor(p))
                } else {
                    c.close(clock, false)
                }
            }
            Event::Pointer(Pointer::Up {
                at: p,
                press: Press::Left,
            }) if open || hit(p) => {
                if let Some(pt) = local(p) {
                    c.pointer_at(clock, at.flow, Input::Up(pt), cursor(p))
                } else {
                    c.handle(at, Input::Up(p)).event
                }
            }
            Event::Pointer(Pointer::Moved(p)) => {
                if let Some(pt) = local(p) {
                    c.pointer_at(clock, at.flow, Input::Move(pt), cursor(p))
                } else {
                    if open {
                        c.pointer(clock, at.flow, Input::Leave);
                    }
                    let r = c.handle(at, Input::Move(p));
                    if !open && r.change.is_none() {
                        return false;
                    }
                    taken = open || hit(p);
                    r.event
                }
            }
            Event::Pointer(Pointer::Wheel {
                notches,
                across: false,
                ..
            }) if open => {
                c.wheel((notches * 120.).round() as i32, Wheel::system());
                None
            }
            Event::Focus(false) | Event::Uncaptured => {
                taken = false;
                c.handle(at, Input::Lost);
                c.close(clock, false)
            }
            Event::Pointer(Pointer::Left) => {
                taken = false;
                c.handle(at, Input::Leave).event
            }
            Event::Text(ch) if open || v.nodes.focused == Some(id) => {
                if ch == ' ' {
                    return true;
                }
                c.command(clock, Command::Letter(ch))
            }
            Event::Key(k) if k.down && (open || v.nodes.focused == Some(id)) => match k.code {
                9 if open => {
                    taken = false;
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
                0x73 => c.command(clock, Command::F4),
                38 | 40 if k.held.alt => c.command(clock, Command::AltArrow),
                33 | 34 => c.command(clock, Command::Page(k.code == 34)),
                code => {
                    let key = match code {
                        13 if open => Key::Enter,
                        27 if open => Key::Escape,
                        32 => Key::Space,
                        35 => Key::End,
                        36 => Key::Home,
                        37 => Key::Left,
                        38 => Key::Up,
                        39 => Key::Right,
                        40 => Key::Down,
                        _ => return false,
                    };
                    c.handle(at, Input::KeyDown(key)).event
                }
            },
            _ => return false,
        };
        match result {
            Some(Pick::Opened) => Self::arrange(v, id, &mut c),
            Some(Pick::Changed(i) | Pick::Picked(i)) if self.choice != i => {
                self.choice = i;
                out.push(Effect::Period([Some(7), Some(30), None][i]))
            }
            _ => {}
        }
        v.tree.mark(v.host);
        taken
    }
}
fn where_at<'a>(v: &View<'a>, id: NodeId) -> Where<'a> {
    Where {
        clock: v.clock,
        rect: v.tree.rect(id),
        flow: v.room.flow,
        scale: v.room.scale,
    }
}
