//! What Windows is answered (SoftChrome.cs `ChromeHost.Intercept`, SoftWindowShape.cs `WindowCorner.Intercept`). A message
//! this file does not name is Windows' own.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::event::{Around, Event};
use super::raw::{Procedure, default};
use super::{Inner, move_to, place, reframe, shown};
use crate::ui::dpi::{self, Dpi};
use crate::ui::edge::stance;
use crate::ui::frame::{Button, Corner, Grip, Hit, Stance, Unseen, client, hit};
use crate::ui::r#loop::RING;
use crate::ui::peer;
use crate::ui::screen::{Bars, Screens, from_rect, of_window, to_rect};

// Messages of our own, numbers a class keeps for itself; `RING` is the first.
/// What waits is told now.
pub(super) const LATER: u32 = WM_APP + 2;
/// The corner changed.
pub(super) const REFRAME: u32 = WM_APP + 3;
/// Windows held the window off the screen, or let it go.
pub(super) const CLOAKED: u32 = WM_APP + 4;
/// Something can be seen again.
pub(super) const UNCOVERED: u32 = WM_APP + 5;

// Timers.
pub(super) const UNVEIL: usize = 1;
const BEAT: usize = 2;

/// Windows' own theme draws a caption with these, over whatever is there.
const WM_NCUAHDRAWCAPTION: u32 = 0x00AE;
const WM_NCUAHDRAWFRAME: u32 = 0x00AF;
impl Procedure for Inner {
    fn message(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        self.window.set(window);
        // Before anyone is told: no other thread is to be answered that a window which ends was woken.
        if message == WM_DESTROY
            && let Some(waker) = self.waker.take()
        {
            waker.end();
        }
        let answered = self.modal(message, w, l).or_else(|| {
            self.by_others(message, w, l)
                .or_else(|| self.answer(window, message, w, l))
        });
        if message == WM_NCDESTROY {
            self.window.set(HWND::default());
        }
        self.deliver();
        answered
    }

    fn failed(&self, _: u32) {
        self.telling.set(false);
        self.tell(Event::Fault(super::Fault::Panicked));
        self.deliver();
    }
}

pub(super) fn low(value: isize) -> i32 {
    i32::from(value as u16 as i16)
}

pub(super) fn high(value: isize) -> i32 {
    low(value >> 16)
}

pub(super) const DONE: Option<LRESULT> = Some(LRESULT(0));

impl Inner {
    fn by_others(&self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let asked = self.asked.try_borrow().ok()?.clone();
        asked
            .iter()
            .find_map(|asked| asked(message, w, l))
            .map(LRESULT)
    }

    fn answer(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match message {
            RING => {
                if let Some(waker) = &*self.waker.borrow() {
                    waker.heard();
                }
                self.tell(Event::Woken);
                return DONE;
            }
            LATER => {
                self.later.set(false);
                return DONE;
            }
            REFRAME => {
                reframe(window);
                return DONE;
            }
            CLOAKED => {
                self.see(
                    Unseen::Cloaked,
                    peer::cloaked(window) != 0 && !self.veiled.get(),
                );
                return DONE;
            }
            UNCOVERED => {
                self.see(Unseen::Covered, false);
                return DONE;
            }
            WM_COPYDATA => {
                // SAFETY: the message's own parameter, while it is answered.
                let request = unsafe { peer::received(l) }?;
                let takes = shown(window)
                    && self
                        .opens
                        .try_borrow()
                        .is_ok_and(|opens| opens.as_ref().is_some_and(|takes| takes(&request)));
                if !takes {
                    return None;
                }
                // Answered first: who asks waits for nothing a page takes to show.
                self.tell(Event::Open(request));
                self.later();
                return Some(LRESULT(crate::handover::OPEN_REQUEST_TAKEN as isize));
            }
            WM_TIMER => return self.timer(window, w.0),
            WM_CLOSE => self.tell(Event::Close),
            WM_QUERYENDSESSION => return Some(LRESULT(1)),
            WM_ENDSESSION if w.0 != 0 => self.tell(Event::EndSession),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => {
                // SAFETY: a window of this thread's; nothing of it is waiting to be painted any more.
                let _ = unsafe { ValidateRect(Some(window), None) };
                self.tell(Event::Paint);
            }
            WM_MOUSEACTIVATE if !self.active => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_SETCURSOR => return self.cursor(window, message, w, l),
            WM_POWERBROADCAST => {
                self.tell(Event::Around(Around::Power));
                return Some(LRESULT(1));
            }
            WM_WTSSESSION_CHANGE => match w.0 as u32 {
                WTS_SESSION_LOCK => self.see(Unseen::Locked, true),
                WTS_SESSION_UNLOCK => self.see(Unseen::Locked, false),
                _ => {}
            },
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE | WM_DWMCOMPOSITIONCHANGED => {
                // High contrast and composition decide which corner there is.
                self.sync();
                self.tell(Event::Around(Around::Settings));
                return None;
            }
            WM_DISPLAYCHANGE => {
                self.rescue(window);
                self.tell(Event::Around(Around::Monitors));
                return None;
            }
            _ => return self.moved(window, message, w, l),
        }
        DONE
    }

