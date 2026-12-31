//! A window: from its creation to its end one owner, what happens to it in few typed words, and the frame Windows is
//! told of it (WINDOW-DESIGN.md 3.2, 3.3, 3.6; seat W0a).
//!
//! | here | what |
//! |---|---|
//! | [`Window`] | the owner: made by [`Window::new`], gone when it is dropped |
//! | [`Event`] | everything that happens to it |
//! | [`Receiver`] | who is told: one for all the windows of a thread, or one for each |
//! | [`answer`] | what Windows is answered, from what the window was told before |
//! | [`raw`] | the handle, and the one procedure |
//!
//! **Order and being called inside a call.** Almost every call on a window makes Windows send it messages before the
//! call returns. What Windows has to know at once is answered from what the window was told ([`Window::set_caption`],
//! [`Window::set_sizes`]); what the receiver has to know waits in a line until nothing of the receiver runs, and is told
//! in the order it happened. So [`Receiver::event`] is never called inside itself.
//!
//! **Threads.** A window belongs to the thread that made it; the types here say so (none can be sent). Another thread
//! has a [`Waker`].

mod answer;
mod event;
mod files;
mod input;
pub mod modal;
mod plan;
#[cfg(feature = "access-probe")]
mod probe;
pub(super) mod raw;
mod watch;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmFlush};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, IsWindowEnabled, ReleaseCapture, SetCapture, SetFocus,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetMenuStringW, GetSystemMenu, GetWindowLongPtrW, GetWindowRect, IsWindowVisible,
    LWA_ALPHA, MF_BYCOMMAND, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SW_HIDE,
    SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes, SetTimer,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE,
    WS_EX_LAYERED,
};
use windows::core::HSTRING;

pub use self::event::{Around, Event, Fault, Held, Id, Key, Pointer, Press};
pub use self::plan::{Cursor, Framed, Kind, Plan, Show};
use self::raw::{Class, Make, Own};
use self::watch::Watching;
use super::device::Host;
use super::dpi::{self, Dpi};
use super::edge::layer::Picture;
use super::edge::rim::Look;
use super::edge::{Content, Edge, Synced, attribute, darken, stance};
use super::frame::{Button, Caption, Corner, Edges, Pressing, Sight, Sizes, Stance, Unseen};
use super::r#loop::Waker;
use super::peer::{self, Request};
use super::{Drawn, Pixels, Step, screen};

/// Is told what happens to windows. No panic of its leaves it: the event is lost, and [`Fault::Panicked`] follows.
pub trait Receiver {
    fn event(&mut self, window: Id, event: Event);
}

/// Answers a message of Windows' that another module of `ui` is asked for: the access tree, the text field.
pub(super) type Asked = Box<dyn Fn(u32, WPARAM, LPARAM) -> Option<isize>>;

/// Whether the program opens what it is asked for.
type Opens = dyn Fn(&Request) -> bool;

/// Everything a message is answered from.
struct Inner {
    id: Id,
    framed: bool,
    sizable: bool,
    active: bool,
    styles: (WINDOW_STYLE, WINDOW_EX_STYLE),
    /// Null before the first message, and after the last.
    window: Cell<HWND>,
    receiver: Weak<RefCell<dyn Receiver>>,
    line: RefCell<VecDeque<Event>>,
    telling: Cell<bool>,
    later: Cell<bool>,
    edge: RefCell<Option<Rc<Edge>>>,
    caption: RefCell<Caption>,
    pressing: Cell<Pressing>,
    sizes: Cell<Sizes>,
    dpi: Cell<Dpi>,
    sight: Cell<Sight>,
    /// Held off the screen until it is drawn.
    veiled: Cell<bool>,
    cursor: Cell<Cursor>,
    dark: Cell<bool>,
    /// Which area the pointer's leaving is asked for.
    tracked: Cell<(bool, bool)>,
    high: Cell<u16>,
    opens: RefCell<Option<Box<Opens>>>,
    asked: RefCell<Vec<Rc<Asked>>>,
    waker: RefCell<Option<Waker>>,
    held: Cell<u32>,
    sessions: modal::Observers,
}

impl Inner {
    fn edge(&self) -> Option<Rc<Edge>> {
        self.edge.try_borrow().ok()?.clone()
    }

    fn tell(&self, event: Event) {
        self.line.borrow_mut().push_back(event);
    }

