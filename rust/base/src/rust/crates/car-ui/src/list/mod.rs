//! SoftList and SoftListHost. The page supplies the pinned native header height in
//! DIPs (SoftList.cs:1276) and the measured column samples once per data change.
mod chips;
mod columns;
mod pending;
mod walk;
pub use pending::Context;
use pending::Face;
pub(crate) use walk::prefix;
mod empty;
pub use empty::Empty;
#[cfg(test)]
mod gallery;
#[cfg(test)]
mod held_tests;
pub(crate) mod layer;
pub mod providers;
#[cfg(test)]
mod review;
#[cfg(test)]
mod stale_tests;
#[cfg(test)]
mod tests;
mod view;
use crate::access::{self, Said};
use crate::clock::{Clock, Glide, PRESS};
use crate::controls::{
    Ability, Access, Action, Control, Input, Key, Keys, Kind, Reply, Touch, Where, exact,
};
use crate::layout::{Flow, Measuring, Widths};
use crate::scroll::{Extents, Scroller, Wheel};
use crate::theme::Token;
use crate::tree::{Change, Paint, Widget};
use car_platform::ui::{Point, Rect};
pub use columns::{Column, fit};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Row {
    pub key: String,
    pub cells: Vec<String>,
    /// Colour of the state in the second cell.
    pub chip: Option<Token>,
    pub switch: Option<bool>,
    pub quiet: bool,
}
impl Row {
    pub fn new(key: impl Into<String>, cells: Vec<String>) -> Self {
        Self {
            key: key.into(),
            cells,
            chip: None,
            switch: None,
            quiet: false,
        }
    }
    fn first(&self) -> &str {
        self.cells.first().map_or("", String::as_str)
    }
}
#[derive(Debug, PartialEq)]
pub enum Event {
    Selected(String),
    Cleared,
    Open(String),
    Menu(String),
    Toggle(String),
    Heading(usize),
}