    fn later(&self) {
        if !self.later.replace(true) {
            self.post(LATER);
        }
    }

    fn timer(&self, window: HWND, which: usize) -> Option<LRESULT> {
        match which {
            UNVEIL => {
                // SAFETY: the timer `Window::show` set.
                let _ = unsafe { KillTimer(Some(window), UNVEIL) };
                self.unveil();
            }
            BEAT => self.tell(Event::Beat),
            _ => return None,
        }
        DONE
    }

    fn sync(&self) {
        if let Some(edge) = self.edge() {
            self.synced(edge.sync());
        }
    }

    /// Place, size, state and scale; then the frame.
    fn moved(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match message {
            WM_WINDOWPOSCHANGING => {
                // Windows sets the state before it moves the window: the companion goes now, not once it is there.
                if let Some(edge) = self.edge() {
                    edge.shut();
                }
                None
            }
            WM_WINDOWPOSCHANGED => {
                self.sync();
                self.see(Unseen::Hidden, !shown(window) || self.veiled.get());
                self.see(Unseen::Minimised, stance(window) == Stance::Minimised);
                None
            }
            WM_SIZE if w.0 as u32 != SIZE_MINIMIZED => {
                let size = (low(l.0) & 0xFFFF, high(l.0) & 0xFFFF);
                let stance = stance(window);
                if stance == Stance::Normal && size.0 > 0 && size.1 > 0 {
                    let mut sizes = self.sizes.get();
                    sizes.sized(size, self.dpi.get());
                    self.sizes.set(sizes);
                }
                self.tell(Event::Resized { size, stance });
                None
            }
            WM_GETMINMAXINFO if self.sizable => {
                let dpi = dpi::of_window(window);
                let room = of_window(window).map_or((i32::MAX, i32::MAX), |monitor| {
                    (monitor.work.w, monitor.work.h)
                });
                let least = self.sizes.get().least(dpi, self.frame(dpi), room);
                // SAFETY: Windows hands this message the structure, to be changed until it is answered.
                let info = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
                // A zero minimum (Timeline) leaves Windows' own track limits intact.
                if least.0 > 0 {
                    info.ptMinTrackSize.x = least.0;
                }
                if least.1 > 0 {
                    info.ptMinTrackSize.y = least.1;
                }
                DONE
            }
            WM_GETDPISCALEDSIZE if self.framed && stance(window) == Stance::Normal => {
                let dpi = Dpi::new(w.0 as u32);
                let (cx, cy) = self.sizes.get().window(dpi, self.frame(dpi));
                // SAFETY: Windows hands this message a size, to be changed until it is answered.
                unsafe { *(l.0 as *mut SIZE) = SIZE { cx, cy } };
                Some(LRESULT(1))
            }
            WM_DPICHANGED => {
                let dpi = Dpi::new((w.0 & 0xFFFF) as u32);
                self.dpi.set(dpi);
                self.tell(Event::Scaled(dpi));
                // SAFETY: Windows hands this message the rectangle it means the window to have.
                let at = from_rect(unsafe { &*(l.0 as *const RECT) });
                move_to(window, at, Default::default());
                DONE
            }
            WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => {
                // SAFETY: a timer of this window's own, gone with it.
                unsafe { SetTimer(Some(window), BEAT, USER_TIMER_MINIMUM, None) };
                None
            }
            WM_EXITSIZEMOVE | WM_EXITMENULOOP => {
                // SAFETY: the timer set above.
                let _ = unsafe { KillTimer(Some(window), BEAT) };
                None
            }
            _ if self.framed => self.framing(window, message, w, l),
            _ => self.input(window, message, w, l),
        }
    }

