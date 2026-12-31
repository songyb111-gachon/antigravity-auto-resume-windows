//! The window's outer edge: its own corner with a hairline and a shadow where nothing stands against one, Windows' round
//! corner otherwise (SoftWindowShape.cs `WindowCorner`; WINDOW-DESIGN.md 3.6; seat W0a).
//!
//! The corner is cut in one of two ways ([`Route`]), chosen as the window is made; [`rim`] works out the pixels both
//! have in common, [`cut`] has the two, [`layer`] the memory of the companion's picture. What is seen is today's window
//! either way (the maintainer, 2026-12-23): the companion's picture is the C# window's to the byte, which `rim`'s
//! tests hold.
//!
//! A window and its companion move in one message ([`Edge::sync`] is called inside the one that moved the window), and
//! nothing the companion does is ever asked for by the person's hand: no focus, no pointer, no place in the taskbar.

pub mod cut;
pub mod layer;
pub mod rim;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    DWMWINDOWATTRIBUTE, DwmIsCompositionEnabled, DwmSetWindowAttribute,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, HTTRANSPARENT, IsIconic, IsZoomed, MA_NOACTIVATE, SM_REMOTESESSION,
    SPI_GETHIGHCONTRAST, SW_HIDE, SW_SHOWNOACTIVATE, SWP_SHOWWINDOW, ShowWindow,
    SystemParametersInfoW, WINDOWPOS, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_SHOWWINDOW,
    WM_WINDOWPOSCHANGING, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    WS_POPUP,
};
use windows::core::{BOOL, s, w};

pub use self::cut::Content;
use self::cut::Cut;
use self::layer::Picture;
use self::rim::{Corners, Look, Rim};
use super::frame::{Corner, Room, Stance};
use super::window::raw::{Class, Make, Own, Procedure};
use super::{DrawError, Drawn, Pixels, dpi, window};

/// How a window's own corner is cut. Which one the product uses is for a measurement on the screen to say: the one that
/// looks as today's window does, its letters included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// A: Windows composes the window's own smooth edge by its alpha; the companion is the shadow alone.
    Composed,
    /// B, today's: a region with hard edges, the companion painting the smooth edge, the hairline and the shadow.
    Region,
}

/// Its own rounded corners, and the snap layouts over a maximise button.
pub fn windows_11() -> bool {
    static WINDOWS_11: OnceLock<bool> = OnceLock::new();
    *WINDOWS_11.get_or_init(|| {
        crate::measurehands::windows_build()
            .and_then(|version| {
                let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
                Some((parts.next()??, parts.nth(1)??))
            })
            .is_some_and(|(major, build)| major >= 10 && build >= 22000)
    })
}

impl Room {
    /// What Windows says now; `wanted` is the product's own switch.
    pub fn now(wanted: bool) -> Room {
        let found = Room::asked(wanted);
        #[cfg(feature = "repeat-probe")]
        if let Some(look) = super::elsewhere::look() {
            return Room {
                contrast: look.contrast,
                ..found
            };
        }
        found
    }
    fn asked(wanted: bool) -> Room {
        let windows11 = windows_11();
        let mut contrast = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        // SAFETY: three questions; the structure is of this frame and says its own size.
        unsafe {
            let asked = SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                Some((&raw mut contrast).cast()),
                Default::default(),
            );
            Room {
                wanted,
                windows11,
                composed: DwmIsCompositionEnabled().map_or(true, BOOL::as_bool),
                remote: GetSystemMetrics(SM_REMOTESESSION) != 0,
                contrast: asked.is_ok() && contrast.dwFlags.contains(HCF_HIGHCONTRASTON),
            }
        }
    }
}

