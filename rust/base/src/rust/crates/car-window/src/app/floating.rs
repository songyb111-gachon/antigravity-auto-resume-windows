//! Owned, nonactivating pictures. Geometry is in screen pixels until events
//! enter the same page route used by the offscreen job.
mod tips;

use super::*;
use crate::pages::pending;
use car_ui::{
    combo::{DropList, Layer, Shared, layer},
    tree::{NodeId, Tree, Widget},
};
use ui::{
    Point, Rect,
    frame::{Bounds, Edges},
    popup,
    window::{Pointer, Press},
};

pub(super) fn combo(tree: &Tree) -> Option<(NodeId, Shared)> {
    let mut active = None;
    tree.walk(|node| {
        if let Some(c) = node.widget.and_then(Widget::combo)
            && c.borrow().is_open()
        {
            active = Some((node.id, c))
        }
    });
    active
}

fn screen(mut r: Pixels, (x, y): (i32, i32)) -> Pixels {
    r.x += x;
    r.y += y;
    r
}
pub(super) fn place(
    screens: &Screens,
    field: Pixels,
    room: Room,
    count: usize,
    line: f32,
    widest: f32,
) -> Option<DropList> {
    let mut monitor = *screens.of(field)?;
    // The controls include Windows text scaling in their effective DPI.
    monitor.dpi = Dpi::new((96. * room.scale).round() as u32);
    DropList::place(
        &Screens(vec![monitor]),
        field,
        room.flow,
        count,
        10,
        line,
        widest,
    )
}

pub(super) fn outside(tree: &mut Tree, clock: &Clock, event: &Event) -> bool {
    car_ui::controls::touch::cues(tree, clock, event);
    let Some((id, c)) = combo(tree) else {
        return false;
    };
    let mut c = c.borrow_mut();
    match *event {
        Event::Pointer(Pointer::Wheel {
            notches,
            across: false,
            ..
        }) => {
            use car_ui::scroll::Wheel;
            let lines = Wheel::system();
            c.wheel((notches * 120.).round() as i32, lines);
            true
        }
        Event::Pointer(Pointer::Down { at, press, .. }) => {
            if press == Press::Left && tree.rect(id).contains(at) {
                return false;
            }
            if press == Press::Left
                && let Some(pos) = c.position()
            {
                let x = (at.x * pos.scale).round() as i32;
                let y = (at.y * pos.scale).round() as i32 - c.frame(clock).1;
                if x >= pos.card.x
                    && x < pos.card.right()
                    && y >= pos.card.y
                    && y < pos.card.bottom()
                {
                    return false;
                }
            }
            let used = c.outside(clock, true);
            drop(c);
            tree.mark(id);
            used
        }
        Event::Focus(false)
        | Event::Uncaptured
        | Event::Seen(false)
        | Event::Scaled(_)
        | Event::Resized { .. } => {
            c.outside(clock, false);
            drop(c);
            tree.mark(id);
            false
        }
        _ => false,
    }
}

