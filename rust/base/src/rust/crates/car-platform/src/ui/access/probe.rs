//! For tests only (feature `access-probe`; a shipped build has none of it): a window that is never shown, with an access
//! tree behind it, and a UI Automation client to read it with from another process.

mod client;
mod reader;

use std::cell::RefCell;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetWindowLongPtrW, IsWindowVisible, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx,
    PM_REMOVE, PeekMessageW, QS_ALLINPUT, RegisterClassW, SetWindowLongPtrW, WM_GETOBJECT,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_OVERLAPPEDWINDOW, WS_POPUP,
};
use windows::core::w;

pub use reader::{Reader, serve};

/// One test of a process at a time: each has clients of its own, and what the clients of one hear of the windows of
/// another is no answer.
pub fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Which of the product's windows it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The Dashboard, a dialog.
    Plain,
    /// The popup, a card, the tray's menu: layered, never active.
    Layered,
}

/// What a window answers WM_GETOBJECT with.
type Answer = Box<dyn Fn(usize, isize) -> Option<isize>>;

/// A window that is never shown.
pub struct Hidden {
    window: HWND,
    answer: *mut RefCell<Option<Answer>>,
}

unsafe extern "system" fn answered(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ours = car_machine::caught::catch(|| {
        // SAFETY: the pointer `Hidden::new` put there, which lives until after the window is destroyed; or null.
        let answer = unsafe {
            (GetWindowLongPtrW(window, GWLP_USERDATA) as *const RefCell<Option<Answer>>).as_ref()
        }?;
        if message != WM_GETOBJECT {
            return None;
        }
        answer.borrow().as_ref()?(wparam.0, lparam.0)
    });
    match ours {
        Ok(Some(answer)) => LRESULT(answer),
        // SAFETY: the message as it came.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

impl Hidden {
    /// Its client area is not `width` by `height` to the pixel where it has a frame; its place on the screen is where
    /// nothing is.
    pub fn new(kind: Kind, width: i32, height: i32) -> Hidden {
        let (style, more) = match kind {
            Kind::Plain => (WS_OVERLAPPEDWINDOW, Default::default()),
            Kind::Layered => (
                WS_POPUP,
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            ),
        };
        let answer = Box::into_raw(Box::default());
        // SAFETY: strings and structures of this frame. The class is registered once; the second time is refused and
        // the first one serves. The window is never shown: no WS_VISIBLE, and nothing here shows it.
        let window = unsafe {
            let module = GetModuleHandleW(None).expect("this program");
            let class = WNDCLASSW {
                lpfnWndProc: Some(answered),
                hInstance: module.into(),
                lpszClassName: crate::wide_name::wide_name!(
                    include!("../../../../car-brand/src/product.in").access_class
                ),
                ..Default::default()
            };
            RegisterClassW(&class);
            CreateWindowExW(
                more,
                class.lpszClassName,
                w!("access probe"),
                style,
                -30_000,
                -30_000,
                width,
                height,
                None,
                None,
                Some(module.into()),
                None,
            )
            .expect("a window that is never shown")
        };
        // SAFETY: this window's own number, read by `answered` alone.
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, answer as isize) };
        Hidden { window, answer }
    }

    pub fn handle(&self) -> isize {
        self.window.0 as isize
    }

    /// What it answers WM_GETOBJECT with from now on.
    pub fn answers(&self, answer: impl Fn(usize, isize) -> Option<isize> + 'static) {
        // SAFETY: this value's own allocation, on its own thread.
        *unsafe { &*self.answer }.borrow_mut() = Some(Box::new(answer));
    }

    /// Takes messages until `done` says so; false when it has not by `most`. A message for the window itself with no
    /// pointer in it (the wake) is what `done` looks for in what it keeps.
    pub fn pump(&self, most: Duration, mut done: impl FnMut() -> bool) -> bool {
        // SAFETY: a plain question.
        assert!(
            !unsafe { IsWindowVisible(self.window) }.as_bool(),
            "it is never shown"
        );
        let end = Instant::now() + most;
        loop {
            let mut message = MSG::default();
            // SAFETY: messages of this thread, each handed on as it came.
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&message) };
            }
            if done() {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            // SAFETY: no handle is passed; it wakes for a message, a call from another process, or after 10 ms.
            unsafe { MsgWaitForMultipleObjectsEx(None, 10, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        }
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        // SAFETY: this window and this allocation are this value's own, and let go once; no message comes after.
        unsafe {
            let _ = DestroyWindow(self.window);
            drop(Box::from_raw(self.answer));
        }
    }
}
