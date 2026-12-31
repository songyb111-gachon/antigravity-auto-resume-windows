//! The inside of SoftTextArea and SoftNumber. The page holds the maker. A native
//! child can later implement the same contract without changing draft storage.
mod access;
mod composition;
mod drafts;
mod input;
mod layout;
mod menu;
mod model;
mod route;
#[cfg(test)]
mod tests;
mod view;
mod visual;

use crate::clock::{Clock, Glide};
use crate::theme::Role;
use car_platform::ui::{Drawn, clipboard::Clipboard, window::Event};
use std::cell::{Cell, RefCell};

pub use drafts::{Counter, Drafts};
pub use input::{Action, Reply};
pub use menu::Entry;
pub use model::Selection;
pub use route::Clicks;
pub use view::Bar;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Line,
    Multi,
    Number,
    Password,
    Log,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub kind: Kind,
    /// WinForms MaxLength, in UTF-16 units including both units of CRLF.
    pub limit: usize,
    pub placeholder: String,
    /// What its words are read at: the window's own size, or [`Role::Reading`].
    pub role: Role,
}

impl Field {
    pub fn new(kind: Kind, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind,
            limit: 32767,
            placeholder: String::new(),
            role: Role::Body,
        }
    }

    pub fn multiline(&self) -> bool {
        matches!(self.kind, Kind::Multi | Kind::Log)
    }
    pub fn writable(&self) -> bool {
        self.kind != Kind::Log
    }
    fn clean(&self, s: &str) -> String {
        let s = s.split('\0').next().unwrap_or_default();
        if self.multiline() {
            s.replace("\r\n", "\n")
        } else {
            s.split(['\r', '\n']).next().unwrap_or_default().into()
        }
    }
}

pub trait TextField: crate::tree::Widget {
    fn route(
        &mut self,
        event: &Event,
        clock: &Clock,
        clicks: &Clicks,
        c: &mut dyn Clipboard,
    ) -> Drawn<Reply>;
    fn perform(&mut self, action: crate::access::Act) -> Drawn<bool>;
    /// Native children handle composition and the menu in their own procedure.
    fn editor(&mut self) -> Option<&mut Editor> {
        None
    }
    fn field(&self) -> &Field;
    /// For the owner only. Never pass this to diagnostics or the access tree.
    fn value(&self) -> &str;
    /// Loading a saved setting does not apply the keyboard input ceiling.
    fn load(&mut self, value: &str);
    fn public_value(&self) -> Option<&str> {
        (self.field().kind != Kind::Password).then(|| self.value())
    }
}

pub type Maker = fn(Field) -> Box<dyn TextField>;
pub fn drawn(field: Field) -> Box<dyn TextField> {
    Box::new(Editor::new(field))
}

pub struct Editor {
    double: Option<(car_platform::ui::Point, std::time::Duration)>,
    focused: bool,
    /// Enter went down in this box and is still down.
    entering: bool,
    caret_on: bool,
    ring: Glide<f32>,
    scale: Cell<f32>,
    track: Cell<Option<car_platform::ui::Rect>>,
    bar: RefCell<crate::scroll::Scroller>,
    full: RefCell<layout::Layout>,
    inbox: car_platform::ui::ime::Inbox,
    compose: composition::Preedit,
    drag: Option<input::Drag>,
    sel: Selection,
    history: model::History,
    utf16: Vec<u16>,
    newlines: usize,
    dirty: Cell<bool>,
    goal: Option<f32>,
    layout: RefCell<layout::Layout>,
    setter: RefCell<Option<car_platform::ui::text::Typesetter>>,
    follow: Cell<bool>,
    field: Field,
    pub(crate) decimal: Option<fn(char) -> Option<u32>>,
    value: String,
}

impl Editor {
    pub fn new(field: Field) -> Self {
        Self {
            double: None,
            focused: false,
            entering: false,
            caret_on: true,
            ring: Glide::at(0.),
            scale: 1f32.into(),
            track: None.into(),
            bar: Default::default(),
            full: Default::default(),
            inbox: Default::default(),
            compose: Default::default(),
            drag: None,
            sel: Selection::default(),
            history: Default::default(),
            utf16: Vec::new(),
            newlines: 0,
            dirty: true.into(),
            goal: None,
            layout: Default::default(),
            setter: Default::default(),
            follow: true.into(),
            field,
            decimal: None,
            value: String::new(),
        }
    }
    pub fn display(&self) -> std::borrow::Cow<'_, str> {
        if let Some(shown) = self.preview() {
            return shown.into();
        }
        if self.field.kind == Kind::Password {
            "●".repeat(self.value.encode_utf16().count()).into()
        } else {
            self.value.as_str().into()
        }
    }
    pub fn number(&self, previous: i64, least: i64, most: i64) -> i64 {
        let s = self.value.trim();
        let digits = s.strip_prefix('-').unwrap_or(s);
        let n = if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
            previous
        } else {
            s.parse().unwrap_or_else(|_| {
                if s.starts_with('-') {
                    i64::MIN
                } else {
                    i64::MAX
                }
            })
        };
        n.min(most).max(least)
    }
}

impl std::fmt::Debug for Editor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Editor")
            .field("field", &self.field)
            .finish_non_exhaustive()
    }
}
impl PartialEq for Editor {
    fn eq(&self, other: &Self) -> bool {
        self.field == other.field
            && self.value == other.value
            && self.sel == other.sel
            && self.focused == other.focused
    }
}
impl Clone for Editor {
    fn clone(&self) -> Self {
        let mut e = Self::new(self.field.clone());
        e.decimal = self.decimal;
        e.load(&self.value);
        e.sel = self.sel;
        e.focused = self.focused;
        e.ring = self.ring;
        e.history = self.history.clone();
        e
    }
}
impl TextField for Editor {
    fn editor(&mut self) -> Option<&mut Editor> {
        Some(self)
    }
    fn route(
        &mut self,
        event: &Event,
        clock: &Clock,
        clicks: &Clicks,
        c: &mut dyn Clipboard,
    ) -> Drawn<Reply> {
        Editor::route(self, event, clock, clicks, c)
    }
    fn perform(&mut self, action: crate::access::Act) -> Drawn<bool> {
        Editor::perform(self, action)
    }
    fn field(&self) -> &Field {
        &self.field
    }
    fn value(&self) -> &str {
        &self.value
    }
    fn load(&mut self, value: &str) {
        self.compose = Default::default();
        self.drag = None;
        if self.field.kind == Kind::Log {
            self.layout = Default::default();
            self.full = Default::default();
        }
        self.value = self.field.clean(value);
        self.inbox.reset(&self.value);
        self.utf16 = self.value.encode_utf16().collect();
        self.newlines = self.value.matches('\n').count();
        self.dirty.set(true);
        self.history = Default::default();
        self.select(0, 0);
    }
}
