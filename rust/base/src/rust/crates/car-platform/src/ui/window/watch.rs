//! What tells a window that nobody can see it, so that its clock rests.

use std::panic::catch_unwind;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIFactory2,
};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, OBJID_WINDOW, PostMessageW, WINEVENT_OUTOFCONTEXT,
};

use super::answer::{CLOAKED, UNCOVERED};
use super::raw::ours;

/// What tells a window that nobody can see it: held off the screen with another virtual desktop, the session locked,
/// the screen off. Let go of before the window ends.
pub(super) struct Watching {
    window: HWND,
    hook: HWINEVENTHOOK,
    locking: bool,
    uncovering: Option<(IDXGIFactory2, u32)>,
}

impl Watching {
    pub(super) fn new(window: HWND) -> Watching {
        // SAFETY: the callback lives as long as the program, and is called on this thread as it takes its messages;
        // both are ended in `drop`.
        unsafe {
            Watching {
                window,
                hook: SetWinEventHook(
                    EVENT_OBJECT_CLOAKED,
                    EVENT_OBJECT_UNCLOAKED,
                    None,
                    Some(cloak_changed),
                    GetCurrentProcessId(),
                    GetCurrentThreadId(),
                    WINEVENT_OUTOFCONTEXT,
                ),
                locking: WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION).is_ok(),
                uncovering: None,
            }
        }
    }

    /// Has Windows say when the screen shows something again; false where it cannot, and nothing may wait for it.
    pub(super) fn uncovering(&mut self) -> bool {
        if self.uncovering.is_none() {
            // SAFETY: a factory of our own, kept for as long as it is to tell the window.
            self.uncovering = unsafe {
                CreateDXGIFactory2::<IDXGIFactory2>(DXGI_CREATE_FACTORY_FLAGS(0))
                    .and_then(|factory| {
                        let cookie =
                            factory.RegisterOcclusionStatusWindow(self.window, UNCOVERED)?;
                        Ok((factory, cookie))
                    })
                    .ok()
            };
        }
        self.uncovering.is_some()
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        // SAFETY: each was begun by this value and is ended once, on the thread it was begun on.
        unsafe {
            if !self.hook.is_invalid() {
                let _ = UnhookWinEvent(self.hook);
            }
            if self.locking {
                let _ = WTSUnRegisterSessionNotification(self.window);
            }
            if let Some((factory, cookie)) = self.uncovering.take() {
                factory.UnregisterOcclusionStatus(cookie);
            }
        }
    }
}

unsafe extern "system" fn cloak_changed(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let _ = catch_unwind(|| {
        // One message, which a window of another class of this thread's does not know.
        if object == OBJID_WINDOW.0 && !window.is_invalid() && ours(window) {
            // SAFETY: a number to a window of this thread's.
            let _ = unsafe { PostMessageW(Some(window), CLOAKED, WPARAM(0), LPARAM(0)) };
        }
    });
}
