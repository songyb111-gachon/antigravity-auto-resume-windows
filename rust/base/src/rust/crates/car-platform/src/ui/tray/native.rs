//! Explorer's menu is used only when the drawn menu could not open.
use super::*;
use crate::ui::popup::Entry;
use windows::Win32::{
    Foundation::FreeLibrary,
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};
use windows::core::PCSTR;

/// A modal fallback owns a separate, hidden window on its tracking
/// thread. The host can cancel it without waiting for that thread.
#[derive(Default)]
pub struct Tracking(
    std::sync::Mutex<TrackingState>,
    std::sync::atomic::AtomicBool,
);
#[derive(Default)]
struct TrackingState {
    cancelled: bool,
    owner: Option<isize>,
}
impl Tracking {
    /// Once it is over: the foreground went on to neither the menu's window nor the one before it.
    pub fn left(&self) -> bool {
        self.1.load(std::sync::atomic::Ordering::Acquire)
    }
    #[doc(hidden)]
    pub fn leave(&self, left: bool) {
        self.1.store(left, std::sync::atomic::Ordering::Release)
    }
    pub fn cancel(&self) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.cancelled = true;
        if let Some(raw) = state.owner {
            // SAFETY: the worker removes the handle under this lock before
            // destroying it. Posting cannot re-enter the receiver here.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(raw as *mut _)),
                    WM_CANCELMODE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
    pub fn track(&self, items: &[Entry], at: (i32, i32), rtl: bool, restore: bool) -> Option<u32> {
        let _dpi = PerMonitor::enter();
        let owner = Hidden::new().ok()?;
        {
            let mut state = self.0.lock().ok()?;
            if state.cancelled || state.owner.is_some() {
                return None;
            }
            state.owner = Some(owner.window.0 as isize);
        }
        struct Active<'a>(&'a Tracking);
        impl Drop for Active<'_> {
            fn drop(&mut self) {
                self.0.0.lock().unwrap_or_else(|e| e.into_inner()).owner = None;
            }
        }
        let _active = Active(self);
        // SAFETY: the tracking thread keeps owner alive. Only return focus
        // if this menu still owns it and the host has not cancelled it.
        let previous = unsafe {
            let front = GetForegroundWindow();
            let _ = SetForegroundWindow(owner.window);
            front
        };
        let id = crate::ui::popup::native_row(owner.window, items, at, rtl);
        if restore && !self.0.lock().ok()?.cancelled {
            // SAFETY: Windows validates the previous foreground window.
            unsafe {
                let mut pid = 0;
                GetWindowThreadProcessId(previous, Some(&mut pid));
                let now = GetForegroundWindow();
                self.leave(now != owner.window && now != previous);
                if now == owner.window && pid == std::process::id() {
                    let _ = SetForegroundWindow(previous);
                }
            }
        }
        id
    }
}
impl Tray {
    /// TrayMenu.PreferAppMode. Earlier releases used another signature.
    pub fn prefer_dark(&self, dark: bool) -> bool {
        if !crate::measurehands::windows_build()
            .and_then(|v| v.rsplit('.').next()?.parse::<u32>().ok())
            .is_some_and(|b| b >= 18362)
        {
            return false;
        }
        type SetMode = unsafe extern "system" fn(i32) -> i32;
        type Flush = unsafe extern "system" fn();
        // SAFETY: only the OS's uxtheme and the two build-gated ordinals,
        // with the same signatures as TrayMenu.cs. Neither pointer escapes.
        unsafe {
            let Ok(lib) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
            else {
                return false;
            };
            let ok = match (
                GetProcAddress(lib, PCSTR(135usize as *const u8)),
                GetProcAddress(lib, PCSTR(136usize as *const u8)),
            ) {
                (Some(mode), Some(flush)) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, SetMode>(mode)(
                        if dark { 2 } else { 0 },
                    );
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, Flush>(flush)();
                    true
                }
                _ => false,
            };
            let _ = FreeLibrary(lib);
            ok
        }
    }
}