struct Pane {
    mail: Rc<RefCell<Mail>>,
    layer: Layer,
    at: Pixels,
    scale: f32,
    rise: i32,
    reach: Edges,
}
impl Pane {
    fn new(owner: &Window, drawing: &Drawing, at: Pixels, scale: f32) -> Drawn<Self> {
        Self::made(owner, drawing, at, scale, edges(scale), false)
    }
    fn made(
        owner: &Window,
        drawing: &Drawing,
        at: Pixels,
        scale: f32,
        reach: Edges,
        through: bool,
    ) -> Drawn<Self> {
        let mail = Rc::new(RefCell::new(Mail::default()));
        let window = layer(Some(owner), &mail, at.outside(reach), through)?;
        Ok(Self {
            layer: Layer::new(window, drawing, at, reach, scale)?,
            mail,
            at,
            scale,
            rise: 0,
            reach,
        })
    }
    fn events(&mut self, origin: (i32, i32), factor: f32, out: &mut VecDeque<Event>) {
        let dpi = self.layer.window.dpi().scale();
        let mut events = std::mem::take(&mut self.mail.borrow_mut().0);
        for mut e in events.drain(..) {
            if let Event::Pointer(p) = &mut e {
                match p {
                    Pointer::Down { at, .. }
                    | Pointer::Up { at, .. }
                    | Pointer::Moved(at)
                    | Pointer::Wheel { at, .. } => {
                        *at = client(
                            *at,
                            dpi,
                            self.at.outside(self.reach),
                            self.rise,
                            origin,
                            factor,
                        );
                    }
                    Pointer::Left => {}
                }
                out.push_back(e);
            }
        }
    }
}
fn client(p: Point, dpi: f32, outer: Pixels, rise: i32, origin: (i32, i32), scale: f32) -> Point {
    Point::new(
        ((outer.x - origin.0) as f32 + p.x * dpi) / scale,
        ((outer.y + rise - origin.1) as f32 + p.y * dpi) / scale,
    )
}
fn edges(scale: f32) -> Edges {
    let n = (34. * scale).ceil() as i32;
    Edges {
        left: n,
        top: n,
        right: n,
        bottom: n,
    }
}
pub(super) struct Floating {
    panes: Vec<Pane>,
    tips: tips::Tips,
    dismiss: Rc<std::cell::Cell<bool>>,
}
impl Floating {
    pub fn new(owner: &Window) -> Self {
        Self {
            panes: vec![],
            tips: Default::default(),
            dismiss: popup::dismissal(owner),
        }
    }
    pub fn events(&mut self, owner: &Window, scale: f32) -> VecDeque<Event> {
        let mut result = VecDeque::new();
        if self.dismiss.take() && !self.panes.is_empty() {
            result.push_back(Event::Uncaptured);
        }
        for pane in &mut self.panes {
            pane.events(popup::origin(owner), scale, &mut result)
        }
        result
    }
    pub fn hide(&mut self) {
        self.panes.clear();
        self.tips.hide()
    }
    pub fn active(&self) -> bool {
        !self.panes.is_empty()
    }
    pub fn update(
        &mut self,
        owner: &Window,
        (skin, setter): (&Skin, &Typesetter),
        drawing: &Drawing,
        clock: &Clock,
        tree: &Tree,
        room: Room,
    ) -> Drawn<()> {
        if owner.stance() == Stance::Minimised || !owner.free() {
            self.hide();
            return Ok(());
        }
        let origin = popup::origin(owner);
        let scale = room.scale;
        let mut count = 0;
        let mut show = |card: Pixels,
                        frame: (u8, i32),
                        open: bool,
                        draw: &dyn Fn(&Paint<'_, '_>)|
         -> Drawn<()> {
            if !open && frame.0 == 0 {
                return Ok(());
            }
            let at = screen(card, origin);
            if count == self.panes.len() {
                self.panes.push(Pane::new(owner, drawing, at, scale)?);
            }
            let pane = &mut self.panes[count];
            count += 1;
            if at != pane.at || scale != pane.scale {
                pane.at = at;
                pane.scale = scale;
                pane.reach = edges(scale);
                pane.layer.arrange(drawing, at, pane.reach, scale)?;
            }
            pane.layer.closing(!open);
            pane.layer.draw(|painter| {
                draw(&Paint {
                    painter,
                    skin,
                    setter,
                    clock,
                    flow: room.flow,
                    text: TextSize::default(),
                    ground: skin.colour(Token::Canvas),
                })
            })?;
            pane.rise = frame.1;
            pane.layer.lay(frame)?;
            if !pane.layer.window.seen() {
                pane.layer.window.show(Show::Beside)
            }
            Ok(())
        };
        let mut held = None;
        tree.walk(|node| {
            if let Some(c) = node.widget.and_then(Widget::combo)
                && (c.borrow().is_open()
                    || c.borrow().owner.is_some() && c.borrow().frame(clock).0 > 0)
            {
                held = Some((node.id, c));
            }
        });
        if let Some((id, c)) = held {
            let mut c = c.borrow_mut();
            if c.owner.is_none() && c.is_open() {
                let m = crate::page::measure(setter, room);
                let role = car_ui::theme::Role::Body;
                let line = m.measure.font_height(role.style(m.text));
                let widest = c
                    .items()
                    .iter()
                    .map(|item| Label::new(item, role, Token::Ink).widths(&m).ideal)
                    .fold(0., f32::max);
                if let Some(mut pos) = place(
                    &Screens::now(),
                    screen(tree.pixels(id), origin),
                    room,
                    c.items().len(),
                    line,
                    widest,
                ) {
                    pos.card.x -= origin.0;
                    pos.card.y -= origin.1;
                    c.arrange(pos);
                    c.owner = Some(origin);
                    let p = desktop::pointer();
                    c.cursor((p.x - origin.0, p.y - origin.1));
                } else {
                    c.close(clock, false);
                }
            }
            if let Some(pos) = c.position() {
                show(pos.card, c.frame(clock), c.is_open(), &|p| c.paint_list(p))?;
            }
        }
        if let Some(m) = pending::menus(tree) {
            let m = m.borrow();
            if m.native.is_none() {
                for (menu, rect) in &m.levels {
                    let px = |v: f32| (v * scale).round_ties_even() as i32;
                    let at = Pixels::new(px(rect.x), px(rect.y), px(rect.w), px(rect.h));
                    show(at, menu.frame(clock, scale), menu.is_open(), &|p| {
                        menu.paint(p, Rect::new(0., 0., rect.w, rect.h))
                    })?;
                }
            }
        }
        self.panes.truncate(count);
        self.tips.captions(
            tips::On {
                owner,
                skin,
                setter,
                drawing,
                clock,
                room,
            },
            tree,
        )
    }
}