pub struct List {
    name: String,
    pub locale: String,
    /// Place chips from the physical left of their subitem, even in a mirrored list.
    pub left_chips: bool,
    /// Bring a partly visible row fully into view on a pointer press.
    pub reveal_on_click: bool,
    /// Windows average character width (DIPs), and native incremental search timeout.
    pub char_width: f32,
    pub search_timeout: std::time::Duration,
    search: String,
    last: std::time::Duration,
    heading: Option<usize>,
    pub sortable: bool,
    pub sort_limit: usize,
    pub heading_focus: Option<usize>,
    dragging: bool,
    fitted: RefCell<Vec<i32>>,
    client: std::cell::Cell<Option<(i32, i32, Flow)>>,
    pub columns: Vec<Column>,
    /// Its columns are never wider than it is, however narrow: Install another version's.
    pub within: bool,
    pub header: f32,
    pub font_height: f32,
    pub wait: crate::skeleton::Wait,
    rows: Vec<Row>,
    switches: HashMap<String, Face>,
    index: HashMap<String, usize>,
    focused: Option<usize>,
    filled: bool,
    menu: Option<String>,
    busy: Option<String>,
    warm: Option<usize>,
    departed: Option<usize>,
    fade: Glide<f32>,
    selected: Option<usize>,
    hot: Option<usize>,
    left: Option<usize>,
    glow: Glide<f32>,
    touch: Touch,
    pointer: Option<Point>,
    held: Option<usize>,
    mouse_held: bool,
    bars: RefCell<[Scroller; 2]>,
}
impl List {
    pub fn new(
        name: impl Into<String>,
        columns: Vec<Column>,
        header: f32,
        font_height: f32,
    ) -> Self {
        Self {
            name: name.into(),
            locale: String::new(),
            left_chips: false,
            reveal_on_click: true,
            within: false,
            char_width: 1.,
            search_timeout: std::time::Duration::from_secs(1),
            search: String::new(),
            last: Default::default(),
            heading: None,
            sortable: false,
            sort_limit: usize::MAX,
            heading_focus: None,
            dragging: false,
            fitted: Default::default(),
            client: Default::default(),
            columns,
            header,
            font_height,
            wait: Default::default(),
            rows: vec![],
            switches: HashMap::new(),
            index: HashMap::new(),
            focused: None,
            filled: false,
            menu: None,
            busy: None,
            warm: None,
            departed: None,
            fade: Glide::at(1.),
            selected: None,
            hot: None,
            left: None,
            glow: Glide::at(1.),
            touch: Touch::new(Keys::None),
            pointer: None,
            held: None,
            mouse_held: false,
            bars: RefCell::default(),
        }
    }
    /// None of its rows is chosen until a person chooses one. The window's own lists choose their first.
    pub fn unchosen(mut self) -> Self {
        self.filled = true;
        self
    }
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn selected(&self) -> Option<&Row> {
        self.selected.map(|i| &self.rows[i])
    }
    /// A refreshed answer moves the knob. A press only asks for the change.
    pub fn replace(&mut self, at: Where<'_>, rows: Vec<Row>) -> Change {
        let top = self.view(at).first;
        let same = self.rows.len() == rows.len()
            && rows.iter().zip(&self.rows).all(|(a, b)| a.key == b.key);
        if !same {
            self.index = rows
                .iter()
                .enumerate()
                .map(|(i, r)| (r.key.clone(), i))
                .collect();
        }
        let find = |i: usize| self.index.get(&self.rows.get(i)?.key).copied();
        let first = find(top).unwrap_or(0);
        self.selected = self.selected.and_then(find);
        self.focused = self.focused.and_then(find);
        self.held = self
            .held
            .and_then(find)
            .filter(|&i| rows[i].switch.is_some());
        self.hot = self.hot.and_then(find);
        self.left = self.left.and_then(find);
        self.warm = self.warm.and_then(find);
        self.departed = self.departed.and_then(find);
        self.menu = self.menu.take().filter(|k| self.index.contains_key(k));
        if !self.filled && !rows.is_empty() {
            self.filled = true;
            self.selected = Some(0);
            self.focused = Some(0);
        }
        self.switches
            .retain(|k, _| self.index.get(k).is_some_and(|&i| rows[i].switch.is_some()));
        for r in &rows {
            self.follow(at.clock, r)
        }
        self.rows = rows;
        if !same {
            self.view(at);
            self.bars.get_mut()[0].jump(first as i32);
        }
        self.rehit(at);
        Change::Look
    }
    fn follow(&mut self, clock: &Clock, r: &Row) {
        if let Some(on) = r.switch {
            let face = if let Some(face) = self.switches.get_mut(&r.key) {
                face
            } else {
                self.switches
                    .entry(r.key.clone())
                    .or_insert_with(|| Face::new(on))
            };
            face.turn.go(clock, f32::from(on), crate::clock::TRANSITION);
            face.press.set_ability(
                clock,
                if self.busy.as_ref() == Some(&r.key) {
                    Ability::Busy
                } else {
                    self.touch.ability()
                },
            );
        }
    }
    /// Single-record answer when membership and order are unchanged.
    pub fn update_row(&mut self, at: Where<'_>, row: Row) -> Option<Change> {
        let i = *self.index.get(&row.key)?;
        if row.switch.is_none() {
            self.switches.remove(&row.key);
            if self.held == Some(i) {
                self.held = None
            }
        } else {
            self.follow(at.clock, &row)
        }
        self.rows[i] = row;
        self.rehit(at);
        Some(Change::Look)
    }
    pub fn first_row(&self) -> i32 {
        self.bars.borrow()[0].target()
    }
    pub fn set_first_row(&mut self, at: Where<'_>, first: i32) {
        self.view(at);
        self.bars.get_mut()[0].jump(first);
        self.rehit(at);
    }
    pub fn reveal_selection(&mut self, at: Where<'_>) {
        if let Some(i) = self.selected {
            self.show(at, i);
            self.rehit(at)
        }
    }
    pub fn awaiting(&mut self, clock: &Clock, key: &str, busy: bool) -> Option<Change> {
        if busy {
            if !self.switches.contains_key(key) || self.busy.is_some() {
                return None;
            }
            self.busy = Some(key.to_owned());
        } else if self.busy.as_deref() == Some(key) {
            self.busy = None
        } else {
            return None;
        }
        self.switches.get_mut(key)?.press.set_ability(
            clock,
            if busy {
                Ability::Busy
            } else {
                self.touch.ability()
            },
        )
    }
    fn cancel(&mut self, at: Where<'_>) {
        if let Some(i) = self.held.take() {
            self.send(i, at, Input::Lost);
            self.send(i, at, Input::Blur);
        }
    }
    fn send(&mut self, i: usize, at: Where<'_>, input: Input) -> Option<Event> {
        let key = &self.rows[i].key;
        let clicked = self.switches.get_mut(key)?.press.feel(at, input).0.click;
        (clicked && self.busy.is_none()).then(|| Event::Toggle(key.clone()))
    }
    fn hover(&mut self, at: Where<'_>, row: Option<usize>, over: Option<Rect>) {
        let warm = row.filter(|_| over.is_some());
        if self.warm != warm {
            self.departed = self.warm;
            self.warm = warm;
            self.fade.jump(0.);
            self.fade.go(at.clock, 1., crate::clock::TRANSITION);
        }
        if let Some(i) = self.hot.filter(|&i| Some(i) != row || over.is_none()) {
            // A new answer can put another record under a stationary pointer.
            // Capture belongs to the original key until a real move or release.
            if self.held != Some(i) || !self.mouse_held {
                self.send(i, at, Input::Leave);
            }
        }
        if self.hot != row {
            self.left = self.hot;
            self.hot = row;
            self.glow.jump(0.);
            self.glow.go(at.clock, 1., PRESS);
        }
        if let (Some(i), Some(rect), Some(p)) = (row, over, self.pointer) {
            self.send(i, Where { rect, ..at }, Input::Move(p));
        }
    }
    fn rehit(&mut self, at: Where<'_>) {
        let v = self.view(at);
        let (row, over) = self.pointer.map(|p| v.hit(self, p)).unwrap_or_default();
        self.hover(at, row, over);
    }
    pub fn show(&self, at: Where<'_>, i: usize) {
        if i >= self.rows.len() {
            return;
        }
        self.view(at);
        let mut bars = self.bars.borrow_mut();
        let to = bars[0]
            .extents()
            .reveal(bars[0].target(), i as i32, i as i32 + 1, 0);
        bars[0].jump(to);
    }
    fn choose(&mut self, at: Where<'_>, i: usize) -> Option<Event> {
        self.select(at, i, true)
    }
    fn select(&mut self, at: Where<'_>, i: usize, reveal: bool) -> Option<Event> {
        if !self.touch.is_ready() || self.wait.waiting() || i >= self.rows.len() {
            return None;
        }
        if reveal {
            self.show(at, i);
        }
        self.focused = Some(i);
        if self.selected == Some(i) {
            return None;
        }
        self.cancel(at);
        self.selected = Some(i);
        self.rehit(at);
        Some(Event::Selected(self.rows[i].key.clone()))
    }
    pub fn beat(&mut self, at: Where<'_>) {
        self.rehit(at)
    }
}
impl Control for List {
    type Event = Event;
    fn access(&self) -> Access<'_> {
        Access::pressed(Kind::Text, &self.name, Action::Choose, &self.touch)
    }
    fn touch(&self) -> &Touch {
        &self.touch
    }
    fn hand(&self) -> bool {
        false
    }
    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        if ability != Ability::Ready {
            self.held = None;
            self.heading = None;
            self.dragging = false;
            self.hot = None;
            self.left = None;
            self.pointer = None;
            for bar in self.bars.get_mut() {
                bar.release(false)
            }
        }
        for (k, s) in &mut self.switches {
            s.press.set_ability(
                clock,
                if self.busy.as_ref() == Some(k) {
                    Ability::Busy
                } else {
                    ability
                },
            );
        }
        self.touch.set_ability(clock, ability)
    }
    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Event> {
        if !self.touch.is_ready() {
            return Reply::passed();
        }
        let (felt, change) = self.touch.feel(at, input);
        let mut reply = Reply {
            taken: true,
            event: None,
            change: Some(Change::Look),
        };

        if let Input::Move(p) | Input::Up(p) | Input::Down(p) = input {
            if matches!(input, Input::Down(_)) {
                self.heading_focus = None;
            }
            self.pointer = Some(p)
        }
        let v = self.view(at);
        if matches!(
            input,
            Input::Up(_) | Input::Lost | Input::Blur | Input::Down(_)
        ) {
            self.dragging = false;
            if let Some(c) = self.heading.take()
                && let Input::Up(p) = input
            {
                if v.heading(p) == Some(c) {
                    reply.event = Some(Event::Heading(c))
                }
                return reply;
            }
        }
        if self.dragging
            && matches!(input, Input::Move(_) | Input::Held)
            && let Some(p) = self.pointer
        {
            let row = if p.y < v.body.y {
                Some(v.first.saturating_sub(1))
            } else if p.y >= v.body.end_y() {
                Some(v.end.min(self.rows.len().saturating_sub(1)))
            } else {
                v.hit(self, p).0
            };
            if let Some(i) = row {
                reply.event = self.select(at, i, self.reveal_on_click || !v.body.contains(p))
            }
            self.rehit(at);
            return reply;
        }
        let tracks = v.tracks;
        let mut on_bar = false;
        for (j, track) in tracks.into_iter().enumerate() {
            on_bar |= self.bars.borrow_mut()[j].input(
                at.clock,
                track,
                j == 1,
                at.flow,
                self.pointer,
                input,
            );
        }
        if on_bar {
            if self.mouse_held {
                self.cancel(at)
            }
            self.hover(at, None, None);
            return reply;
        }
        if self.wait.waiting() && matches!(input, Input::KeyDown(_) | Input::KeyUp(_)) {
            self.cancel(at);
            return Reply::passed();
        }
        match input {
            Input::Move(p) | Input::Down(p) | Input::Up(p) => {
                let (row, over) = v.hit(self, p);
                if self.mouse_held
                    && self.held.is_some()
                    && self.held != row.filter(|_| over.is_some())
                {
                    self.cancel(at);
                }
                self.hover(at, row, over);
                if matches!(input, Input::Down(_)) {
                    if let Some(i) = row {
                        self.dragging = over.is_none();
                        reply.event = self.select(at, i, self.reveal_on_click);
                        if let Some(rect) = over
                            && self.busy.is_none()
                        {
                            self.held = Some(i);
                            self.mouse_held = true;
                            self.send(i, Where { rect, ..at }, input);
                        }
                    } else if let Some(c) = v.heading(p) {
                        self.heading = Some(c)
                    } else if v.body.contains(p) && !self.wait.waiting() {
                        self.selected = None;
                        reply.event = Some(Event::Cleared)
                    }
                } else if matches!(input, Input::Up(_))
                    && let Some(i) = self.held.take()
                {
                    if let Some(rect) = over.filter(|_| row == Some(i)) {
                        reply.event = self.send(i, Where { rect, ..at }, input)
                    } else {
                        self.send(i, at, Input::Lost);
                    }
                }
            }
            Input::Blur | Input::Lost | Input::Leave => {
                if matches!(input, Input::Blur) {
                    self.heading_focus = None;
                }
                self.pointer = None;
                self.cancel(at);
                self.hover(at, None, None)
            }
            Input::KeyDown(
                k @ (Key::Down | Key::Up | Key::Home | Key::End | Key::Left | Key::Right),
            ) => {
                reply.event = self.modified(at, k, false, false);
            }
            Input::KeyDown(Key::Enter) => {
                reply.event = self.selected().map(|r| Event::Open(r.key.clone()))
            }
            Input::KeyDown(Key::Space) if self.selected().is_some_and(|r| r.switch.is_some()) => {
                // DashboardPages.cs:512-519,533. Ask on down, release the
                // widened knob on up. A repeat never starts a second call.
                let i = self.selected.unwrap();
                let key = &self.rows[i].key;
                if self.held.is_none() && self.busy.is_none() && self.switches[key].press.is_ready()
                {
                    reply.event = Some(Event::Toggle(key.clone()));
                    self.held = Some(i);
                    self.mouse_held = false;
                    self.send(i, at, input);
                }
            }
            Input::KeyUp(Key::Space) if self.held.is_some() => {
                let i = self.held.take().unwrap();
                self.send(i, at, input);
            }
            _ => {
                reply.taken = felt.taken;
                reply.change = change
            }
        }
        reply
    }
}