/// How `window` stands now.
pub(super) fn stance(window: HWND) -> Stance {
    type Asked = unsafe extern "system" fn(HWND) -> BOOL;
    static ARRANGED: OnceLock<Option<Asked>> = OnceLock::new();
    let arranged = ARRANGED.get_or_init(|| {
        // SAFETY: user32 is loaded wherever a window is; `IsWindowArranged` (Windows 10 1903 on, in no import library)
        // is BOOL(HWND).
        unsafe {
            let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
            let found = GetProcAddress(user32, s!("IsWindowArranged"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                Asked,
            >(found))
        }
    });
    // SAFETY: questions about a window; a handle that is gone answers no.
    unsafe {
        if IsIconic(window).as_bool() {
            Stance::Minimised
        } else if IsZoomed(window).as_bool() {
            Stance::Maximised
        } else if arranged.is_some_and(|asked| asked(window).as_bool()) {
            Stance::Arranged
        } else {
            Stance::Normal
        }
    }
}

/// Tells the desktop's composer one thing about a window. A Windows that does not know it does as it always did.
pub(super) fn attribute(window: HWND, which: DWMWINDOWATTRIBUTE, value: i32) -> bool {
    // SAFETY: a number of this frame, of the size every attribute used here has.
    unsafe {
        DwmSetWindowAttribute(
            window,
            which,
            (&raw const value).cast(),
            size_of::<i32>() as u32,
        )
        .is_ok()
    }
}

/// DWMWA_USE_IMMERSIVE_DARK_MODE as Windows 10 had it before 20H1.
const DARK_BEFORE_20H1: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(19);

/// Asks for Windows' dark frame, or the light one back, by the number this Windows knows it by.
pub(super) fn darken(dark: bool, ask: impl Fn(DWMWINDOWATTRIBUTE, i32) -> bool) {
    if !ask(DWMWA_USE_IMMERSIVE_DARK_MODE, dark.into()) {
        ask(DARK_BEFORE_20H1, dark.into());
    }
}

#[test]
fn an_older_windows_is_asked_for_the_dark_frame_by_its_own_number() {
    for (known, asked) in [(20, vec![(20, 1)]), (19, vec![(20, 1), (19, 1)])] {
        let seen = std::cell::RefCell::new(vec![]);
        darken(true, |which, on| {
            seen.borrow_mut().push((which.0, on));
            which.0 == known
        });
        assert_eq!(seen.into_inner(), asked);
    }
}

/// What the companion may do now, asked by its own procedure too: Windows shows an owned window again with its owner,
/// maximised or not.
struct Gate {
    window: HWND,
    corner: Cell<Corner>,
    /// The window is kept off the screen until its first picture.
    held: Cell<bool>,
    /// There is a picture of the companion as the window is.
    pictured: Cell<bool>,
}

impl Gate {
    fn open(&self) -> bool {
        window::shown(self.window)
            && self.pictured.get()
            && !self.held.get()
            && self.corner.get() == Corner::Squircle
            && !matches!(stance(self.window), Stance::Minimised | Stance::Maximised)
    }
}

impl Procedure for Gate {
    fn message(&self, _: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match message {
            WM_NCHITTEST => Some(LRESULT(HTTRANSPARENT as isize)),
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_SHOWWINDOW if w.0 != 0 && !self.open() => Some(LRESULT(0)),
            WM_WINDOWPOSCHANGING if l.0 != 0 && !self.open() => {
                // SAFETY: Windows hands this message the structure, to be read and changed until it is answered.
                unsafe { (*(l.0 as *mut WINDOWPOS)).flags &= !SWP_SHOWWINDOW };
                None
            }
            _ => None,
        }
    }
}

struct Companion {
    window: Own,
    /// Kept only while it is seen through: Windows has its own copy of what was laid.
    picture: Option<Picture>,
}

/// What the window's shape was made for.
#[derive(Clone, Copy, PartialEq)]
struct Shaped {
    size: (i32, i32),
    scale: f32,
}

struct State {
    cut: Box<dyn Cut>,
    look: Look,
    corners: Corners,
    shaped: Option<Shaped>,
    span: i32,
    companion: Option<Companion>,
    alpha: u8,
    failed: Option<DrawError>,
}

impl State {
    fn unpicture(&mut self) {
        if let Some(companion) = &mut self.companion {
            companion.picture = None;
        }
    }
}

/// The outer edge of one window. Everything that moves, sizes or shows the window is followed by a [`Edge::sync`].
pub struct Edge {
    route: Route,
    gate: Rc<Gate>,
    state: RefCell<State>,
    again: Cell<bool>,
    wanted: bool,
    preferred: Cell<bool>,
}

impl Edge {
    /// For a window made with [`Route::style`]. `wanted` is the product's switch for corners of its own.
    pub(super) fn new(window: HWND, route: Route, wanted: bool, look: Look) -> Drawn<Edge> {
        Ok(Edge {
            route,
            gate: Rc::new(Gate {
                window,
                corner: Cell::new(Corner::of(Room::now(wanted), stance(window))),
                held: Cell::new(false),
                pictured: Cell::new(false),
            }),
            state: RefCell::new(State {
                cut: route.cut(window)?,
                look,
                corners: Corners::default(),
                shaped: None,
                span: 0,
                companion: None,
                alpha: 255,
                failed: None,
            }),
            again: Cell::new(false),
            wanted,
            preferred: Cell::new(false),
        })
    }

    pub fn route(&self) -> Route {
        self.route
    }

    /// The corner the window has.
    pub fn corner(&self) -> Corner {
        self.gate.corner.get()
    }

    /// The corner it should have as it stands: asked while Windows works out its client area, which is before
    /// [`Edge::sync`].
    pub fn due(&self) -> Corner {
        let failed = self
            .state
            .try_borrow()
            .is_ok_and(|state| state.failed.is_some());
        Corner::of(Room::now(self.wanted && !failed), stance(self.gate.window))
    }

    /// How far along each edge the cut-away corner reaches; 0 while the corner is Windows'.
    pub fn span(&self) -> i32 {
        match self.state.try_borrow() {
            Ok(state) if self.corner() == Corner::Squircle => state.span,
            _ => 0,
        }
    }

    /// Takes the companion off the screen where it may not be there any more.
    pub(super) fn shut(&self) {
        if !self.gate.open()
            && let Ok(state) = self.state.try_borrow()
            && let Some(companion) = &state.companion
        {
            show(companion.window.handle(), false);
        }
    }

    /// Keeps the companion off the screen while the window is.
    pub fn hold(&self, held: bool) -> Synced {
        self.gate.held.set(held);
        self.sync()
    }

    /// The theme or the design changed.
    pub fn dress(&self, look: Look) -> Synced {
        if let Ok(mut state) = self.state.try_borrow_mut() {
            state.look = look;
            state.corners.forget();
            state.shaped = None;
            state.unpicture();
        }
        self.sync()
    }

    /// The companion as strong as a window that fades in is.
    pub fn fade(&self, alpha: u8) -> Drawn<()> {
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return Ok(());
        };
        if state.alpha == alpha {
            return Ok(());
        }
        state.alpha = alpha;
        let Some(shaped) = state.shaped.filter(|_| self.gate.pictured.get()) else {
            return Ok(());
        };
        let (at, margin) = (place(self.gate.window), rim::margin(shaped.scale));
        self.shape(&mut state, shaped, (at.x - margin, at.y - margin))
    }

    /// What a composed window shows.
    pub fn show(&self, content: Option<&Content>) -> Drawn<()> {
        self.state.borrow_mut().cut.show(content)
    }

    /// Brings the edge to where and how the window is now. Called again inside itself - giving a window a region sends
    /// it messages - it is looked at once more when the first call is done.
    pub fn sync(&self) -> Synced {
        let mut done = Synced::default();
        let Ok(mut state) = self.state.try_borrow_mut() else {
            self.again.set(true);
            return done;
        };
        for _ in 0..4 {
            self.again.set(false);
            let due = Corner::of(
                Room::now(self.wanted && state.failed.is_none()),
                stance(self.gate.window),
            );
            if due != self.corner() {
                done.changed = true;
                self.become_corner(&mut state, due);
            } else if !self.preferred.get() {
                self.prefer();
            }
            if due == Corner::Squircle
                && let Err(error) = self.follow(&mut state)
            {
                // A corner that cannot be made is Windows' round one, for the rest of the window's life.
                done.changed = true;
                done.fault = Some(error);
                state.failed = Some(error);
                self.become_corner(&mut state, Corner::Round);
            }
            if !self.again.get() {
                break;
            }
        }
        done
    }

    fn become_corner(&self, state: &mut State, corner: Corner) {
        self.gate.corner.set(corner);
        if corner != Corner::Squircle {
            state.shaped = None;
            state.unpicture();
            state.cut.whole();
            if let Some(companion) = &state.companion {
                show(companion.window.handle(), false);
            }
        }
        self.prefer();
    }

    /// Asks Windows for no corner of its own under ours: the two would show one through the other.
    fn prefer(&self) {
        self.preferred.set(true);
        let corner = match self.corner() {
            Corner::Squircle => DWMWCP_DONOTROUND,
            Corner::Round | Corner::Square => DWMWCP_ROUND,
        };
        attribute(self.gate.window, DWMWA_WINDOW_CORNER_PREFERENCE, corner.0);
    }

    /// The window has its own corner: cut to its size, the companion at its place.
    fn follow(&self, state: &mut State) -> Drawn<()> {
        let at = place(self.gate.window);
        let now = Shaped {
            size: (at.w, at.h),
            scale: dpi::of_window(self.gate.window).scale(),
        };
        let margin = rim::margin(now.scale);
        let beside = (at.x - margin, at.y - margin);
        let lost = self.gate.pictured.get() && !state.cut.holds();
        if state.shaped != Some(now) || lost {
            self.shape(state, now, beside)?;
        } else if let Some(companion) = &state.companion {
            layer::slide(companion.window.handle(), beside)?;
        }
        if let Some(companion) = &state.companion {
            show(companion.window.handle(), self.gate.open());
        }
        Ok(())
    }

    fn shape(&self, state: &mut State, now: Shaped, beside: (i32, i32)) -> Drawn<()> {
        let rim = state.corners.rim(&state.look, now.size, now.scale);
        state.shaped = Some(now);
        if !rim.fits() {
            state.span = 0;
            self.gate.pictured.set(false);
            state.cut.whole();
            return Ok(());
        }
        state.span = rim.span();
        state.cut.cut(&rim)?;
        self.picture(state, &rim, beside)
    }

    fn picture(&self, state: &mut State, rim: &Rim, beside: (i32, i32)) -> Drawn<()> {
        let size = rim.companion();
        let companion = match state.companion.take() {
            Some(kept) => kept,
            None => Companion {
                window: self.companion()?,
                picture: None,
            },
        };
        let companion = state.companion.insert(companion);
        let picture = match companion.picture.take() {
            Some(kept) if kept.size() == size => kept,
            _ => {
                let mut made = Picture::new(size)?;
                rim.compose(&state.look, state.cut.cover(), made.bytes());
                made
            }
        };
        picture.lay(companion.window.handle(), beside, state.alpha)?;
        companion.picture = (state.alpha != 255).then_some(picture);
        self.gate.pictured.set(true);
        Ok(())
    }

    fn companion(&self) -> Drawn<Own> {
        Own::new(
            Make {
                class: Class::Beside,
                style: WS_POPUP,
                extended: WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                owner: Some(self.gate.window),
                at: Pixels::default(),
                title: "",
            },
            self.gate.clone(),
        )
    }

    #[cfg(test)]
    fn companion_handle(&self) -> Option<HWND> {
        let state = self.state.borrow();
        state.companion.as_ref().map(|made| made.window.handle())
    }
}

/// What a [`Edge::sync`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[must_use = "a corner that changed needs the client area worked out again"]
pub struct Synced {
    pub changed: bool,
    /// The corner could not be made; the window has Windows' from here on.
    pub fault: Option<DrawError>,
}

fn place(window: HWND) -> Pixels {
    window::place(window)
}

fn show(window: HWND, on: bool) {
    if written_down(on) {
        return;
    }
    // SAFETY: a window of ours; it is shown without being made active.
    let _ = unsafe { ShowWindow(window, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
}

#[cfg(not(test))]
fn written_down(_: bool) -> bool {
    false
}

/// No test puts anything on the screen: what would be is written down.
#[cfg(test)]
fn written_down(on: bool) -> bool {
    tests::SHOWN.replace(on) || on
}

#[cfg(test)]
mod tests;