    /// The frame, which Windows still believes it has, and the caption.
    fn framing(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let ours = self
            .edge()
            .is_some_and(|edge| edge.corner() == Corner::Squircle);
        match message {
            WM_NCCALCSIZE if l.0 != 0 => self.client(window, w, l),
            WM_NCHITTEST => {
                let answer = default(window, message, w, l);
                if answer.0 != Hit::Client.code() as isize {
                    return Some(answer);
                }
                Some(LRESULT(self.over(window, l).code() as isize))
            }
            // Windows gives a window with a region its classic frame, and would paint it over what is there.
            WM_NCPAINT | WM_NCUAHDRAWCAPTION | WM_NCUAHDRAWFRAME if ours => DONE,
            // Minus one: the window is active or not as it should be, and no frame is painted for it.
            WM_NCACTIVATE if ours => Some(default(window, message, w, LPARAM(-1))),
            WM_SETTEXT | WM_SETICON if ours => Some(unframed(window, message, w, l)),
            WM_NCMOUSEMOVE => {
                let button = Hit::button(w.0 as i32);
                self.press(|pressing| pressing.moved(button));
                self.track(window, true);
                // The snap layouts open from Windows' own answer.
                let named = button.is_some_and(|button| button != Button::Maximise);
                if named { DONE } else { None }
            }
            WM_NCMOUSELEAVE => {
                self.tracked.set((self.tracked.get().0, false));
                self.press(|pressing| pressing.moved(None));
                None
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
                // Windows would track, and paint, a button of its own there.
                let button = Hit::button(w.0 as i32)?;
                self.press(|pressing| pressing.pressed(button));
                DONE
            }
            WM_NCLBUTTONUP => {
                let button = Hit::button(w.0 as i32)?;
                let mut acts = false;
                self.press(|pressing| acts = pressing.released(button));
                if acts {
                    act(window, button);
                }
                DONE
            }
            _ => self.input(window, message, w, l),
        }
    }

    /// Changes what the pointer does to the caption's buttons, and says which look different.
    fn press(&self, change: impl FnOnce(&mut crate::ui::frame::Pressing)) {
        let before = self.pressing.get();
        let mut after = before;
        change(&mut after);
        self.pressing.set(after);
        for button in [Button::Minimise, Button::Maximise, Button::Close] {
            if before.look(button) != after.look(button) {
                self.tell(Event::Caption(button, after.look(button)));
            }
        }
    }

    /// The client area: the whole window under a corner of its own, else inside the frame Windows works out, from the
    /// very top.
    fn client(&self, window: HWND, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if self
            .edge()
            .is_some_and(|edge| edge.due() == Corner::Squircle)
        {
            return DONE;
        }
        // SAFETY: whichever of its two structures Windows hands this message, a rectangle is first, to be changed until
        // it is answered. Windows writes it too, so no reference to it is kept over the call.
        let read = || unsafe { *(l.0 as *const RECT) };
        let whole = from_rect(&read());
        let answer = default(window, WM_NCCALCSIZE, w, l);
        let maximised = stance(window) == Stance::Maximised;
        let mut area = client(whole, from_rect(&read()), maximised);
        if maximised && let Some(monitor) = Screens::now().of(whole) {
            area = Bars::of(monitor.whole).left_free(area, monitor.whole);
        }
        // SAFETY: as above.
        unsafe { *(l.0 as *mut RECT) = to_rect(area) };
        Some(answer)
    }

