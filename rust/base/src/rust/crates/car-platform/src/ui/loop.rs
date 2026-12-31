//! The loop of a thread that has windows, and how another thread rings it (WINDOW-DESIGN.md 3.2; seat W0a).
//!
//! It never looks to see whether something happened: it sleeps until a message, an answer from another thread, the time
//! that was asked for, or a swap chain that takes its next frame.
//!
//! ```text
//! while let Going::On = pump() {
//!     let until = app.turn();        // tick, arrange, settle, draw; then what the clock asks for
//!     rest(until);
//! }
//! ```
//!
//! While Windows runs a loop of its own - a window is moved or sized, a menu is open - the turns come as
//! [`Beat`](super::window::Event::Beat) instead.

use std::collections::VecDeque;
use std::os::windows::io::{AsRawHandle, BorrowedHandle};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WAIT_FAILED, WAIT_OBJECT_0, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_TAB;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, PostMessageW, PostQuitMessage, QS_ALLINPUT, TranslateMessage, WM_KEYDOWN,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_QUIT, WM_RBUTTONDBLCLK, WM_RBUTTONDOWN,
};

/// Messages handled before a turn is given back: a flood of them still leaves the window drawn.
const BATCH: usize = 64;
/// The longest a frame is waited for. A chain whose device went away never signals.
const FRAME: Duration = Duration::from_millis(100);
/// Windows waits for one fewer than 64, the queue being one more.
const MOST: usize = 63;

/// Whether the loop goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "a loop that does not stop when asked never ends"]
pub enum Going {
    On,
    /// [`stop`] was called with this.
    Over(i32),
}

/// What the loop sleeps until, besides a message.
#[derive(Clone, Copy, Debug)]
pub enum Until<'a> {
    /// Nothing else: nothing moves.
    Message,
    /// A breath: something moves slowly.
    Time(Duration),
    /// Any of these chains takes another frame ([`super::device::Canvas::ready`]); without one, the time of a frame.
    Frame(&'a [BorrowedHandle<'a>]),
}

/// Whether the keyboard may be somewhere else after it. The turn has to come before the next message then: Windows gives what
/// an input method writes to the field it was last told of.
fn moves(message: &MSG) -> bool {
    match message.message {
        WM_KEYDOWN => message.wParam.0 == usize::from(VK_TAB.0),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => true,
        _ => false,
    }
}

/// Handles what is waiting in this thread's queue, to the next that may move the keyboard.
pub fn pump() -> Going {
    dispatch_batch(BATCH, true)
}

/// The tray has no text fields. Before destroying its layers, translate queued releases
/// too, with a finite limit even if another thread keeps posting messages.
pub fn pump_tray() -> Going {
    dispatch_batch(4096, false)
}

fn dispatch_batch(limit: usize, yield_focus: bool) -> Going {
    let mut message = MSG::default();
    for _ in 0..limit {
        // SAFETY: a structure of this frame; the message goes to the procedure of a window of this thread's.
        unsafe {
            if !PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                break;
            }
            if message.message == WM_QUIT {
                return Going::Over(message.wParam.0 as i32);
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if yield_focus && moves(&message) {
            break;
        }
    }
    Going::On
}

#[test]
fn tray_dispatches_release_before_checking_for_close() {
    use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;
    let mut msg = MSG::default();
    // SAFETY: only this test thread's queue, without any window or user input.
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE);
        for message in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
            PostMessageW(None, message, WPARAM(0), LPARAM(0)).unwrap();
        }
    }
    assert_eq!(pump_tray(), Going::On);
    // SAFETY: inspect our own queue.
    assert!(
        !unsafe { PeekMessageW(&mut msg, None, WM_LBUTTONUP, WM_LBUTTONUP, PM_REMOVE) }.as_bool()
    );
}

