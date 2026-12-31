//! What a window with its own caption is, worked out with no window: what the pointer is over, where its client area
//! lies, which outer corner it has, how large it may be, and what a press on a caption button does (SoftChrome.cs
//! `Chrome`, SoftWindowShape.cs `WindowShape.Decide`; WINDOW-DESIGN.md 3.6 and 3.9; seat W0a).
//!
//! Every style Windows has is kept (caption, thick frame, both boxes); only the caption strip and the top frame are
//! taken out of the client calculation, and all of the frame while the outer corner is ours. So Windows still gives the
//! window menu, Alt+F4, Win+arrows, snapping, the taskbar and its own motion, and here is only what it asks for them.
//! Device pixels throughout, in the window's client coordinates unless said otherwise.

pub mod buttons;

use super::Pixels;
use super::dpi::Dpi;

/// How far something reaches in from, or past, each side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The far edges of a box, and boxes made of edges.
pub trait Bounds: Copy {
    fn right(self) -> i32;
    fn bottom(self) -> i32;
    fn from_edges(left: i32, top: i32, right: i32, bottom: i32) -> Self;
    fn holds(self, x: i32, y: i32) -> bool;
    /// What it has in common with `other`; empty where they do not meet.
    fn common(self, other: Self) -> Self;
    fn inside(self, edges: Edges) -> Self;
    fn outside(self, edges: Edges) -> Self;
}

impl Bounds for Pixels {
    fn right(self) -> i32 {
        self.x + self.w
    }

    fn bottom(self) -> i32 {
        self.y + self.h
    }

    fn from_edges(left: i32, top: i32, right: i32, bottom: i32) -> Pixels {
        Pixels::new(left, top, (right - left).max(0), (bottom - top).max(0))
    }

    fn holds(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    fn common(self, other: Pixels) -> Pixels {
        Pixels::from_edges(
            self.x.max(other.x),
            self.y.max(other.y),
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        )
    }

    fn inside(self, edges: Edges) -> Pixels {
        Pixels::from_edges(
            self.x + edges.left,
            self.y + edges.top,
            self.right() - edges.right,
            self.bottom() - edges.bottom,
        )
    }

    fn outside(self, edges: Edges) -> Pixels {
        Pixels::from_edges(
            self.x - edges.left,
            self.y - edges.top,
            self.right() + edges.right,
            self.bottom() + edges.bottom,
        )
    }
}

/// The three buttons of a caption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Minimise,
    /// Maximise, or restore while the window is maximised.
    Maximise,
    Close,
}

/// Where a side or a corner of the window is taken hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    TopLeft,
    TopRight,
    Bottom,
    BottomLeft,
    BottomRight,
}

/// What the pointer is over, as Windows wants to hear it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Nowhere,
    /// A control of ours: the pointer's messages come to the tree.
    Client,
    /// What drags the window: from here Windows moves, snaps, maximises on a double click and opens the window menu.
    Caption,
    /// A button Windows is told of by name: the maximise button, whose snap layouts open on it, and what lies between a
    /// maximised window's buttons and the edge of the screen.
    Button(Button),
    Edge(Side),
}

impl Hit {
    /// Windows' number for it (WM_NCHITTEST's answer).
    pub fn code(self) -> i32 {
        match self {
            Hit::Nowhere => 0,
            Hit::Client => 1,
            Hit::Caption => 2,
            Hit::Button(Button::Minimise) => 8,
            Hit::Button(Button::Maximise) => 9,
            Hit::Button(Button::Close) => 20,
            Hit::Edge(side) => match side {
                Side::Left => 10,
                Side::Right => 11,
                Side::Top => 12,
                Side::TopLeft => 13,
                Side::TopRight => 14,
                Side::Bottom => 15,
                Side::BottomLeft => 16,
                Side::BottomRight => 17,
            },
        }
    }

    /// The caption button a message of Windows' names by its number.
    pub fn button(code: i32) -> Option<Button> {
        [Button::Minimise, Button::Maximise, Button::Close]
            .into_iter()
            .find(|button| Hit::Button(*button).code() == code)
    }

    /// Whether a number of Windows' is one of the eight that resize.
    pub fn resizes(code: i32) -> bool {
        (10..=17).contains(&code)
    }
}

/// A caption button's place, and whether it does anything (one that does not is drawn faint).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub at: Pixels,
    pub on: bool,
}

/// Where the parts of the caption are now, told by whoever laid the window out ([`super::window::Window::set_caption`]):
/// all a hit test reads, so that a pointer that moves asks nobody anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Caption {
    pub minimise: Option<Placed>,
    pub maximise: Option<Placed>,
    pub close: Option<Placed>,
    /// What a person acts on: a tab, a card, a field. Everything else drags the window.
    pub solid: Vec<Pixels>,
    /// The buttons stand at the left (a language read from the right).
    pub mirrored: bool,
}