    fn grip(&self, window: HWND) -> Grip {
        if stance(window) == Stance::Maximised {
            return Grip::Maximised;
        }
        if !self.sizable {
            return Grip::Fixed;
        }
        let band = dpi::band(self.dpi.get());
        match self.edge() {
            Some(edge) if edge.corner() == Corner::Squircle => Grip::All {
                band,
                span: edge.span(),
            },
            _ => Grip::Top { band },
        }
    }

    pub(super) fn over(&self, window: HWND, l: LPARAM) -> Hit {
        let at = to_client(window, l);
        let size = client_size(window);
        self.caption.try_borrow().map_or(Hit::Client, |caption| {
            hit(at, size, self.grip(window), &caption)
        })
    }

    /// A monitor went, or moved: a window nobody could take hold of comes back.
    fn rescue(&self, window: HWND) {
        if !self.framed || !matches!(stance(window), Stance::Normal | Stance::Arranged) {
            return;
        }
        let dpi = self.dpi.get();
        let handle = dpi.pixels(32.0);
        let to = Screens::now().rescued(place(window), handle, self.frame(dpi));
        if let Some(to) = to {
            move_to(window, to, Default::default());
        }
    }
}

pub(super) fn to_client(window: HWND, l: LPARAM) -> (i32, i32) {
    let mut at = POINT {
        x: low(l.0),
        y: high(l.0),
    };
    // SAFETY: one point of this frame.
    let _ = unsafe { ScreenToClient(window, &mut at) };
    (at.x, at.y)
}

fn client_size(window: HWND) -> (i32, i32) {
    let mut rect = RECT::default();
    // SAFETY: one rectangle of this frame is written.
    let _ = unsafe { GetClientRect(window, &mut rect) };
    (rect.right, rect.bottom)
}

/// Windows takes a new title or icon with the window's caption off for that moment: with it, it paints the classic
/// caption over a window that has a region. Never by hiding the window: a click would go through it.
fn unframed(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: bits of the window's own style, put back at once; it is not moved, shown or framed again.
    unsafe {
        let caption = GetWindowLongPtrW(window, GWL_STYLE) & WS_CAPTION.0 as isize;
        SetWindowLongPtrW(
            window,
            GWL_STYLE,
            GetWindowLongPtrW(window, GWL_STYLE) & !caption,
        );
        let answer = default(window, message, w, l);
        SetWindowLongPtrW(
            window,
            GWL_STYLE,
            GetWindowLongPtrW(window, GWL_STYLE) | caption,
        );
        answer
    }
}

/// What a caption button does, by the command Windows' own button sends: posted, so that it comes after the click.
pub(super) fn act(window: HWND, button: Button) {
    let command = match button {
        Button::Minimise => SC_MINIMIZE,
        Button::Maximise if stance(window) == Stance::Maximised => SC_RESTORE,
        Button::Maximise => SC_MAXIMIZE,
        Button::Close => SC_CLOSE,
    };
    // SAFETY: a number to a window of this thread's.
    let _ = unsafe {
        PostMessageW(
            Some(window),
            WM_SYSCOMMAND,
            WPARAM(command as usize),
            LPARAM(0),
        )
    };
}

/// A command's name out of its place in the window's menu, as a screen reader says it: "Mi&nimize", "&Close" with its
/// shortcut behind a tab, and in Korean, Chinese and Japanese the letter behind the name in brackets of its own.
pub(super) fn command_name(menu: &str) -> Option<String> {
    let mut rest = menu.split('\t').next().unwrap_or_default();
    let mut name = String::with_capacity(rest.len());
    while let Some(letter) = rest.chars().next() {
        if let Some(after) = bracketed(rest) {
            name.truncate(name.trim_end().len());
            rest = after;
            continue;
        }
        rest = &rest[letter.len_utf8()..];
        if letter != '&' {
            name.push(letter);
        } else if let Some(after) = rest.strip_prefix('&') {
            name.push('&');
            rest = after;
        }
    }
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// What follows a letter to press in brackets, where `text` begins with one.
fn bracketed(text: &str) -> Option<&str> {
    let letter = text.strip_prefix(['(', '\u{FF08}'])?.strip_prefix('&')?;
    let after = letter.strip_prefix(|letter| !matches!(letter, ')' | '\u{FF09}'))?;
    after.strip_prefix([')', '\u{FF09}'])
}
