//! What a window is made as, shown as, and points with.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    WINDOW_EX_STYLE, WINDOW_STYLE, WS_CAPTION, WS_EX_CONTROLPARENT, WS_EX_DLGMODALFRAME,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

use super::Window;
use crate::ui::Pixels;
use crate::ui::edge::Route;
use crate::ui::edge::rim::Look;
use crate::ui::frame::Sizes;

/// What kind of window it is, and with that which styles, whose, and who may give it the keyboard.
#[derive(Clone, Copy)]
pub enum Kind<'a> {
    /// The program's own, with a button in the taskbar.
    Main,
    /// Fixed frame, taskbar presence unless modal over the Dashboard.
    Installer { owner: Option<&'a Window> },
    /// Of `owner`, always above it, its caption ours. `holds`: the owner takes no input while it is there.
    Dialog {
        owner: &'a Window,
        sizable: bool,
        holds: bool,
    },
    /// A popup that is used with the keyboard and the pointer: a menu, a list, the notification area's.
    Popup { owner: Option<&'a Window> },
    /// A picture on the desktop with an alpha of its own ([`Window::lay`]): never active, in no taskbar. `through`: the
    /// pointer does not see it either.
    Picture {
        owner: Option<&'a Window>,
        through: bool,
    },
    /// Never shown: it hears what Windows tells every window, and is rung by other threads.
    Ear,
    /// A click-through layer above just its owner, behind the dialog.
    Veil(&'a Window),
}

impl Kind<'_> {
    pub(super) fn framed(self) -> bool {
        matches!(
            self,
            Kind::Main | Kind::Installer { .. } | Kind::Dialog { .. }
        )
    }

    pub(super) fn sizable(self) -> bool {
        matches!(self, Kind::Main | Kind::Dialog { sizable: true, .. })
    }

    pub(super) fn owner(self) -> Option<HWND> {
        match self {
            Kind::Dialog { owner, .. } => Some(owner.handle()),
            Kind::Installer { owner } | Kind::Popup { owner } | Kind::Picture { owner, .. } => {
                owner.map(Window::handle)
            }
            Kind::Veil(owner) => Some(owner.handle()),
            Kind::Main | Kind::Ear => None,
        }
    }

    pub(super) fn styles(self) -> (WINDOW_STYLE, WINDOW_EX_STYLE) {
        let none = WINDOW_EX_STYLE(0);
        match self {
            Kind::Installer { owner } => crate::ui::installer::style(owner.is_some()),
            Kind::Main => (
                WS_OVERLAPPED
                    | WS_CAPTION
                    | WS_SYSMENU
                    | WS_THICKFRAME
                    | WS_MINIMIZEBOX
                    | WS_MAXIMIZEBOX,
                none,
            ),
            Kind::Dialog { sizable: true, .. } => (
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MAXIMIZEBOX,
                WS_EX_CONTROLPARENT,
            ),
            Kind::Dialog { .. } => (
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
                WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME,
            ),
            Kind::Popup { .. } => (WS_POPUP, WS_EX_TOOLWINDOW | WS_EX_TOPMOST),
            Kind::Picture { through, .. } => (
                WS_POPUP,
                WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | if through { WS_EX_TRANSPARENT } else { none },
            ),
            Kind::Veil(_) => (
                WS_POPUP,
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            ),
            Kind::Ear => (WS_POPUP, WS_EX_TOOLWINDOW),
        }
    }
}

/// How a window with a caption of ours is framed.
#[derive(Clone)]
pub struct Framed {
    pub route: Route,
    /// The product's switch for a corner of its own.
    pub corner: bool,
    pub look: Look,
}

/// What a window is made with.
pub struct Plan<'a> {
    pub kind: Kind<'a>,
    pub title: &'a str,
    /// The whole window on the screen ([`screen::placed`], [`screen::centred`]).
    pub at: Pixels,
    pub sizes: Sizes,
    /// Only for [`Kind::Main`], [`Kind::Installer`] and [`Kind::Dialog`].
    pub framed: Option<Framed>,
}

#[test]
fn setup_is_fixed_with_either_corner_policy() {
    use crate::ui::frame::{self, Caption, Corner, Grip, Hit, Room, Stance};
    let setup = Kind::Installer { owner: None };
    assert!(setup.framed() && !setup.sizable());
    assert_eq!(setup.framed(), Kind::Main.framed());
    for contrast in [true, false] {
        let room = Room {
            wanted: true,
            windows11: true,
            composed: true,
            remote: false,
            contrast,
        };
        for stance in [Stance::Normal, Stance::Minimised, Stance::Normal] {
            assert_eq!(
                Corner::of(room, stance),
                if contrast || stance != Stance::Normal {
                    Corner::Round
                } else {
                    Corner::Squircle
                }
            );
        }
        for mirrored in [false, true] {
            let caption = Caption {
                mirrored,
                ..Default::default()
            };
            for n in 0..600 {
                for point in [(n, 0), (0, n), (599, n), (n, 599)] {
                    assert_eq!(
                        frame::hit(point, (600, 600), Grip::Fixed, &caption),
                        Hit::Caption
                    );
                }
            }
        }
    }
}

/// How it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Hidden,
    Normal,
    /// Without the keyboard, which stays where it is.
    Beside,
    Maximised,
    Minimised,
    /// As it was before it was minimised or maximised.
    Restored,
}

/// The pointer over a window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow,
    Hand,
    Text,
    /// Across: a divider between two columns.
    Divide,
    /// The program is busy and hears nothing.
    Wait,
    /// It is busy and hears.
    Starting,
}

impl super::Window {
    /// Its client area is never made narrower than `width` DIPs from here on. Its size is left as it is.
    pub fn hold_width(&self, width: f32) {
        self.inner.sizes.set(self.sizes().held_to(width))
    }
}
