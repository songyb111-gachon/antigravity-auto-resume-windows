//! A held owner and two owned windows on the same pump. Creation never
//! shows either window. The caller presents the first frame before reveal.
use super::*;
use crate::ui::frame::Bounds;
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::SWP_SHOWWINDOW;

impl Window {
    /// SoftChrome.cs 2630. Ignore invisible resize margins when centring.
    pub fn visible_frame(&self) -> Pixels {
        let full = self.place();
        let mut rect = RECT::default();
        // SAFETY: live window, writable RECT of the size supplied.
        let read = unsafe {
            DwmGetWindowAttribute(
                self.handle(),
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut rect).cast(),
                size_of::<RECT>() as u32,
            )
        };
        let seen = screen::from_rect(&rect);
        if read.is_ok()
            && seen.w > 0
            && seen.h > 0
            && full.common(seen) == seen
            && [
                seen.x - full.x,
                seen.y - full.y,
                full.right() - seen.right(),
                full.bottom() - seen.bottom(),
            ]
            .iter()
            .all(|&n| n <= 64)
        {
            seen
        } else {
            full
        }
    }
}

/// SoftChrome.cs 315, 2619.
pub fn centred(owner: Pixels, work: Pixels, (w, h): (i32, i32)) -> Pixels {
    let mut x = owner.x + (owner.w - w) / 2;
    let mut y = owner.y + (owner.h - h) / 2;
    if work.w > 0 && work.h > 0 {
        x = x.min(work.right() - w).max(work.x);
        y = y.min(work.bottom() - h).max(work.y);
    }
    Pixels::new(x, y, w, h)
}

/// ButtonBase mnemonic syntax, including a literal && and a CJK suffix.
/// A title and a message are literal and must not pass through here.
pub fn button_word(text: &str) -> (String, Option<char>) {
    let mut name = String::new();
    let mut key = None;
    let mut letters = text.chars();
    while let Some(c) = letters.next() {
        if c != '&' {
            name.push(c);
            continue;
        }
        if let Some(next) = letters.next() {
            if next != '&' && key.is_none() {
                key = Some(next);
            }
            name.push(next);
        }
    }
    (name, key)
}