    /// Tells the receiver what waits, unless it is being told already: whoever does goes on until the line is empty.
    fn deliver(&self) {
        if self.telling.replace(true) {
            return;
        }
        while !self.line.borrow().is_empty() {
            let Some(receiver) = self.receiver.upgrade() else {
                self.line.borrow_mut().clear();
                break;
            };
            let Ok(mut receiver) = receiver.try_borrow_mut() else {
                // Something of the receiver's is running and made this happen: once it is done.
                if !self.later.replace(true) {
                    self.post(answer::LATER);
                }
                break;
            };
            let Some(event) = self.line.borrow_mut().pop_front() else {
                break;
            };
            let last = event == Event::Fault(Fault::Panicked);
            let told = catch_unwind(AssertUnwindSafe(|| receiver.event(self.id, event)));
            if told.is_err() && !last {
                self.tell(Event::Fault(Fault::Panicked));
            }
        }
        self.telling.set(false);
    }

    fn post(&self, message: u32) {
        // SAFETY: a number to a window of this thread's; one that is gone makes the call fail.
        let _ = unsafe { PostMessageW(Some(self.window.get()), message, WPARAM(0), LPARAM(0)) };
    }

    fn see(&self, why: Unseen, holds: bool) {
        let mut sight = self.sight.get();
        let changed = sight.set(why, holds);
        self.sight.set(sight);
        if let Some(seen) = changed {
            self.tell(Event::Seen(seen));
        }
    }

    fn synced(&self, synced: Synced) {
        if synced.changed {
            // Once this message is over: Windows works out the client area again, now for the other corner.
            self.post(answer::REFRAME);
            if let Some(edge) = self.edge() {
                self.tell(Event::Corner(edge.corner()));
            }
        }
        if let Some(error) = synced.fault {
            self.tell(Event::Fault(Fault::Edge(error)));
        }
    }

    /// The frame round the client area as the window stands: none while its corner is its own.
    fn frame(&self, dpi: Dpi) -> Edges {
        let own = self
            .edge()
            .is_some_and(|edge| edge.due() == Corner::Squircle);
        if own || !self.framed {
            Edges::default()
        } else {
            dpi::frame(self.styles.0, self.styles.1, dpi)
        }
    }

    /// It is drawn: brought onto the screen, its edge with it.
    fn unveil(&self) {
        if !self.veiled.replace(false) {
            return;
        }
        attribute(self.window.get(), DWMWA_CLOAK, 0);
        self.see(Unseen::Hidden, !shown(self.window.get()));
        if let Some(edge) = self.edge() {
            self.synced(edge.hold(false));
        }
    }
}

/// Whether Windows shows the window, held off the screen or not.
pub(super) fn shown(window: HWND) -> bool {
    // SAFETY: a question about a window.
    pretended() || unsafe { IsWindowVisible(window) }.as_bool()
}

#[cfg(not(test))]
fn pretended() -> bool {
    false
}

#[cfg(test)]
fn pretended() -> bool {
    tests::PRETEND.get()
}

/// Where a window is on the screen, Windows' frame round it included; empty for one that is gone.
pub(super) fn place(window: HWND) -> Pixels {
    let mut rect = RECT::default();
    // SAFETY: one rectangle of this frame is written.
    let _ = unsafe { GetWindowRect(window, &mut rect) };
    screen::from_rect(&rect)
}

fn move_to(
    window: HWND,
    at: Pixels,
    more: windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS,
) {
    // SAFETY: a window of this thread's; one that is gone makes the call fail.
    let _ = unsafe {
        SetWindowPos(
            window,
            None,
            at.x,
            at.y,
            at.w,
            at.h,
            SWP_NOZORDER | SWP_NOACTIVATE | more,
        )
    };
}

/// Works out the client area again.
fn reframe(window: HWND) {
    move_to(
        window,
        Pixels::default(),
        SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
    );
}

/// An owner that takes no input while a dialog of its is there.
struct Hold(Rc<Inner>);

impl Hold {
    fn new(owner: &Window) -> Hold {
        let inner = owner.inner.clone();
        inner.held.set(inner.held.get() + 1);
        // SAFETY: a window of this thread's.
        let _ = unsafe { EnableWindow(inner.window.get(), false) };
        Hold(inner)
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.held.set(self.0.held.get() - 1);
        if self.0.held.get() == 0 && !self.0.window.get().is_invalid() {
            // SAFETY: a window of this thread's; one that is gone makes the call fail.
            let _ = unsafe { EnableWindow(self.0.window.get(), true) };
        }
    }
}

/// A window of this thread's.
pub struct Window {
    // In the order they end. The owner takes input again before the dialog is gone, or Windows would give the keyboard to
    // another program.
    hold: Option<Hold>,
    watching: Option<Watching>,
    own: Own,
    inner: Rc<Inner>,
}

