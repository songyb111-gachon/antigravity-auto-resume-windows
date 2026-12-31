//! What happens to a window, in the words the parts above it use. Nothing of Windows' message numbers leaves here.

use crate::ui::dpi::Dpi;
use crate::ui::frame::{Button, Corner, Look, Stance};
use crate::ui::peer::Request;
use crate::ui::{DrawError, Point};

/// Which window it happened to: never given twice while the program runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Id(pub(super) u32);

/// A button of the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

/// The keys held while something else happens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
}

/// The mouse, or what Windows makes one of (a touch, a pen). Places are DIPs of the client area; while the pointer is
/// captured they may lie outside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Moved(Point),
    /// It left the window.
    Left,
    /// `twice`: the second press of a double click.
    Down {
        at: Point,
        press: Press,
        twice: bool,
        held: Held,
    },
    Up {
        at: Point,
        press: Press,
    },
    /// Turned by `notches`, more than nought away from the person or to the right; a fine wheel turns in parts.
    Wheel {
        at: Point,
        notches: f32,
        across: bool,
        held: Held,
    },
}

/// A key by Windows' virtual number for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub code: u16,
    pub down: bool,
    /// It was down already: Windows repeats it.
    pub again: bool,
    pub held: Held,
}

/// What changed around the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Around {
    /// Colours, high contrast, the theme, text size, motion, or another setting of the person's.
    Settings,
    /// Battery or mains, the battery saver.
    Power,
    /// The monitors, or how they stand.
    Monitors,
}

/// What could not be done; the window goes on without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// No corner of our own: Windows' round one from here on.
    Edge(DrawError),
    /// The receiver panicked on an event, which is lost.
    Panicked,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Pointer(Pointer),
    Key(Key),
    /// Enter is still held down, and Windows repeats it. Only the text box that took the first press hears it: a button
    /// or a new window never does.
    Again,
    /// One character typed: what the keyboard made of the keys, never a control character.
    Text(char),
    SystemChar(char),
    /// The window's own menu is asked for: at a place, or by the keyboard.
    Menu(Option<Point>),
    Focus(bool),
    /// The pointer was taken from the control that held it, before its button came up.
    Uncaptured,
    /// The client area in pixels, and how the window stands. Never while minimised.
    Resized {
        size: (i32, i32),
        stance: Stance,
    },
    /// Another monitor, or another scale of this one. The new size follows.
    Scaled(Dpi),
    /// What is shown is gone, or never was: draw now.
    Paint,
    /// While a person moves or sizes the window, or a menu of Windows' is open, Windows runs a loop of its own: a turn of
    /// ours is due.
    Beat,
    /// Files were dropped on it ([`super::Window::take_files`]): their names, as the program they came from gave them.
    Files(Vec<std::path::PathBuf>),
    /// Whether anybody can see it, for the animation clock.
    Seen(bool),
    /// The outer corner is another one now.
    Corner(Corner),
    /// A caption button Windows is told of looks different now.
    Caption(Button, Look),
    /// A person asked it to close, by any of Windows' ways.
    Close,
    /// The session ends now; what is not kept in this event is lost.
    EndSession,
    Around(Around),
    /// Another program of ours was started and asks this window to come forward ([`crate::ui::peer`]).
    Open(Request),
    /// Another thread rang ([`crate::ui::r#loop::Waker`]).
    Woken,
    Fault(Fault),
}