mod veil;
pub struct Veil {
    window: Window,
    picture: Option<Picture>,
    full: u8,
    at: (i32, i32),
}
impl Veil {
    pub fn new<R: Receiver + 'static>(
        owner: &Window,
        receiver: &Rc<RefCell<R>>,
        at: Pixels,
        paint: impl FnOnce(&mut [u8]),
    ) -> Drawn<Self> {
        let mut picture = Picture::new((at.w, at.h))?;
        paint(picture.bytes());
        let window = Self::layer(owner, receiver, at)?;
        Ok(Self {
            window,
            picture: Some(picture),
            full: 255,
            at: (at.x, at.y),
        })
    }
    fn layer<R: Receiver + 'static>(
        owner: &Window,
        receiver: &Rc<RefCell<R>>,
        at: Pixels,
    ) -> Drawn<Window> {
        let window = Window::new(
            Plan {
                kind: Kind::Veil(owner),
                title: "",
                at,
                sizes: Sizes::new((at.w as f32, at.h as f32), (0., 0.)),
                framed: None,
            },
            receiver,
        )?;
        use windows::Win32::UI::WindowsAndMessaging::{HTTRANSPARENT, WM_NCHITTEST};
        window.answer_with(Box::new(|msg, _, _| {
            (msg == WM_NCHITTEST).then_some(HTTRANSPARENT as isize)
        }));
        Ok(window)
    }
    fn behind(&self, dialog: &Window) -> Drawn<()> {
        // SAFETY: two live windows on this thread. Keep the layer out of
        // the topmost band and below the dialog even when it is inactive.
        unsafe {
            SetWindowPos(
                self.window.handle(),
                Some(dialog.handle()),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
        .step("place dialog veil")
    }
}

pub struct Modal {
    veil: RefCell<Option<Rc<Veil>>>,
    placed: Cell<bool>,
    work: Pixels,
    pub dialog: Rc<Window>,
    maximised: Cell<bool>,
}
impl Modal {
    pub fn new<R: Receiver + 'static>(
        plan: Plan<'_>,
        receiver: &Rc<RefCell<R>>,
        work: Pixels,
        veil: Option<Veil>,
    ) -> Drawn<Self> {
        let Kind::Dialog {
            owner, holds: true, ..
        } = plan.kind
        else {
            return Err(crate::ui::DrawError {
                step: "a modal dialog needs a held owner",
                code: 0,
            });
        };
        let dialog = Window::new(plan, receiver)?;
        dialog.set_sizes(dialog.sizes());
        let full = dialog.place();
        let seen = dialog.visible_frame();
        let at = centred(owner.visible_frame(), work, (seen.w, seen.h));
        dialog.move_to(Pixels::new(
            at.x + full.x - seen.x,
            at.y + full.y - seen.y,
            full.w,
            full.h,
        ));
        Ok(Self {
            dialog: Rc::new(dialog),
            maximised: Cell::new(false),
            veil: RefCell::new(veil.map(Rc::new)),
            placed: Cell::new(false),
            work,
        })
    }
    /// SoftChrome.cs 2600-24. Read the current owner and its monitor at first show.
    pub fn prepare(&self, owner: &Window, veil: Option<Veil>) {
        self.veil.replace(veil.map(Rc::new));
        if self.placed.replace(true) || self.dialog.stance() != Stance::Normal {
            return;
        }
        let work = screen::of_window(owner.handle()).map_or(self.work, |m| m.work);
        let full = self.dialog.place();
        let seen = self.dialog.visible_frame();
        let at = first_show(
            owner.visible().then(|| owner.visible_frame()),
            work,
            (seen.w, seen.h),
        );
        self.dialog.move_to(Pixels::new(
            at.x + full.x - seen.x,
            at.y + full.y - seen.y,
            full.w,
            full.h,
        ));
    }
    pub fn fade(&self, alpha: u8) -> Drawn<()> {
        self.dialog.fade(alpha)?;
        let veil = self.veil.borrow().clone();
        if let Some(v) = veil {
            let _ = v.draw(alpha);
        }
        Ok(())
    }
    /// Called once after the first complete paint, and when the owner returns.
    pub fn reveal(&self, alpha: u8) -> Drawn<()> {
        self.fade(alpha)?;
        self.dialog.show(if self.maximised.get() {
            Show::Maximised
        } else {
            Show::Normal
        });
        // Moving a window tells it at once, and what is told may hide the dialog: nothing stays borrowed meanwhile.
        let veil = self.veil.borrow().clone();
        if let Some(v) = veil {
            let _ = v.behind(&self.dialog);
        }
        self.dialog.flush_frame(true, false);
        self.dialog.drawn();
        Ok(())
    }
    pub fn hide(&self) {
        self.maximised
            .set(self.dialog.stance() == Stance::Maximised);
        if let Some(v) = self.veil.take() {
            v.window.show(Show::Hidden);
        }
        self.dialog.show(Show::Hidden);
    }
}
fn first_show(owner: Option<Pixels>, work: Pixels, size: (i32, i32)) -> Pixels {
    centred(owner.unwrap_or(work), work, size)
}
#[cfg(test)]
mod checks {
    use super::*;
    #[test]
    fn centre_and_clamp() {
        // SoftChrome.cs 2610-22. Invisible owner uses the screen. CentreOn only clamps the origin.
        let work = Pixels::new(800, 0, 800, 600);
        assert_eq!(
            first_show(None, work, (200, 100)),
            Pixels::new(1100, 250, 200, 100)
        );
        assert_eq!(
            first_show(Some(Pixels::new(900, 0, 400, 400)), work, (200, 100)),
            Pixels::new(1000, 150, 200, 100)
        );
        assert_eq!(
            first_show(None, work, (900, 700)),
            Pixels::new(800, 0, 900, 700)
        );
        let owner = Pixels::new(-300, 10, 500, 400);
        assert_eq!(
            centred(owner, Pixels::default(), (300, 100)),
            Pixels::new(-200, 160, 300, 100)
        );
        assert_eq!(
            centred(owner, Pixels::new(-100, 0, 800, 200), (300, 100)),
            Pixels::new(-100, 100, 300, 100)
        );
    }
    /// How strong Windows has a window: 255 where it is not layered.
    fn strength(window: HWND) -> u8 {
        use windows::Win32::UI::WindowsAndMessaging::GetLayeredWindowAttributes;
        let mut alpha = 255;
        // SAFETY: a question into a value of this frame.
        let _ = unsafe { GetLayeredWindowAttributes(window, None, Some(&mut alpha), None) };
        alpha
    }
    /// test_gui_v0626_window_fixes: the dialog and the veil over its window come on in the same step, never one before the
    /// other; and Windows, minimising the window under it, does not close it.
    #[test]
    #[ignore = "under gui_lock, never shown"]
    fn the_veil_keeps_step_and_a_minimised_owner_closes_nothing() {
        use super::super::tests::{Book, FAR, HANDED, alone, plan, send};
        use windows::Win32::UI::WindowsAndMessaging::{SW_PARENTCLOSING, WM_SHOWWINDOW};
        struct Heard(RefCell<Vec<Signal>>);
        impl Observer for Heard {
            fn notify(&self, _: bool, signal: Signal) {
                self.0.borrow_mut().push(signal)
            }
            fn input(&self, _: &Event) -> bool {
                false
            }
            fn fading(&self) -> bool {
                false
            }
        }
        let _guard = alone();
        let book = Rc::new(RefCell::new(Book::default()));
        let owner = Window::new(plan(Kind::Main, false), &book).unwrap();
        let kind = Kind::Dialog {
            owner: &owner,
            holds: true,
            sizable: false,
        };
        let full = 51;
        let veil = Veil::flat(&owner, &book, FAR, [full, 0, 0, 0], false).unwrap();
        let modal = Modal::new(plan(kind, false), &book, FAR, veil).unwrap();
        let veil = modal.veil.borrow().clone().unwrap();
        for alpha in [0u8, 1, 40, 128, 254, 255] {
            modal.fade(alpha).unwrap();
            let over = (f64::from(full) * f64::from(alpha) / 255.).round_ties_even() as u8;
            let now = [modal.dialog.handle(), veil.window.handle()].map(strength);
            assert_eq!(now, [alpha, over]);
        }
        let heard = Rc::new(Heard(RefCell::default()));
        let observer: Rc<dyn Observer> = heard.clone();
        modal.dialog.observe(&observer, false);
        HANDED.with_borrow_mut(Vec::clear);
        send(&modal.dialog, WM_SHOWWINDOW, 0, SW_PARENTCLOSING.0 as isize);
        assert!(HANDED.with_borrow(|v| v.iter().all(|(m, _)| *m != WM_SHOWWINDOW)));
        assert!(heard.0.borrow().is_empty() && !shown(modal.dialog.handle()));
        assert!(!owner.enabled(), "it still holds its window");
    }
    /// Its 15 ms wake the whole window's loop: there are none once nothing fades, and it can fade later all the same.
    #[test]
    #[ignore = "under gui_lock, never shown"]
    fn the_pulse_stops_with_the_fade_and_starts_again() {
        use super::super::tests::{Book, FAR, alone, plan, send};
        use windows::Win32::UI::WindowsAndMessaging::{KillTimer, WM_TIMER};
        struct Fades(Cell<u8>);
        impl Observer for Fades {
            fn notify(&self, _: bool, signal: Signal) {
                if signal == Signal::Tick {
                    self.0.set(self.0.get().saturating_sub(1))
                }
            }
            fn input(&self, _: &Event) -> bool {
                false
            }
            fn fading(&self) -> bool {
                self.0.get() > 0
            }
        }
        let _guard = alone();
        let book = Rc::new(RefCell::new(Book::default()));
        let owner = Window::new(plan(Kind::Main, false), &book).unwrap();
        let kind = Kind::Dialog {
            owner: &owner,
            holds: true,
            sizable: false,
        };
        let modal = Modal::new(plan(kind, false), &book, FAR, None).unwrap();
        let fades = Rc::new(Fades(Cell::new(0)));
        let observer: Rc<dyn Observer> = fades.clone();
        let dialog = &modal.dialog;
        // SAFETY: a timer of this test's window; that it could be stopped says that it was there.
        let ticks = || unsafe { KillTimer(Some(dialog.handle()), PULSE) }.is_ok() && dialog.pulse();
        assert!(dialog.observe(&observer, false) && ticks());
        for left in [2, 1] {
            fades.0.set(left);
            assert!(dialog.pulse());
            for now in (0..left).rev() {
                send(dialog, WM_TIMER, PULSE, 0);
                assert_eq!(ticks(), now > 0, "{left} {now}");
            }
        }
        // Nothing to fade at all: hidden, or motion reduced.
        assert!(dialog.pulse());
        send(dialog, WM_TIMER, PULSE, 0);
        assert!(!ticks());
    }
    #[test]
    #[ignore = "under gui_lock, never shown"]
    fn held_until_drop() {
        use super::super::tests::{Book, FAR, alone, plan};
        let _guard = alone();
        let book = Rc::new(RefCell::new(Book::default()));
        let owner = Window::new(plan(Kind::Main, false), &book).unwrap();
        for _ in 0..2 {
            let veil = Veil::new(&owner, &book, FAR, |bytes| bytes.fill(0)).unwrap();
            let kind = Kind::Dialog {
                owner: &owner,
                holds: true,
                sizable: false,
            };
            let modal = Modal::new(plan(kind, false), &book, FAR, Some(veil)).unwrap();
            assert!(!owner.enabled());
            assert!(!shown(modal.dialog.handle()));
            assert!(!shown(
                modal.veil.borrow().as_ref().unwrap().window.handle()
            ));
            modal.fade(0).unwrap();
            modal.fade(255).unwrap();
            drop(modal);
            assert!(owner.enabled());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Close,
    Shutdown,
    Gone,
    ReceiverGone,
    Minimise,
    Restore,
    Move,
    Resize,
    Scale,
    Theme,
    Tick,
    Focus(bool),
    Cues(bool),
}
pub trait Observer {
    fn notify(&self, owner: bool, event: Signal);
    fn input(&self, event: &Event) -> bool;
    fn fading(&self) -> bool;
}
#[derive(Default)]
pub(super) struct Observers(RefCell<Vec<(bool, Weak<dyn Observer>)>>);
impl Observers {
    pub(super) fn input(&self, event: &Event) -> bool {
        let list = self.0.borrow().clone();
        list.into_iter()
            .any(|(owner, w)| !owner && w.upgrade().is_some_and(|s| s.input(event)))
    }
    pub(super) fn notify(&self, e: Signal) -> bool {
        let mut child = false;
        let listeners = self.0.borrow().clone();
        for (owner, weak) in listeners.into_iter().rev() {
            if let Some(s) = weak.upgrade() {
                child |= !owner;
                s.notify(owner, e);
            }
        }
        child
    }
}
const PULSE: usize = 3;
impl Window {
    pub fn observe(&self, observer: &Rc<dyn Observer>, owner: bool) -> bool {
        let mut list = self.inner.sessions.0.borrow_mut();
        list.retain(|(_, w)| w.strong_count() > 0);
        list.push((owner, Rc::downgrade(observer)));
        drop(list);
        owner || self.pulse()
    }
    /// Ticks for as long as an observer of its own fades it in; whether it can.
    pub fn pulse(&self) -> bool {
        // SAFETY: the live dialog owns this timer until destruction.
        unsafe { SetTimer(Some(self.handle()), PULSE, 15, None) != 0 }
    }
    /// Unlike visible(), a minimised window still has WS_VISIBLE.
    pub fn is_shown(&self) -> bool {
        shown(self.handle())
    }
    pub fn visible(&self) -> bool {
        shown(self.handle()) && self.stance() != Stance::Minimised
    }
    pub fn cues(&self) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::*;
        // SAFETY: WM_QUERYUISTATE takes no pointers.
        unsafe {
            SendMessageW(self.handle(), WM_QUERYUISTATE, None, None).0 & UISF_HIDEACCEL as isize
                == 0
        }
    }
    pub fn foreground(&self) -> bool {
        // SAFETY: comparison only.
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() == self.handle() }
    }
    pub fn has_receiver(&self) -> bool {
        self.inner.receiver.strong_count() > 0
    }
    pub fn held(&self) -> bool {
        self.inner.held.get() != 0
    }
    /// Whether a person's input is for it: neither switched off nor lent to a prompt of Windows' own.
    pub fn free(&self) -> bool {
        self.enabled() && !self.held()
    }
    /// Held as [`Window::hold_input`] holds it, but not switched off: for a prompt of Windows' own over it. That prompt
    /// switches its owner off itself and on again before it goes, which is what brings the owner back in front; Windows
    /// would pass over one that was off already. Until then whoever owns this window answers no input for it.
    pub fn lend_input(&self) -> impl Drop + use<> {
        self.inner.held.set(self.inner.held.get() + 1);
        Hold(self.inner.clone())
    }
}
impl Inner {
    pub(super) fn modal(
        &self,
        msg: u32,
        w: WPARAM,
        l: LPARAM,
    ) -> Option<windows::Win32::Foundation::LRESULT> {
        use windows::Win32::UI::WindowsAndMessaging::*;
        if self.sessions.0.borrow().is_empty() {
            return None;
        }
        let notify = |e| self.sessions.notify(e);
        if self.receiver.strong_count() == 0 && msg != WM_DESTROY {
            notify(Signal::ReceiverGone);
            if self.window.get().is_invalid() {
                return answer::DONE;
            }
        }
        match msg {
            WM_CLOSE
                if self.held.get() > 0
                    && self
                        .sessions
                        .0
                        .borrow()
                        .iter()
                        .any(|(owner, w)| !*owner && w.strong_count() > 0) =>
            {
                return answer::DONE;
            }
            WM_CLOSE if notify(Signal::Close) => return answer::DONE,
            WM_ENDSESSION if w.0 != 0 => {
                notify(Signal::Shutdown);
            }
            WM_DESTROY => {
                notify(Signal::Gone);
            }
            WM_SHOWWINDOW
                if w.0 == 0
                    && l.0 == SW_PARENTCLOSING.0 as isize
                    && self
                        .sessions
                        .0
                        .borrow()
                        .iter()
                        .any(|(o, s)| !*o && s.strong_count() > 0) =>
            {
                return answer::DONE;
            }
            WM_SIZE => {
                notify(if w.0 as u32 == SIZE_MINIMIZED {
                    Signal::Minimise
                } else {
                    Signal::Restore
                });
                notify(Signal::Resize);
            }
            WM_MOVE => {
                notify(Signal::Move);
            }
            WM_DPICHANGED => {
                notify(Signal::Scale);
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
                notify(Signal::Theme);
            }
            WM_KILLFOCUS | WM_SETFOCUS => {
                notify(Signal::Focus(msg == WM_SETFOCUS));
            }
            WM_TIMER if w.0 == PULSE => {
                let fading = || {
                    let sessions = self.sessions.0.borrow();
                    let mut own = sessions.iter().filter(|(owner, _)| !owner);
                    own.any(|(_, s)| s.upgrade().is_some_and(|s| s.fading()))
                };
                if fading() {
                    self.tell(Event::Beat);
                    self.deliver();
                }
                notify(Signal::Tick);
                if !fading() {
                    // SAFETY: this window's own timer.
                    let _ = unsafe { KillTimer(Some(self.window.get()), PULSE) };
                }
                return answer::DONE;
            }
            _ => {}
        }
        if self.window.get().is_invalid() {
            answer::DONE
        } else {
            None
        }
    }
}