impl Window {
    /// Makes it, hidden. One with a caption stays off the screen after it is shown until [`Window::drawn`].
    pub fn new<R: Receiver + 'static>(plan: Plan<'_>, receiver: &Rc<RefCell<R>>) -> Drawn<Window> {
        Self::make(plan, receiver, false)
    }

    /// A separate class so a peer lookup cannot find the measuring window.
    /// Never show, activate or call drawn() on this window.
    #[doc(hidden)]
    pub fn unshown<R: Receiver + 'static>(
        plan: Plan<'_>,
        receiver: &Rc<RefCell<R>>,
    ) -> Drawn<Window> {
        let w = Self::make(plan, receiver, true)?;
        if !w.inner.veiled.get() || peer::cloaked(w.handle()) == 0 || shown(w.handle()) {
            return Err(super::DrawError {
                step: "hidden window cloak",
                code: -1,
            });
        }
        Ok(w)
    }

    fn make<R: Receiver + 'static>(
        plan: Plan<'_>,
        receiver: &Rc<RefCell<R>>,
        probe: bool,
    ) -> Drawn<Window> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let receiver: Rc<RefCell<dyn Receiver>> = receiver.clone();
        let kind = plan.kind;
        let framed = plan.framed.filter(|_| kind.framed());
        let mut styles = kind.styles();
        if let Some(framed) = &framed {
            styles.1 |= framed.route.style();
        }
        let class = if probe {
            use windows::Win32::UI::WindowsAndMessaging::{WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW};
            styles.1 |= WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            Class::Probe
        } else {
            match kind {
                Kind::Main | Kind::Installer { owner: None } => Class::Main,
                _ => Class::Beside,
            }
        };
        let inner = Rc::new(Inner {
            id: Id(NEXT.fetch_add(1, Ordering::Relaxed)),
            framed: kind.framed(),
            sizable: kind.sizable(),
            active: !matches!(kind, Kind::Picture { .. } | Kind::Veil(_)),
            styles,
            window: Cell::default(),
            receiver: Rc::downgrade(&receiver),
            line: RefCell::default(),
            telling: Cell::default(),
            later: Cell::default(),
            edge: RefCell::default(),
            caption: RefCell::default(),
            pressing: Cell::default(),
            sizes: Cell::new(plan.sizes),
            dpi: Cell::new(Dpi::PLAIN),
            sight: Cell::new(Sight::hidden()),
            veiled: Cell::default(),
            cursor: Cell::default(),
            dark: Cell::default(),
            tracked: Cell::default(),
            high: Cell::default(),
            opens: RefCell::default(),
            asked: RefCell::default(),
            waker: RefCell::default(),
            held: Cell::default(),
            sessions: Default::default(),
        });
        let make = Make {
            class,
            style: styles.0,
            extended: styles.1,
            owner: kind.owner(),
            at: plan.at,
            title: plan.title,
        };
        let own = Own::new(make, inner.clone())?;
        let handle = own.handle();
        inner.dpi.set(dpi::of_window(handle));
        *inner.waker.borrow_mut() = Some(Waker::of(handle));
        let mut window = Window {
            hold: None,
            watching: None,
            own,
            inner,
        };
        if let Some(framed) = framed {
            window.frame(handle, framed)?;
        }
        if let Kind::Dialog {
            owner, holds: true, ..
        } = kind
        {
            window.hold = Some(Hold::new(owner));
        }
        Ok(window)
    }

    fn frame(&mut self, handle: HWND, framed: Framed) -> Drawn<()> {
        let edge = Edge::new(handle, framed.route, framed.corner, framed.look)?;
        *self.inner.edge.borrow_mut() = Some(Rc::new(edge));
        self.watching = Some(Watching::new(handle));
        reframe(handle);
        if attribute(handle, DWMWA_CLOAK, 1) {
            self.inner.veiled.set(true);
            if let Some(edge) = self.inner.edge() {
                self.inner.synced(edge.hold(true));
            }
        }
        Ok(())
    }

    pub fn id(&self) -> Id {
        self.inner.id
    }

    pub(super) fn handle(&self) -> HWND {
        self.own.handle()
    }

    /// Windows' number for it, for a program that is asked for one.
    pub fn number(&self) -> isize {
        self.handle().0 as isize
    }

    /// What its [`Canvas`](super::device::Canvas) draws for.
    pub fn host(&self) -> Host {
        match self.inner.edge() {
            Some(edge) => edge.route().host(self.handle()),
            None => Host::Window(self.number()),
        }
    }

    /// What a window composed by its alpha shows (route A); nothing to be done by route B.
    pub fn show_content(&self, content: Option<&Content>) -> Drawn<()> {
        self.inner.edge().map_or(Ok(()), |edge| edge.show(content))
    }

    pub fn dpi(&self) -> Dpi {
        self.inner.dpi.get()
    }

    pub fn stance(&self) -> Stance {
        stance(self.handle())
    }

    /// The outer corner it has.
    pub fn corner(&self) -> Corner {
        self.inner
            .edge()
            .map_or(Corner::Square, |edge| edge.corner())
    }

    /// Where it is on the screen, with Windows' frame round it.
    pub fn place(&self) -> Pixels {
        place(self.handle())
    }

    /// Whether anybody can see it.
    pub fn seen(&self) -> bool {
        self.inner.sight.get().seen()
    }

    pub fn show(&self, how: Show) {
        let window = self.handle();
        if self.inner.veiled.get() && how != Show::Hidden {
            // Drawn or not, it comes: a window that never does looks like a program that did not start.
            // SAFETY: a timer of this window's own, gone with it.
            unsafe { SetTimer(Some(window), answer::UNVEIL, 500, None) };
        }
        let command = match how {
            Show::Hidden => SW_HIDE,
            Show::Normal => SW_SHOWNORMAL,
            Show::Beside => SW_SHOWNOACTIVATE,
            Show::Maximised => SW_MAXIMIZE,
            Show::Minimised => SW_MINIMIZE,
            Show::Restored => SW_RESTORE,
        };
        // SAFETY: a window of this thread's.
        let _ = unsafe { ShowWindow(window, command) };
        self.inner.deliver();
    }

    /// The first frame is on its way: the window and its edge come on together, once Windows has taken it.
    pub fn drawn(&self) {
        if self.inner.veiled.get() {
            // SAFETY: waits for the desktop's composer, which answers at once where there is none.
            let _ = unsafe { DwmFlush() };
            self.inner.unveil();
            self.inner.deliver();
        }
    }

    /// The canvas said that nobody could see the frame ([`super::device::Shown::Covered`]): until somebody can.
    pub fn covered(&mut self) {
        if let Some(watching) = &mut self.watching
            && watching.uncovering()
        {
            self.inner.see(Unseen::Covered, true);
        }
        self.inner.deliver();
    }

    /// Draw soon: [`Event::Paint`].
    pub fn redraw(&self) {
        // SAFETY: a window of this thread's.
        let _ = unsafe { InvalidateRect(Some(self.handle()), None, false) };
    }

    pub fn move_to(&self, at: Pixels) {
        move_to(self.handle(), at, Default::default());
        self.inner.deliver();
    }

    /// The client area at another size, the top left where it is.
    pub fn set_sizes(&self, sizes: Sizes) {
        self.inner.sizes.set(sizes);
        if self.stance() == Stance::Normal {
            let dpi = self.dpi();
            let (w, h) = sizes.window(dpi, self.inner.frame(dpi));
            move_to(self.handle(), Pixels::new(0, 0, w, h), SWP_NOMOVE);
        }
        self.inner.deliver();
    }

    pub fn sizes(&self) -> Sizes {
        self.inner.sizes.get()
    }

    /// Where the parts of the caption are, each time they were laid out.
    pub fn set_caption(&self, caption: Caption) {
        *self.inner.caption.borrow_mut() = caption;
    }

    /// The theme or the design changed.
    pub fn dress(&self, look: Look, dark: bool) {
        self.set_dark(dark);
        if let Some(edge) = self.inner.edge() {
            self.inner.synced(edge.dress(look));
        }
        self.inner.deliver();
    }

    pub fn is_dark(&self) -> bool {
        self.inner.dark.get()
    }

    /// Windows' own border and menu in dark, where it draws them.
    pub fn set_dark(&self, dark: bool) {
        self.inner.dark.set(dark);
        darken(dark, |which, on| attribute(self.handle(), which, on));
    }

    pub fn set_title(&self, title: &str) {
        // SAFETY: a text of this frame.
        let _ = unsafe { SetWindowTextW(self.handle(), &HSTRING::from(title)) };
    }

    pub fn set_cursor(&self, cursor: Cursor) {
        if self.inner.cursor.replace(cursor) != cursor {
            input::cursor_again(self.handle());
        }
    }

    /// The pointer's messages come here until its button comes up, wherever it goes.
    pub fn capture(&self, on: bool) {
        // SAFETY: a window of this thread's.
        unsafe {
            if on {
                SetCapture(self.handle());
            } else {
                let _ = ReleaseCapture();
            }
        }
        self.inner.deliver();
    }

    /// Takes the keyboard, where the window is in front.
    pub fn focus(&self) {
        // SAFETY: a window of this thread's.
        let _ = unsafe { SetFocus(Some(self.handle())) };
        self.inner.deliver();
    }

    /// Whether it takes input: not while a dialog holds it.
    pub fn enabled(&self) -> bool {
        // SAFETY: a question about a window.
        unsafe { IsWindowEnabled(self.handle()) }.as_bool()
    }

    /// Hold input until the replacement shows its first frame. This shares
    /// the dialog hold count, so a release cannot enable a modal owner.
    pub fn hold_input(&self) -> impl Drop + use<> {
        Hold::new(self)
    }

    /// Does what the caption button does, as Windows does it: its own motion, and [`Event::Close`] for the last. After
    /// what is happening now.
    pub fn act(&self, button: Button) {
        answer::act(self.handle(), button);
    }

    /// What Windows calls the button, in its own language: its name and its tooltip.
    pub fn word(&self, button: Button) -> Option<String> {
        let command = match button {
            Button::Minimise => SC_MINIMIZE,
            Button::Maximise if self.stance() == Stance::Maximised => SC_RESTORE,
            Button::Maximise => SC_MAXIMIZE,
            Button::Close => SC_CLOSE,
        };
        let mut text = [0u16; 128];
        // SAFETY: the menu stays the window's; the text is of this frame and its length is given.
        let length = unsafe {
            let menu = GetSystemMenu(self.handle(), false);
            GetMenuStringW(menu, command, Some(&mut text), MF_BYCOMMAND)
        };
        let text = String::from_utf16_lossy(&text[..usize::try_from(length).unwrap_or(0)]);
        answer::command_name(&text)
    }

    /// Its strength while it fades in, its edge with it; 255 for a whole one.
    pub fn fade(&self, alpha: u8) -> Drawn<()> {
        let window = self.handle();
        // SAFETY: a bit of the window's own style, then its strength.
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            let layered = WS_EX_LAYERED.0 as isize;
            if alpha == 255 {
                SetWindowLongPtrW(window, GWL_EXSTYLE, style & !layered);
            } else {
                SetWindowLongPtrW(window, GWL_EXSTYLE, style | layered);
                SetLayeredWindowAttributes(window, Default::default(), alpha, LWA_ALPHA)
                    .step("SetLayeredWindowAttributes")?;
            }
        }
        self.inner.edge().map_or(Ok(()), |edge| edge.fade(alpha))
    }

    /// The picture of a [`Kind::Picture`], where it goes, and how strong.
    pub fn lay(&self, picture: &Picture, at: (i32, i32), alpha: u8) -> Drawn<()> {
        picture.lay(self.handle(), at, alpha)
    }

    /// Takes what a program started beside it asks for: `takes` says of a request whether this window has such a page.
    pub fn open_to_others(&self, takes: impl Fn(&Request) -> bool + 'static) {
        *self.inner.opens.borrow_mut() = Some(Box::new(takes));
        peer::hear(self.handle());
    }

    /// In front, with the keyboard where Windows allows it; above the others where not.
    pub fn come_forward(&self) {
        peer::come_forward(self.handle());
        self.inner.deliver();
    }

    /// Directly behind the window a person is working in; false where that is none to stand behind.
    pub fn stand_behind_front(&self) -> bool {
        peer::stand_behind_front(self.handle())
    }

    /// The window `next`, another program's too, comes in front where this one is.
    pub fn hand_front(&self, next: isize) {
        peer::hand_front(self.handle(), next);
    }

    /// Rings this window from any thread.
    pub fn waker(&self) -> Waker {
        let waker = self.inner.waker.borrow().clone();
        waker.unwrap_or_else(|| {
            // It is gone already, with its owner; what rings then rings for nobody.
            let waker = Waker::of(HWND::default());
            waker.end();
            waker
        })
    }

    #[cfg(test)]
    pub(super) fn edge_of(&self) -> Option<Rc<Edge>> {
        self.inner.edge()
    }

    /// Lets another module of `ui` answer messages before the window does.
    pub(super) fn answer_with(&self, asked: Asked) {
        self.inner.asked.borrow_mut().push(Rc::new(asked));
    }
}

impl Window {
    /// The calling thread's mouse capture, independent of foreground activation.
    pub fn captured(&self) -> bool {
        // SAFETY: GetCapture takes no pointers and returns a borrowed HWND.
        unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetCapture() == self.handle() }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.inner.sessions.notify(modal::Signal::Gone);
        self.hold = None;
        self.watching = None;
        if let Some(edge) = self.inner.edge.take() {
            // The companion goes before the window it belongs to.
            drop(edge);
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