/// By which edges a window is resized now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// By none: a dialog of one size.
    Fixed,
    /// By none, and its buttons reach the edge of the screen.
    Maximised,
    /// Windows' own frame has the sides and the bottom; the top, `band` deep, is ours to answer.
    Top { band: i32 },
    /// All four are ours: the window is its own client area. Its cut-away corner reaches `span` along each edge.
    All { band: i32, span: i32 },
}

/// What the pointer is over at (`x`, `y`) of a client area of `size`. Asked only where Windows' own answer was the
/// client: its frames, where it has them, are its own.
pub fn hit((x, y): (i32, i32), size: (i32, i32), grip: Grip, caption: &Caption) -> Hit {
    if x < 0 || y < 0 || x >= size.0 || y >= size.1 {
        return Hit::Nowhere;
    }
    if let Some(side) = side_at((x, y), size, grip) {
        return Hit::Edge(side);
    }
    let named = |button: Button, placed: Placed| {
        if placed.on {
            Hit::Button(button)
        } else {
            Hit::Client
        }
    };
    let over = |placed: Option<Placed>| placed.filter(|placed| placed.at.holds(x, y));
    if let Some(placed) = over(caption.maximise) {
        return named(Button::Maximise, placed);
    }
    if over(caption.minimise).or(over(caption.close)).is_some() {
        return Hit::Client;
    }
    if grip == Grip::Maximised {
        // A maximised window's buttons are hit by flinging the pointer into the corner of the screen.
        for (button, placed) in [
            (Button::Close, caption.close),
            (Button::Maximise, caption.maximise),
            (Button::Minimise, caption.minimise),
        ] {
            let Some(placed) = placed else { continue };
            let at = placed.at;
            if x >= at.x && x < at.right() && y < at.y {
                return named(button, placed);
            }
            let past = if caption.mirrored {
                x < at.x
            } else {
                x >= at.right()
            };
            if button == Button::Close && y < at.bottom() && past {
                return Hit::Button(Button::Close);
            }
        }
    }
    if caption.solid.iter().any(|solid| solid.holds(x, y)) {
        return Hit::Client;
    }
    Hit::Caption
}

/// The side or corner that (`x`, `y`) resizes by.
fn side_at((x, y): (i32, i32), (wide, high): (i32, i32), grip: Grip) -> Option<Side> {
    // A corner reaches twice the band along each edge that meets it, as Windows' own; and past the end of a corner of
    // ours, whose cut-away part takes nothing itself (its clicks go to what lies behind).
    let (band, reach, all) = match grip {
        Grip::Fixed | Grip::Maximised => return None,
        Grip::Top { band } => (band, 2 * band, false),
        Grip::All { band, span } => (band, (2 * band).max(span + band), true),
    };
    let across = |left, middle, right| {
        if x < reach {
            left
        } else if x >= wide - reach {
            right
        } else {
            middle
        }
    };
    if all && y >= high - band {
        return Some(across(Side::BottomLeft, Side::Bottom, Side::BottomRight));
    }
    if y < band {
        return Some(across(Side::TopLeft, Side::Top, Side::TopRight));
    }
    let down = |top, middle, bottom| {
        if y >= high - reach {
            bottom
        } else if y < reach {
            top
        } else {
            middle
        }
    };
    if all && x < band {
        return Some(down(Side::TopLeft, Side::Left, Side::BottomLeft));
    }
    if all && x >= wide - band {
        return Some(down(Side::TopRight, Side::Right, Side::BottomRight));
    }
    None
}

/// The client area of a window that keeps Windows' frame, on the screen: `computed`, which Windows worked out inside
/// `whole`, with its top at the window's top. Maximised, as far below that as the frame Windows hangs past the edge of
/// the screen; the left frame it worked out is that thick.
pub fn client(whole: Pixels, computed: Pixels, maximised: bool) -> Pixels {
    let overhang = if maximised {
        (computed.x - whole.x).max(0)
    } else {
        0
    };
    let top = whole.y + overhang;
    Pixels::from_edges(
        computed.x,
        top,
        computed.right(),
        computed.bottom().max(top),
    )
}

/// How a window stands on its screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stance {
    #[default]
    Normal,
    Maximised,
    Minimised,
    /// Snapped beside others: "a window state similar to maximised" (Windows' own words).
    Arranged,
}

/// What a window's corner depends on besides how it stands. Read from Windows by [`super::edge::Room::now`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// The product's switch, and that no corner of ours has failed in this window.
    pub wanted: bool,
    pub windows11: bool,
    pub composed: bool,
    pub remote: bool,
    pub contrast: bool,
}

