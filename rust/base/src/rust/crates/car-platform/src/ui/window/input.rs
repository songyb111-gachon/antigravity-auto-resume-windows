//! The pointer, the keyboard and the focus, as Windows brings them.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent, VIRTUAL_KEY,
    VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use super::answer::{DONE, high, low, to_client};
use super::event::{Event, Held, Key, Pointer, Press};
use super::raw::default;
use super::{Cursor, Inner};
use crate::ui::Point;
use crate::ui::frame::Hit;

/// `HTERROR`: the pointer over a window that takes no input.
const NO_INPUT: i32 = -2;

impl super::Window {
    /// Relay hover over draggable labels without taking caption clicks away from Windows.
    pub fn track_caption_hover(&self) {
        let inner = std::rc::Rc::downgrade(&self.inner);
        let over = std::cell::Cell::new(false);
        self.answer_with(Box::new(move |message, w, l| {
            let inner = inner.upgrade()?;
            match message {
                WM_NCMOUSEMOVE if w.0 as i32 == Hit::Caption.code() => {
                    over.set(true);
                    let at = inner.point(to_client(inner.window.get(), l));
                    inner.tell(Event::Pointer(Pointer::Moved(at)));
                }
                WM_NCMOUSEMOVE | WM_NCMOUSELEAVE | WM_NCLBUTTONDOWN if over.replace(false) => {
                    inner.tell(Event::Pointer(Pointer::Left));
                }
                _ => {}
            }
            None
        }));
    }
}

impl Inner {
    /// The pointer, the keyboard and the focus.
    pub(super) fn input(
        &self,
        window: HWND,
        message: u32,
        w: WPARAM,
        l: LPARAM,
    ) -> Option<LRESULT> {
        let at = || self.point((low(l.0), high(l.0)));
        let down = |press, twice| {
            Event::Pointer(Pointer::Down {
                at: at(),
                press,
                twice,
                held: held(),
            })
        };
        let up = |press| Event::Pointer(Pointer::Up { at: at(), press });
        let side = || match (w.0 >> 16) as u16 {
            1 => Press::Back,
            _ => Press::Forward,
        };
        let event = match message {
            WM_MOUSEMOVE => {
                self.track(window, false);
                Event::Pointer(Pointer::Moved(at()))
            }
            WM_MOUSELEAVE => {
                self.tracked.set((false, self.tracked.get().1));
                Event::Pointer(Pointer::Left)
            }
            WM_LBUTTONDOWN => down(Press::Left, false),
            WM_LBUTTONDBLCLK => down(Press::Left, true),
            WM_LBUTTONUP => up(Press::Left),
            WM_RBUTTONDOWN => down(Press::Right, false),
            WM_RBUTTONDBLCLK => down(Press::Right, true),
            WM_RBUTTONUP => {
                self.tell(up(Press::Right));
                // From here Windows asks for the menu.
                return None;
            }
            WM_MBUTTONDOWN => down(Press::Middle, false),
            WM_MBUTTONDBLCLK => down(Press::Middle, true),
            WM_MBUTTONUP => up(Press::Middle),
            WM_XBUTTONDOWN => down(side(), false),
            WM_XBUTTONDBLCLK => down(side(), true),
            WM_XBUTTONUP => up(side()),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Event::Pointer(Pointer::Wheel {
                at: self.point(to_client(window, l)),
                notches: high(w.0 as isize) as f32 / WHEEL_DELTA as f32,
                across: message == WM_MOUSEHWHEEL,
                held: held(),
            }),
            WM_CONTEXTMENU => {
                if l.0 == -1 {
                    Event::Menu(None)
                } else if !self.framed || self.over(window, l) == Hit::Client {
                    Event::Menu(Some(self.point(to_client(window, l))))
                } else {
                    // Over the caption: Windows' own menu of the window.
                    return None;
                }
            }
            WM_CAPTURECHANGED if l.0 != window.0 as isize => Event::Uncaptured,
            WM_SETFOCUS => Event::Focus(true),
            WM_KILLFOCUS => Event::Focus(false),
            WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
                let key = key_event(message, w, l, held())?;
                if self.sessions.input(&key) {
                    return DONE;
                }
                self.tell(key);
                // Alt+F4, Alt+Space and F10 are Windows'.
                return None;
            }
            WM_UPDATEUISTATE => {
                let result = default(window, message, w, l);
                // SAFETY: WM_QUERYUISTATE carries no pointers.
                let state = unsafe { SendMessageW(window, WM_QUERYUISTATE, None, None) };
                self.sessions.notify(super::modal::Signal::Cues(
                    state.0 & UISF_HIDEACCEL as isize == 0,
                ));
                return Some(result);
            }
            WM_SYSCHAR if w.0 != 32 => match self.typed(w.0 as u16) {
                Some(c) => Event::SystemChar(c),
                None => return DONE,
            },
            WM_CHAR => match self.typed(w.0 as u16) {
                Some(typed) => Event::Text(typed),
                None => return DONE,
            },
            _ => return None,
        };
        if !self.sessions.input(&event) {
            if matches!(event, Event::SystemChar(_)) {
                self.tell(event);
                return None;
            }
            self.tell(event);
        }
        DONE
    }

    /// A character, which Windows may bring in two halves.
    fn typed(&self, unit: u16) -> Option<char> {
        let before = self.high.replace(0);
        if (0xD800..0xDC00).contains(&unit) {
            self.high.set(unit);
            return None;
        }
        let pair = [before, unit];
        let units = if before == 0 { &pair[1..] } else { &pair[..] };
        char::decode_utf16(units.iter().copied())
            .last()?
            .ok()
            .filter(|typed| !typed.is_control())
    }

    fn point(&self, at: (i32, i32)) -> Point {
        let dpi = self.dpi.get();
        Point::new(dpi.dips(at.0), dpi.dips(at.1))
    }

    /// Asks Windows, once, to say when the pointer leaves the client area or what is outside it.
    pub(super) fn track(&self, window: HWND, outside: bool) {
        let (inner, outer) = self.tracked.get();
        if if outside { outer } else { inner } {
            return;
        }
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: if outside {
                TME_LEAVE | TME_NONCLIENT
            } else {
                TME_LEAVE
            },
            hwndTrack: window,
            dwHoverTime: 0,
        };
        // SAFETY: a structure of this frame.
        let asked = unsafe { TrackMouseEvent(&mut track) }.is_ok();
        self.tracked.set(if outside {
            (inner, asked)
        } else {
            (asked, outer)
        });
    }

    /// The pointer's look. While the program is busy it is that everywhere but where the window is resized, also over a
    /// window that takes no input, for which Windows first does what it does (a press brings its dialog forward).
    pub(super) fn cursor(
        &self,
        window: HWND,
        message: u32,
        w: WPARAM,
        l: LPARAM,
    ) -> Option<LRESULT> {
        let over = low(l.0);
        let cursor = self.cursor.get();
        let busy = matches!(cursor, Cursor::Wait | Cursor::Starting);
        if Hit::resizes(over) || (!busy && over != Hit::Client.code()) {
            return None;
        }
        if over == NO_INPUT {
            default(window, message, w, l);
        }
        let name = match cursor {
            Cursor::Arrow => IDC_ARROW,
            Cursor::Hand => IDC_HAND,
            Cursor::Text => IDC_IBEAM,
            Cursor::Divide => IDC_SIZEWE,
            Cursor::Wait => IDC_WAIT,
            Cursor::Starting => IDC_APPSTARTING,
        };
        set_cursor(name);
        Some(LRESULT(1))
    }
}