#[test]
fn a_layer_on_a_negative_monitor_maps_back_to_the_scaled_owner() {
    let at = Pixels::new(-1600, 400, 300, 200);
    let area = Pixels::new(-1920, 0, 1920, 1000);
    let screens = Screens(vec![screen::Monitor {
        whole: area,
        work: area,
        dpi: Dpi::PLAIN,
        first: true,
    }]);
    let room = Room {
        width: 800,
        height: 450,
        scale: 1.5,
        flow: Flow::LeftToRight,
    };
    let d = place(
        &screens,
        Pixels::new(-1600, 920, 180, 38),
        room,
        20,
        17.,
        180.,
    )
    .unwrap();
    assert!(d.above && d.card.bottom() < 920 && d.card.x < 0 && d.rows == 10);
    let p = client(
        Point::new(42., 36.),
        1.25,
        at.outside(edges(1.5)),
        3,
        (-1700, 300),
        1.5,
    );
    assert_eq!(p, Point::new(101.5 / 1.5, 97. / 1.5));
}
#[test]
fn an_outside_press_only_dismisses_the_list_and_never_commits_it() {
    use crate::{actions::tests::*, page::Message};
    matrix(false, |layout, _, _| {
        let d = data("history");
        let mut book = Book::default();
        let mut shell = mount(layout, &d, &mut book);
        let key = "history.date";
        let id = shell.nodes.id(key).unwrap();
        shell.nodes.focused = Some(id);
        let press = Event::Pointer(Pointer::Down {
            at: Point::new(-16., -16.),
            press: Press::Left,
            twice: false,
            held: Default::default(),
        });
        for (event, consumed) in [
            (&press, true),
            (&Event::Focus(false), false),
            (&Event::Uncaptured, false),
        ] {
            book.perform(
                Message::Access(key, access::Act::Open),
                &mut view(&mut shell, &d, layout),
            );
            book.update(&mut view(&mut shell, &d, layout));
            let (target, list) = combo(&shell.tree).unwrap();
            assert_eq!(target, id);
            let selected = list.borrow().selected();
            assert_eq!(outside(&mut shell.tree, layout.clock, event), consumed);
            assert!(combo(&shell.tree).is_none());
            assert_eq!(list.borrow().selected(), selected);
            assert!(!outside(&mut shell.tree, layout.clock, &press));
        }
    });
}

pub(super) fn native(
    state: &RefCell<Scene>,
    owner: &Window,
    surface: &mut Surface<'_>,
    data: &Data,
) {
    let menus = pending::menus(&state.borrow().shell.tree);
    let Some(menus) = menus else { return };
    let ask = menus.borrow_mut().native.take();
    if let Some((menu, point)) = ask {
        // TrackPopupMenu dispatches messages. No scene or popup borrow may span it.
        let reply = menu.native(owner, point, surface.room.flow);
        menus.borrow_mut().answer = Some(reply);
        surface.route(&mut state.borrow_mut(), data, &Event::Beat, None);
    }
}
pub(super) fn outside_scene(s: &mut Scene, event: &Event) -> bool {
    outside(&mut s.shell.tree, &s.clock, event)
}