/// The outer corner of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// Windows 10's.
    Square,
    /// Windows 11's, which it draws itself.
    Round,
    /// The product's own.
    Squircle,
}

impl Corner {
    /// Ours only where nothing stands against it. Minimised counts with maximised: a window that came back maximised
    /// with a region still cut was given Windows' classic frame, and kept it.
    pub fn of(room: Room, stance: Stance) -> Corner {
        if !room.windows11 {
            Corner::Square
        } else if room.wanted
            && room.composed
            && !room.remote
            && !room.contrast
            && stance == Stance::Normal
        {
            Corner::Squircle
        } else {
            Corner::Round
        }
    }
}

/// How a caption button looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Rest,
    Under,
    Down,
}

/// The pointer over the caption buttons Windows is told of ([`Hit::Button`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pressing {
    over: Option<Button>,
    down: Option<Button>,
}

impl Pressing {
    pub fn look(&self, button: Button) -> Look {
        if self.down == Some(button) {
            Look::Down
        } else if self.over == Some(button) {
            Look::Under
        } else {
            Look::Rest
        }
    }

    /// The pointer is over `button`, or over none. One pressed and left is let go.
    pub fn moved(&mut self, button: Option<Button>) {
        self.over = button;
        self.down = self.down.filter(|down| button == Some(*down));
    }

    pub fn pressed(&mut self, button: Button) {
        (self.over, self.down) = (Some(button), Some(button));
    }

    /// Let go over `button`: whether it was pressed there, and so acts.
    pub fn released(&mut self, button: Button) -> bool {
        self.down.take() == Some(button)
    }
}

/// How large a window is, kept in DIPs so that a walk over monitors of other scales ends where it began.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    /// The client area, as a person or the program made it.
    kept: (f32, f32),
    /// The least client area; (0, 0) for a window of one size.
    least: (f32, f32),
}

impl Sizes {
    pub fn new(kept: (f32, f32), least: (f32, f32)) -> Sizes {
        Sizes { kept, least }
    }

    pub fn kept(&self) -> (f32, f32) {
        self.kept
    }

    /// The same, never to be made narrower than `width`. What size it has is left.
    pub fn held_to(mut self, width: f32) -> Sizes {
        self.least.0 = self.least.0.max(width);
        self
    }

    /// The client area is `size` pixels now. A size that is the kept one, rounded for this monitor, teaches nothing.
    pub fn sized(&mut self, size: (i32, i32), dpi: Dpi) {
        if size != self.client(dpi) {
            self.kept = (dpi.dips(size.0), dpi.dips(size.1));
        }
    }

    /// The client area in the pixels of a monitor.
    pub fn client(&self, dpi: Dpi) -> (i32, i32) {
        (dpi.pixels(self.kept.0), dpi.pixels(self.kept.1))
    }

    /// The whole window in the pixels of a monitor, inside `frame`.
    pub fn window(&self, dpi: Dpi, frame: Edges) -> (i32, i32) {
        let (w, h) = self.client(dpi);
        (w + frame.left + frame.right, h + frame.top + frame.bottom)
    }

    /// The least the whole window may be dragged to: never more than the room of its monitor, or it could not be
    /// brought inside it.
    pub fn least(&self, dpi: Dpi, frame: Edges, room: (i32, i32)) -> (i32, i32) {
        let bound = |least: f32, frame: i32, room: i32| dpi.pixels(least).min(room) + frame;
        (
            bound(self.least.0, frame.left + frame.right, room.0),
            bound(self.least.1, frame.top + frame.bottom, room.1),
        )
    }
}

/// Why nobody can see a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Unseen {
    /// Not shown, or shown and held off the screen until it is drawn.
    Hidden = 1,
    Minimised = 2,
    /// Held off the screen by Windows: on another virtual desktop.
    Cloaked = 4,
    /// The screen is off, or something fills it: the swap chain said so ([`super::device::Shown::Covered`]).
    Covered = 8,
    /// The session is locked.
    Locked = 16,
}

/// Whether anybody can see a window, for the animation clock: nothing is drawn while not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sight(u8);

impl Sight {
    /// A window just made: hidden.
    pub fn hidden() -> Sight {
        Sight(Unseen::Hidden as u8)
    }

    pub fn seen(self) -> bool {
        self.0 == 0
    }

    pub fn because(self, why: Unseen) -> bool {
        self.0 & why as u8 != 0
    }

    /// `why` holds, or no longer does. Some where that changes whether it is seen: what it is now.
    pub fn set(&mut self, why: Unseen, holds: bool) -> Option<bool> {
        let before = self.seen();
        if holds {
            self.0 |= why as u8;
        } else {
            self.0 &= !(why as u8);
        }
        (self.seen() != before).then_some(self.seen())
    }
}

#[cfg(test)]
mod tests;
