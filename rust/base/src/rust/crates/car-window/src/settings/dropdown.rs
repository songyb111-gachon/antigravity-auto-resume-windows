//! The same W1 Combo owns the value, the animated field and its list.
//! The client is the available screen in a WindowRender job.
use super::*;
use car_platform::ui::{
    Pixels, Point, Rect,
    dpi::Dpi,
    screen::{Monitor, Screens},
};
use car_ui::{
    access,
    combo::{Combo, Command, DropList, Event as Changed},
    controls::{Input, Where},
    layout::{Measuring, Widths},
    tree::{Paint, Room, Tree},
};
use std::{cell::RefCell, rc::Rc};

pub struct Pick<'a> {
    pub title: String,
    pub options: Vec<(String, String)>,
    pub selected: &'a str,
    pub live: bool,
    pub width: Option<f32>,
}
type Shared = Rc<RefCell<Combo>>;
pub struct Field {
    pub combo: Shared,
    title: String,
    values: Vec<String>,
    widest: f32,
    line: f32,
    anchor: std::cell::Cell<Option<(Room, Pixels)>>,
}
impl Field {
    pub fn ready(&self) -> bool {
        self.combo.borrow().touch().is_ready()
    }
}
impl Widget for Field {
    fn combo(&self) -> Option<Shared> {
        Some(self.combo.clone())
    }
    fn name(&self) -> &str {
        &self.title
    }
    fn said(&self) -> access::Said<'_> {
        let c = self.combo.borrow();
        let mut s = access::Said::new(access::Role::Combo, &self.title);
        s.focus = access::Focus::Can;
        if !c.touch().is_ready() {
            s.ready = access::Ready::No
        }
        s.opened = Some(if c.is_open() {
            access::Opened::Open
        } else {
            access::Opened::Closed
        });
        s.value = access::Value::Text(c.value().to_owned().into(), access::Edit::ReadOnly);
        s
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        self.combo.borrow().widths(m)
    }
    fn height(&self, m: &Measuring<'_>, w: f32) -> f32 {
        self.combo.borrow().height(m, w)
    }
    fn paint(&self, w: &Paint<'_, '_>, r: Rect) {
        if let Some((room, was)) = self.anchor.get()
            && self.combo.borrow().is_open()
        {
            let rect = w.painter.pixels(r);
            if rect != was && self.combo.borrow().owner.is_none() {
                self.arrange(room, rect);
            }
        }
        self.combo.borrow().paint(w, r)
    }
}
pub fn add(
    tree: &mut Tree,
    p: Id,
    m: Measuring<'_>,
    locale: &str,
    pick: Pick<'_>,
) -> (Id, Vec<String>) {
    let Pick {
        title,
        options,
        selected,
        live,
        width,
    } = pick;
    let (values, labels): (Vec<_>, Vec<_>) = options.into_iter().unzip();
    let index = values
        .iter()
        .position(|s| s == selected)
        .unwrap_or_default();
    let widest = labels
        .iter()
        .map(|l| Label::new(l, Role::Body, Token::Ink).widths(&m).ideal)
        .fold(0., f32::max);
    let mut combo = Combo::new(&title, labels, Some(index));
    combo.values(&values);
    combo.locale = locale.into();
    combo.pick_only_last = values.last().is_some_and(|v| v == own::CUSTOM);
    if !live {
        combo.set_ability(&Clock::new(car_ui::clock::Motion::Nothing), Ability::Off);
    }
    let width = width.unwrap_or_else(|| (combo.widths(&m).ideal + 4.).clamp(150., 300.));
    let field = Field {
        title,
        values: values.clone(),
        combo: Rc::new(RefCell::new(combo)),
        widest,
        anchor: Default::default(),
        line: m.measure.font_height(Role::Body.style(m.text)),
    };
    let style = Style::default()
        .least(width, 0.)
        .widest(width)
        .place(Place::Start);
    (tree.add(p, style, Some(Box::new(field))).unwrap(), values)
}