/// Sleeps. A message that has not been handled yet ends it at once, one seen before too. Answers which of the chains
/// ended it: that wait took the place the chain had ([`super::device::Canvas::take`]).
pub fn rest(until: Until<'_>) -> Option<usize> {
    let mut handles = [HANDLE::default(); MOST];
    let (count, time) = match until {
        Until::Message => (0, u32::MAX),
        Until::Time(time) => (0, millis(time)),
        Until::Frame([]) => (0, 16),
        Until::Frame(ready) => {
            for (to, from) in handles.iter_mut().zip(ready) {
                *to = HANDLE(from.as_raw_handle());
            }
            (ready.len().min(MOST), millis(FRAME))
        }
    };
    // SAFETY: the handles are borrowed until the call returns.
    let ended = unsafe {
        MsgWaitForMultipleObjectsEx(
            Some(&handles[..count]),
            time,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        )
    };
    if ended == WAIT_FAILED {
        // A handle nobody can wait for: a frame's time, or the loop would turn without rest.
        std::thread::sleep(FRAME);
    }
    let which = ended.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    (which < count).then_some(which)
}

/// Never less than asked for, or a loop that waits for a moment turns without end before it.
fn millis(time: Duration) -> u32 {
    u32::try_from(time.as_micros().div_ceil(1000)).unwrap_or(u32::MAX - 1)
}

/// Ends this thread's loop: [`pump`] says so once what was waiting is handled.
pub fn stop(code: i32) {
    // SAFETY: no memory is passed.
    unsafe { PostQuitMessage(code) };
}

fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What rings in a window, for as long as there is one.
struct Bell {
    window: Option<isize>,
    /// It rang and has not been heard: one message is enough for all there is.
    rung: bool,
}

/// Rings a window's thread from any other: the window hears [`Woken`](super::window::Event::Woken) once, however often
/// it was rung since it last did.
#[derive(Clone)]
pub struct Waker(Arc<Mutex<Bell>>);

/// The message a bell rings with: one of the numbers a class keeps for itself.
pub(super) const RING: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

impl Waker {
    pub(super) fn of(window: HWND) -> Waker {
        Waker(Arc::new(Mutex::new(Bell {
            window: Some(window.0 as isize),
            rung: false,
        })))
    }

    /// False once the window is gone.
    pub fn wake(&self) -> bool {
        let mut bell = locked(&self.0);
        let Some(window) = bell.window else {
            return false;
        };
        if !bell.rung {
            // SAFETY: a number and a handle. The lock is held, so the window's end waits for this.
            let posted =
                unsafe { PostMessageW(Some(HWND(window as *mut _)), RING, WPARAM(0), LPARAM(0)) };
            // A queue that is full takes no message; whoever rings next tries again.
            bell.rung = posted.is_ok();
        }
        true
    }

    /// The window heard it.
    pub(super) fn heard(&self) {
        locked(&self.0).rung = false;
    }

    /// The window goes: no message is sent to its number any more, which Windows gives to another window one day.
    pub(super) fn end(&self) {
        locked(&self.0).window = None;
    }

    /// A pair to carry values to the window's thread.
    pub fn channel<T: Send>(&self) -> (Sender<T>, Inbox<T>) {
        let line = Arc::new(Mutex::new(Some(VecDeque::new())));
        (
            Sender {
                line: line.clone(),
                waker: self.clone(),
            },
            Inbox(line),
        )
    }
}

type Line<T> = Arc<Mutex<Option<VecDeque<T>>>>;

/// Hands values to a window's thread, in their order.
pub struct Sender<T> {
    line: Line<T>,
    waker: Waker,
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Sender<T> {
        Sender {
            line: self.line.clone(),
            waker: self.waker.clone(),
        }
    }
}

impl<T: Send> Sender<T> {
    /// Gives the value back where nobody will take it: the inbox or its window is gone.
    pub fn send(&self, value: T) -> Result<(), T> {
        match &mut *locked(&self.line) {
            Some(line) => line.push_back(value),
            None => return Err(value),
        }
        if self.waker.wake() {
            return Ok(());
        }
        let left = locked(&self.line).as_mut().and_then(VecDeque::pop_back);
        left.map_or(Ok(()), Err)
    }
}

/// Where the values arrive; emptied at [`Woken`](super::window::Event::Woken).
pub struct Inbox<T>(Line<T>);

impl<T> Inbox<T> {
    pub fn take(&self) -> VecDeque<T> {
        locked(&self.0)
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }
}

impl<T> Drop for Inbox<T> {
    fn drop(&mut self) {
        // What was in it is let go after the lock: a value may hold a sender of this very line.
        let left = locked(&self.0).take();
        drop(left);
    }
}

#[cfg(test)]
mod tests;
