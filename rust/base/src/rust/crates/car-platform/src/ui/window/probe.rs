//! What a test asks a window from a second thread.
use super::*;

impl Window {
    /// The installer test asks from a second thread while this thread pumps.
    #[doc(hidden)]
    pub fn answer_probe(&self) -> impl Fn() -> bool + Send + use<> {
        use windows::Win32::UI::WindowsAndMessaging::{SMTO_BLOCK, SendMessageTimeoutW, WM_NULL};
        let number = self.number();
        move || {
            // SAFETY: WM_NULL has no payload or output. An expired handle fails the probe.
            let result = unsafe {
                SendMessageTimeoutW(
                    HWND(number as *mut _),
                    WM_NULL,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_BLOCK,
                    100,
                    None,
                )
            };
            result.0 != 0
        }
    }
}