#[derive(Default, Clone)]
pub struct Layer(
    Rc<RefCell<Option<(Id, Shared)>>>,
    Rc<std::cell::Cell<Option<(u8, i32)>>>,
);
impl Widget for Layer {
    fn apart(&self) -> bool {
        true
    }
    fn overhang(&self) -> f32 {
        if self.0.borrow().is_some() { 4096. } else { 0. }
    }
    fn paint(&self, w: &Paint<'_, '_>, _: Rect) {
        let layer = self.0.borrow();
        let Some((_, c)) = layer.as_ref() else { return };
        let c = c.borrow();
        if c.owner.is_some() {
            return;
        }
        let Some(d) = c.position() else { return };
        let (alpha, rise) = self.1.get().unwrap_or_else(|| c.frame(w.clock));
        if alpha == 0 {
            return;
        }
        let at = Point::new(
            d.card.x as f32 / d.scale,
            (d.card.y + rise) as f32 / d.scale,
        );
        w.painter.shifted(at, |p| {
            p.faded(alpha as f32 / 255., |painter| {
                c.paint_list(&Paint { painter, ..*w })
            })
        });
    }
}
impl Layer {
    pub fn clear(&self) {
        self.0.borrow_mut().take();
        self.1.set(None);
    }
    pub fn pin(&self, frame: (u8, i32)) {
        self.1.set(Some(frame))
    }
    pub fn pinned(&self) -> Option<(u8, i32)> {
        self.1.get()
    }
    pub fn open(&self) -> Option<Id> {
        self.0
            .borrow()
            .as_ref()
            .and_then(|(id, c)| c.borrow().is_open().then_some(*id))
    }
    pub fn show(&self, tree: &mut Tree, id: Id, room: Room) {
        let Some(field) = tree.get::<Field>(id) else {
            return;
        };
        if field.arrange(room, tree.pixels(id)) {
            *self.0.borrow_mut() = Some((id, field.combo.clone()));
            tree.change_all(Change::Look);
        }
    }
}
impl Field {
    // A render job lays the page out and sets its scroll after Page::render.
    // Resolve the anchor again when that field is painted at its final place.
    fn arrange(&self, room: Room, at: Pixels) -> bool {
        self.anchor.set(Some((room, at)));
        let area = Pixels::new(0, 0, room.width, room.height);
        let screens = Screens(vec![Monitor {
            whole: area,
            work: area,
            dpi: Dpi::new((room.scale * 96.).round() as u32),
            first: true,
        }]);
        let count = self.combo.borrow().items().len();
        if let Some(place) =
            DropList::place(&screens, at, room.flow, count, 10, self.line, self.widest)
        {
            self.combo.borrow_mut().arrange(place);
            return true;
        }
        false
    }
}
impl Layer {
    pub fn feed(
        &self,
        tree: &mut Tree,
        id: Id,
        room: Room,
        clock: &Clock,
        event: &Event,
        input: Option<Input>,
    ) -> (bool, Option<usize>) {
        let Some(f) = tree.get::<Field>(id).filter(|f| f.ready()) else {
            return (false, None);
        };
        let shared = f.combo.clone();
        let mut c = shared.borrow_mut();
        let at = Where {
            rect: tree.rect(id),
            clock,
            flow: room.flow,
            scale: room.scale,
        };
        let mut taken = true;
        let result = match *event {
            Event::Pointer(Pointer::Wheel {
                notches,
                across: false,
                ..
            }) if c.is_open() => {
                c.wheel((notches * 120.) as i32, car_ui::scroll::Wheel::system());
                None
            }
            Event::Key(k) if k.down && k.code == 115 => c.command(clock, Command::F4),
            Event::Key(k) if k.down && k.held.alt && matches!(k.code, 38 | 40) => {
                c.command(clock, Command::AltArrow)
            }
            Event::Key(k) if k.down && matches!(k.code, 33 | 34) => {
                c.command(clock, Command::Page(k.code == 34))
            }
            // SoftCombo.ProcessDialogKey: Tab and Shift+Tab take the row. With Ctrl it is the window's, for another page.
            Event::Key(k) if k.down && k.code == 9 && !k.held.control && c.is_open() => {
                taken = false;
                c.command(clock, Command::Tab)
            }
            Event::Text(ch) if !ch.is_control() && ch != ' ' => {
                c.command(clock, Command::Letter(ch))
            }
            _ => {
                let Some(i) = input else { return (false, None) };
                let point = match i {
                    Input::Down(p) | Input::Move(p) | Input::Up(p) => Some(p),
                    _ => None,
                };
                if c.is_open()
                    && let Some(d) = c.position()
                    && let Some(p) = point
                    && !at.rect.contains(p)
                {
                    let pt = Point::new(
                        p.x - d.card.x as f32 / d.scale,
                        p.y - (d.card.y + c.frame(clock).1) as f32 / d.scale,
                    );
                    let rect =
                        Rect::new(0., 0., d.card.w as f32 / d.scale, d.card.h as f32 / d.scale);
                    if matches!(i, Input::Down(_)) && !rect.contains(pt) {
                        c.close(clock, false)
                    } else {
                        c.pointer_at(
                            clock,
                            room.flow,
                            match i {
                                Input::Down(_) => Input::Down(pt),
                                Input::Up(_) => Input::Up(pt),
                                _ => Input::Move(pt),
                            },
                            (
                                (p.x * room.scale).round() as i32,
                                (p.y * room.scale).round() as i32,
                            ),
                        )
                    }
                } else {
                    let r = c.handle(at, i);
                    taken =
                        r.taken || r.event.is_some() || matches!(i, Input::Down(_) | Input::Up(_));
                    r.event
                }
            }
        };
        let open = c.is_open();
        drop(c);
        if result == Some(Changed::Opened) {
            self.show(tree, id, room)
        } else if open || result.is_some() {
            tree.change_all(Change::Look)
        } else {
            tree.mark(id)
        }
        (
            taken,
            match result {
                Some(Changed::Picked(i) | Changed::Changed(i)) => Some(i),
                _ => None,
            },
        )
    }
}

/// The rows of the list a picture has open, by the values they choose, where they are drawn: `row.<value>`. Call it with the
/// page at its last place.
pub fn row_boxes(tree: &Tree, room: Room, clock: &Clock) -> Vec<(String, Pixels)> {
    let mut found = Vec::new();
    let mut rise = 0;
    tree.walk(|node| {
        if let Some(layer) = tree.get::<Layer>(node.id) {
            rise = layer.pinned().map_or(0, |frame| frame.1)
        }
        let Some(field) = tree.get::<Field>(node.id) else {
            return;
        };
        if !field.combo.borrow().is_open() || !field.arrange(room, tree.pixels(node.id)) {
            return;
        }
        let combo = field.combo.borrow();
        let Some(list) = combo.position() else { return };
        let px = |v: f32| (v * list.scale).round() as i32;
        let column = list.column;
        for (i, value) in field.values.iter().enumerate() {
            let row = list.item(i, combo.offset(clock));
            if px(row.y) >= px(column.y) && px(row.end_y()) <= px(column.end_y()) {
                let at = Pixels::new(
                    list.card.x + px(row.x),
                    list.card.y + px(row.y),
                    px(row.w),
                    px(row.h),
                );
                found.push((format!("row.{value}"), at))
            }
        }
    });
    for (_, at) in &mut found {
        at.y += rise
    }
    found
}
