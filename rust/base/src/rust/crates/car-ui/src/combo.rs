//! SoftCombo and SoftDropList. Keep focus on the field. The window of the
//! choices is layered and never activates. Its coordinates below are card-local.
use crate::{
    access::{self, Said},
    clock::{Clock, Glide, PRESS, TRANSITION},
    controls::{
        Ability, Access, Action, Control, Input, Key, Keys, Kind, Reply, Touch, Where, curve,
        exact,
        words::{Margin, Words},
    },
    layout::{Flow, Measuring, Widths},
    paint::Body,
    scroll::{Extents, GUTTER, Scroller, TRACK_MARGIN, TRACK_WIDTH, Wheel},
    theme::{Corner, Recipe, Role, Token, mix},
    tree::{Change, Paint, Widget},
};
use car_brand::checkbox::LAYOUT;
use car_platform::ui::{Outline, Piece, Pixels, Point, Rect, screen::Screens, text::Align};
use std::{cell::RefCell, time::Duration};

// Brand.cs:63-64.
pub(crate) const GAP: f32 = 4.;
pub(crate) const PAD: f32 = 8.;
fn size(key: &str) -> f32 {
    LAYOUT.at(key).f() as f32
}
fn pad(i: usize) -> f32 {
    LAYOUT.at("select_pad").list()[i].f() as f32
}

