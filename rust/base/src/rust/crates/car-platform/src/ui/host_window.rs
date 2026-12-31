//! The message-only recipient of WM_APP+1. Its lifetime also brackets
//! the UI thread's COM apartment. No process-wide DPI mode is requested.
use super::{
    Apartment, Drawn, Step,
    r#loop::{RING, Waker},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

/// The UI owns the STA. The sole blocking event reader works in the MTA.
pub fn in_mta<R>(run: impl FnOnce() -> R) -> Drawn<R> {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    // SAFETY: called on the reader thread. Apartment pairs the successful
    // entry with CoUninitialize even on unwind, on that same thread.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .step("CoInitializeEx")?;
    let _apartment = Apartment(std::marker::PhantomData);
    Ok(run())
}

pub struct HostWindow {
    hwnd: HWND,
    bell: Waker,
    _sta: Apartment,
}
impl HostWindow {
    pub fn new() -> Drawn<Self> {
        let sta = Apartment::enter()?;
        // SAFETY: static class name and procedure. This module stays loaded.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None).step("GetModuleHandleW")?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(host_message),
                hInstance: instance,
                lpszClassName: crate::wide_name::wide_name!(
                    include!("../../../car-brand/src/product.in").host_class
                ),
                ..Default::default()
            };
            RegisterClassExW(&class);
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class.lpszClassName,
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance),
                None,
            )
            .step("CreateWindowExW")?
        };
        Ok(Self {
            hwnd,
            bell: Waker::of(hwnd),
            _sta: sta,
        })
    }
    pub fn waker(&self) -> Waker {
        self.bell.clone()
    }
    /// Reset *before* emptying the queue, including when PostMessage failed.
    pub fn draining(&self) {
        self.bell.heard()
    }
}
impl Drop for HostWindow {
    fn drop(&mut self) {
        self.bell.end();
        // SAFETY: ours, on the creating thread.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
unsafe extern "system" fn host_message(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    car_machine::caught::catch(|| match msg {
        RING | WM_CLOSE => LRESULT(0),
        // SAFETY: unchanged arguments of this callback.
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "gui_lock: message-only host window"]
    fn posted_wake_ends_with_the_owner() {
        let host = HostWindow::new().unwrap();
        let bell = host.waker();
        assert!(bell.wake());
        drop(host);
        assert!(!bell.wake());
    }
}