fn set_cursor(name: PCWSTR) {
    // SAFETY: one of Windows' own, shared and never freed.
    unsafe { SetCursor(LoadCursorW(None, name).ok()) };
}

/// Windows asks for a cursor only as the pointer moves: what is under it now, where that is one of this thread's own
/// windows, is asked as for a move. So a wait that ended leaves no hourglass over a pointer that rests.
pub(super) fn cursor_again(window: HWND) {
    let mut at = POINT::default();
    let mut process = 0;
    // SAFETY: questions into values of this frame, and two messages to a window of this very thread.
    unsafe {
        if GetCursorPos(&mut at).is_err() {
            return;
        }
        let under = WindowFromPoint(at);
        if under != window && !IsChild(window, under).as_bool() {
            let thread = GetWindowThreadProcessId(under, Some(&mut process));
            if thread != GetCurrentThreadId() {
                return;
            }
        }
        ask_again(under, at);
    }
}

/// Asks `under` for the pointer's look at `at`, as a move there does.
pub(super) fn ask_again(under: HWND, at: POINT) {
    let place = LPARAM(((at.y & 0xFFFF) << 16 | at.x & 0xFFFF) as isize);
    // SAFETY: two messages to a window of this very thread.
    unsafe {
        let over = SendMessageW(under, WM_NCHITTEST, None, Some(place)).0 & 0xFFFF;
        let told = LPARAM((WM_MOUSEMOVE as isize) << 16 | over);
        SendMessageW(
            under,
            WM_SETCURSOR,
            Some(WPARAM(under.0 as usize)),
            Some(told),
        );
    }
}

fn held() -> Held {
    // SAFETY: the keys as they were when this message was made.
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0.into()) } < 0;
    Held {
        shift: down(VK_SHIFT),
        control: down(VK_CONTROL),
        alt: down(VK_MENU),
    }
}

fn key_event(message: u32, w: WPARAM, l: LPARAM, held: Held) -> Option<Event> {
    let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
    let key = Event::Key(Key {
        code: w.0 as u16,
        down,
        again: down && l.0 >> 30 & 1 == 1,
        held,
    });
    // Bit 30 follows the physical key across focus and window changes.
    // Keep key-up (Space releases its original button) and translated text.
    match key {
        Event::Key(Key {
            code: 13,
            again: true,
            ..
        }) => Some(Event::Again),
        Event::Key(Key {
            code: 32,
            again: true,
            ..
        }) => None,
        _ => Some(key),
    }
}

#[test]
fn first_hour_held_activation_never_reaches_the_next_window_or_control() {
    let send = |msg, code, flags| key_event(msg, WPARAM(code), LPARAM(flags), Held::default());
    for code in [13, 32] {
        assert!(send(WM_KEYDOWN, code, 1).is_some());
        assert!(!matches!(
            send(WM_KEYDOWN, code, 1 << 30),
            Some(Event::Key(_))
        ));
        assert!(send(WM_KEYUP, code, 1 << 30).is_some());
        assert!(send(WM_KEYDOWN, code, 1).is_some());
    }
    assert!(send(WM_KEYDOWN, 0x28, 1 << 30).is_some());
}