pub use crate::list::layer::{Layer, layer};
#[derive(Clone, Copy, Debug)]
pub struct DropList {
    pub card: Pixels,
    pub scale: f32,
    pub above: bool,
    pub rows: usize,
    pub pitch: i32,
    pub pill: i32,
    pub column: Rect,
    pub track: Rect,
}
impl DropList {
    /// Measured line height and widest entry include GDI text margins, in DIPs.
    pub fn place(
        screens: &Screens,
        field: Pixels,
        flow: Flow,
        count: usize,
        limit: usize,
        line: f32,
        widest: f32,
    ) -> Option<Self> {
        let monitor = screens.of(field)?;
        let area = monitor.work;
        let s = monitor.dpi.scale();
        let px = |d: f32| monitor.dpi.pixels(d);
        let (p, g) = (px(PAD), px(GAP));
        let pill = px(line) + 2 * p;
        let pitch = (pill + g).max(1);
        let below = area.y + area.h - field.y - field.h - g;
        let over = field.y - g - area.y;
        let mut rows = count.min(limit).max(1) as i32;
        let above = rows * pitch - g + 2 * p > below && over > below;
        let room = if above { over } else { below };
        rows = rows.min(((room - 2 * p + g) / pitch).max(1));
        let h = 2 * p + rows * pitch - g;
        let scroll = (rows as usize) < count;
        let words = px(widest) + 2 * px(pad(3)) + if scroll { px(GUTTER) } else { 0 };
        let w = (field.w.max(words) + 2 * p).min(area.w);
        let x = if flow == Flow::LeftToRight {
            field.x - p
        } else {
            field.x + field.w + p - w
        };
        let y = if above {
            field.y - g - h
        } else {
            field.y + field.h + g
        };
        let card = Pixels::new(x.clamp(area.x, area.x + area.w - w), y, w, h);
        let at = |x, width: i32| {
            flow.place(
                Rect::new(
                    x as f32 / s,
                    p as f32 / s,
                    width.max(0) as f32 / s,
                    (h - 2 * p).max(0) as f32 / s,
                ),
                w as f32 / s,
            )
        };
        let track_x = w - s.floor() as i32 - px(TRACK_MARGIN) - px(TRACK_WIDTH);
        let column = at(p, if scroll { track_x - g - p } else { w - 2 * p });
        let track = if scroll {
            at(track_x, px(TRACK_WIDTH))
        } else {
            Rect::default()
        };
        Some(Self {
            card,
            scale: s,
            above,
            rows: rows as usize,
            pitch,
            pill,
            column,
            track,
        })
    }
    pub fn item(self, i: usize, offset: i32) -> Rect {
        Rect {
            y: self.column.y + (i as i32 * self.pitch - offset) as f32 / self.scale,
            h: self.pill as f32 / self.scale,
            ..self.column
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Opened,
    Closed,
    Changed(usize),
    Picked(usize),
}
#[derive(Clone, Copy, Debug)]
pub enum Command {
    F4,
    AltArrow,
    Page(bool),
    Tab,
    Letter(char),
    Outside,
}
pub type Shared = std::rc::Rc<RefCell<Combo>>;
pub struct Combo {
    /// Client origin for an owned list. Offscreen jobs composite in the tree.
    pub owner: Option<(i32, i32)>,
    name: String,
    items: Vec<String>,
    ids: Vec<String>,
    pub pick_only_last: bool,
    pub locale: String,
    screen: Option<(i32, i32)>,
    selected: Option<usize>,
    highlight: usize,
    keyboard: bool,
    hover: Option<usize>,
    open: bool,
    touch: Touch,
    alpha: Glide<f32>,
    depart: f32,
    turn: Glide<f32>,
    face: RefCell<Option<draw::Face>>,
    typed: String,
    last: Duration,
    drop: Option<DropList>,
    bar: RefCell<Scroller>,
    pointer: Option<Point>,
}
impl Combo {
    pub fn new(name: impl Into<String>, items: Vec<String>, selected: Option<usize>) -> Self {
        Self {
            name: name.into(),
            selected: selected.filter(|&i| i < items.len()),
            ids: items.clone(),
            items,
            pick_only_last: false,
            locale: String::new(),
            owner: None,
            screen: None,
            highlight: 0,
            keyboard: false,
            hover: None,
            open: false,
            touch: Touch::new(Keys::None),
            alpha: Glide::at(0.),
            depart: 0.,
            turn: Glide::at(0.),
            face: Default::default(),
            typed: String::new(),
            last: Duration::ZERO,
            drop: None,
            bar: RefCell::default(),
            pointer: None,
        }
    }
    pub fn id(&self) -> Option<&str> {
        self.selected.map(|i| self.ids[i].as_str())
    }
    /// The value behind each choice, where its words are not its own.
    pub fn values(&mut self, ids: &[String]) {
        assert_eq!(ids.len(), self.items.len());
        self.ids = ids.to_vec()
    }
    /// What a choice is known by, wherever it stands: its id, and which of those with the same one it is.
    pub fn known(&self, i: usize) -> String {
        let id = &self.ids[i];
        let before = self.ids[..i].iter().filter(|other| *other == id).count();
        format!("{before} {id}")
    }
    pub fn select(&mut self, index: Option<usize>) {
        self.selected = index.filter(|&i| i < self.items.len());
        if !self.open {
            self.highlight = self.selected.unwrap_or(0)
        }
    }
    /// HistoryChoices, DashboardData.cs:1944-1979.
    pub fn choices(&mut self, all: &str, mut found: Vec<(String, String)>) {
        let keep = self.id().unwrap_or("").to_owned();
        if !keep.is_empty() && !found.iter().any(|pair| pair.0 == keep) {
            found.push((keep.clone(), self.value().to_owned()))
        }
        found.sort_by(|a, b| {
            car_platform::ui::popup::compare(&self.locale, &a.1, &b.1)
                .then_with(|| a.0.encode_utf16().cmp(b.0.encode_utf16()))
        });
        found.insert(0, (String::new(), all.to_owned()));
        let highlighted = self.ids.get(self.highlight).cloned();
        (self.ids, self.items) = found.into_iter().unzip();
        self.select(self.ids.iter().position(|id| *id == keep));
        if self.open {
            self.highlight = highlighted
                .and_then(|h| self.ids.iter().position(|id| *id == h))
                .or(self.selected)
                .unwrap_or(0);
            if let Some(d) = self.drop {
                self.arrange(d)
            }
        }
    }
    /// Returns whether the press was consumed. A nonclient press continues.
    pub fn outside(&mut self, clock: &Clock, client: bool) -> bool {
        self.close(clock, false).is_some() && client
    }
    /// Seed on open. Pass actual screen pixels even when the window rises under the pointer.
    pub fn cursor(&mut self, point: (i32, i32)) {
        self.screen = Some(point)
    }
    pub fn pointer_at(
        &mut self,
        clock: &Clock,
        flow: Flow,
        input: Input,
        screen: (i32, i32),
    ) -> Option<Event> {
        if matches!(input, Input::Move(_))
            && self.keyboard
            && self.screen == Some(screen)
            && !matches!(self.bar.borrow().hold(), crate::scroll::Hold::Pill { .. })
        {
            return None;
        }
        self.cursor(screen);
        self.pointer(clock, flow, input)
    }
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
    pub fn items(&self) -> &[String] {
        &self.items
    }
    pub fn value(&self) -> &str {
        self.selected.map_or("", |i| &self.items[i])
    }
    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn highlight(&self) -> usize {
        self.highlight
    }
    pub fn perform(
        &mut self,
        clock: &Clock,
        act: access::Act,
        item: Option<usize>,
    ) -> Option<Event> {
        use access::Act;
        match (act, item) {
            (Act::Open, None) => self.expand(clock, true),
            (Act::Close, None) => self.close(clock, false),
            (Act::ScrollTo(f), None) if self.open => {
                let b = self.bar.get_mut();
                b.jump((f.clamp(0., 1.) * f64::from(b.extents().range())).round() as i32);
                None
            }
            (Act::ScrollBy(step), None) if self.open => {
                use access::Step::*;
                let wheel = if matches!(step, LineOn | LineBack) {
                    Wheel::Lines(1)
                } else {
                    Wheel::Page
                };
                self.wheel(
                    if matches!(step, LineOn | PageOn) {
                        -120
                    } else {
                        120
                    },
                    wheel,
                );
                None
            }
            (Act::Press, Some(i)) if self.open && i < self.items.len() => {
                self.go(i);
                self.close(clock, true)
            }
            (Act::Choose | Act::Focus, Some(i)) if self.open && i < self.items.len() => self.go(i),
            (Act::Show, Some(i)) if self.open && i < self.items.len() => {
                self.reveal_item(i);
                None
            }
            _ => None,
        }
    }
    pub fn offset(&self, clock: &Clock) -> i32 {
        self.bar.borrow().offset(clock)
    }
    pub fn position(&self) -> Option<DropList> {
        self.drop
    }
    /// Call on open and on each new monitor, scale, font or work area.
    pub fn arrange(&mut self, d: DropList) {
        self.drop = Some(d);
        self.bar.get_mut().combo = true;
        self.bar.get_mut().set_extents(
            Extents {
                viewport: (d.column.h * d.scale).round() as i32,
                extent: (self.items.len() as i32 * d.pitch - (d.pitch - d.pill)).max(0),
            },
            d.scale,
        );
        self.reveal()
    }
    fn reveal(&mut self) {
        self.reveal_item(self.highlight)
    }
    fn reveal_item(&mut self, index: usize) {
        if let Some(d) = self.drop {
            let b = self.bar.get_mut();
            let y = index as i32 * d.pitch;
            b.jump(b.extents().reveal(b.target(), y, y + d.pill, 0))
        }
    }
    pub fn expand(&mut self, clock: &Clock, keyboard: bool) -> Option<Event> {
        if self.open || !self.touch.is_ready() || self.items.is_empty() {
            return None;
        }
        self.owner = None;
        self.open = true;
        self.changed(clock);
        self.hover = None;
        self.keyboard = keyboard;
        self.typed.clear();
        self.highlight = self.selected.unwrap_or(0);
        self.bar = RefCell::default();
        self.drop = None;
        self.turn.go(clock, 1., TRANSITION);
        self.alpha.jump(0.);
        self.alpha.go(clock, 1., TRANSITION);
        Some(Event::Opened)
    }
    pub fn close(&mut self, clock: &Clock, pick: bool) -> Option<Event> {
        if !self.open {
            return None;
        }
        self.open = false;
        self.typed.clear();
        self.screen = None;
        self.changed(clock);
        self.turn.go(clock, 0., TRANSITION);
        self.depart = 1. - self.alpha.value(clock);
        self.alpha.go(clock, 0., PRESS);
        self.bar.get_mut().release(false);
        if pick && self.selected != Some(self.highlight) {
            self.selected = Some(self.highlight);
            return Some(Event::Picked(self.highlight));
        }
        Some(Event::Closed)
    }
    /// The same for a picture of a list `ms` into its opening, whatever the clock says.
    pub fn opening(scale: f32, ms: Duration) -> (u8, i32) {
        let clock = Clock::new(crate::clock::Motion::All);
        let mut alpha = Glide::at(0.);
        alpha.go(&clock, 1., TRANSITION);
        clock.tick(ms);
        let a = alpha.value(&clock);
        let gap = (GAP * scale).round_ties_even();
        (
            (255. * a).round_ties_even() as u8,
            (gap * (1. - a)).round_ties_even() as i32,
        )
    }
    /// Strength and downward displacement in device pixels for Window::lay.
    pub fn frame(&self, clock: &Clock) -> (u8, i32) {
        let a = self.alpha.value(clock);
        let s = self.drop.map_or(1., |d| d.scale);
        (
            (255. * a).round_ties_even() as u8,
            ((GAP * s).round_ties_even() * if self.open { 1. - a } else { self.depart })
                .round_ties_even() as i32,
        )
    }
    fn go(&mut self, i: usize) -> Option<Event> {
        if !self.touch.is_ready() || self.items.is_empty() {
            return None;
        }
        let i = i.min(self.items.len() - 1);
        if !self.open {
            if Some(i) == self.selected || (self.pick_only_last && i + 1 == self.items.len()) {
                return None;
            }
            self.selected = Some(i);
            return Some(Event::Changed(i));
        }
        self.keyboard = true;
        self.highlight = i;
        self.reveal();
        None
    }
    fn end(&self) -> usize {
        self.items
            .len()
            .saturating_sub(1 + usize::from(!self.open && self.pick_only_last))
    }
    fn typing(&self, clock: &Clock) -> bool {
        !self.typed.is_empty() && clock.now().saturating_sub(self.last) < Duration::from_secs(1)
    }
    pub fn command(&mut self, clock: &Clock, command: Command) -> Option<Event> {
        match command {
            Command::F4 | Command::AltArrow if !self.open => self.expand(clock, true),
            Command::Outside => self.close(clock, false),
            Command::Page(forward) if !self.open => self.go(if forward { self.end() } else { 0 }),
            Command::Page(forward) => {
                let n = self.drop.map_or(1, |d| d.rows.saturating_sub(1).max(1));
                let i = self.highlight;
                self.go(if forward { i + n } else { i.saturating_sub(n) })
            }
            Command::Letter(c) => {
                if c.is_control() || self.items.is_empty() {
                    return None;
                }
                if !self.typing(clock) {
                    self.typed.clear()
                }
                self.last = clock.now();
                self.typed.push(c);
                let start = if self.open {
                    Some(self.highlight)
                } else {
                    self.selected
                };
                let i =
                    crate::list::prefix(&self.locale, &self.typed, start, self.items.len(), |i| {
                        &self.items[i]
                    })?;
                self.go(i)
            }
            _ => self.close(clock, true),
        }
    }
    /// Closed fields pass the wheel to the page. An open list keeps it even at the end.
    pub fn wheel(&mut self, delta: i32, wheel: Wheel) -> bool {
        if !self.open {
            return false;
        }
        if let Some(d) = self.drop {
            let b = self.bar.get_mut();
            let by = b.turned(delta, wheel, d.pitch);
            b.jump(b.target() + by)
        }
        true
    }
    pub fn pointer(&mut self, clock: &Clock, flow: Flow, input: Input) -> Option<Event> {
        if !self.open {
            return None;
        }
        let d = self.drop?;
        if let Input::Down(p) | Input::Move(p) | Input::Up(p) = input {
            self.pointer = Some(p)
        }
        let bar = self.bar.get_mut();
        let before = bar.target();
        if bar.input(clock, d.track, false, flow, self.pointer, input) {
            // SoftCombo.cs:1659-1661,1840-1857. Its groove pages once,
            // by the pitch of the entries, and only dragging lights the edge.
            use crate::scroll::Hold;
            self.hover = None;
            match bar.hold() {
                Hold::Groove { back } => {
                    let step = bar.extents().page(d.pitch);
                    bar.jump(before + if back { -step } else { step });
                    bar.release(false);
                }
                Hold::Over => bar.release(false),
                _ => {}
            }
            return None;
        }
        if matches!(input, Input::Leave) {
            self.hover = None
        }
        if let Input::Move(p) | Input::Up(p) = input {
            let i = d
                .column
                .contains(p)
                .then(|| {
                    (((p.y - d.column.y) * d.scale).floor() as i32 + self.offset(clock)) / d.pitch
                })
                .map(|i| i as usize)
                .filter(|&i| i < self.items.len());
            self.keyboard = false;
            self.hover = i;
            self.highlight = i?;
            if matches!(input, Input::Up(_)) {
                return self.close(clock, true);
            }
        }
        None
    }
}
mod draw;
impl Control for Combo {
    type Event = Event;
    fn access(&self) -> Access<'_> {
        Access {
            value: crate::controls::Value::Text(self.value()),
            ..Access::pressed(Kind::Text, &self.name, Action::Choose, &self.touch)
        }
    }
    fn touch(&self) -> &Touch {
        &self.touch
    }
    fn set_ability(&mut self, clock: &Clock, a: Ability) -> Option<Change> {
        if a != Ability::Ready {
            self.close(clock, false);
        }
        let change = self.touch.set_ability(clock, a);
        self.changed(clock);
        change
    }
    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Event> {
        let (felt, change) = self.touch.feel(at, input);
        let clock = at.clock;
        self.changed(clock);
        let i = if self.open {
            Some(self.highlight)
        } else {
            self.selected
        };
        let event = match input {
            Input::Down(_) if felt.taken => {
                if self.open {
                    self.close(clock, false)
                } else {
                    self.expand(clock, false)
                }
            }
            Input::Blur | Input::KeyDown(Key::Escape) if self.open => self.close(clock, false),
            Input::KeyDown(Key::Enter) if self.open => self.close(clock, true),
            Input::KeyDown(Key::Space) if self.open && self.typing(clock) => {
                self.command(clock, Command::Letter(' '))
            }
            Input::KeyDown(Key::Space) => self.command(clock, Command::F4),
            Input::KeyDown(Key::Home) => self.go(0),
            Input::KeyDown(Key::End) => self.go(self.end()),
            Input::KeyDown(Key::Down) => self.go(i.map_or(0, |i| i + 1)),
            Input::KeyDown(Key::Up) => self.go(i.unwrap_or(0).saturating_sub(1)),
            Input::KeyDown(k @ (Key::Left | Key::Right)) => {
                if self.open {
                    None
                } else if (k == Key::Right) == (at.flow == Flow::LeftToRight) {
                    self.go(i.map_or(0, |i| i + 1))
                } else {
                    self.go(i.unwrap_or(0).saturating_sub(1))
                }
            }
            _ => {
                return Reply {
                    taken: felt.taken,
                    event: None,
                    change,
                };
            }
        };
        Reply {
            taken: true,
            event,
            change: Some(Change::Look),
        }
    }
}
