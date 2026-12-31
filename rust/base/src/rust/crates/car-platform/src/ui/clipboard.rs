//! The clipboard stays open only while transferring CF_UNICODETEXT.
use windows::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*},
};
mod pictures;
mod private;
pub use pictures::Pictures;
#[cfg(test)]
pub(in crate::ui) use pictures::dropped;
pub(in crate::ui) use pictures::names;
pub use private::put_private;
const UNICODE: u32 = 13;

pub trait Clipboard {
    fn available(&self) -> bool;
    fn put(&mut self, text: &str) -> bool;
    fn get(&mut self) -> Option<String>;
}
pub struct System(pub isize);
struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: constructed only after a successful open on this thread.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
fn encode(s: &str) -> Vec<u16> {
    s.replace('\n', "\r\n").encode_utf16().chain([0]).collect()
}
fn decode(data: &[u16]) -> Option<String> {
    let end = data.iter().position(|&c| c == 0)?;
    (end > 0).then(|| String::from_utf16_lossy(&data[..end]))
}
impl System {
    fn open(&self) -> Option<Open> {
        #[cfg(test)]
        assert!(!PROBE.get(), "menu opened the clipboard");
        // SAFETY: the field's owner handle is checked by Windows.
        unsafe { OpenClipboard(Some(HWND(self.0 as _))).ok().map(|_| Open) }
    }
}
impl Clipboard for System {
    fn available(&self) -> bool {
        // SAFETY: no pointers.
        unsafe { IsClipboardFormatAvailable(UNICODE).is_ok() }
    }
    fn put(&mut self, text: &str) -> bool {
        // Emptied for no window it takes nothing new, and what was in it is gone.
        if self.0 == 0 {
            return false;
        }
        let Some(_guard) = self.open() else {
            return false;
        };
        let data = encode(text);
        // SAFETY: the moveable allocation holds precisely data.len() units.
        // Windows takes ownership only on success.
        unsafe {
            let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2) else {
                return false;
            };
            let ptr = GlobalLock(mem).cast::<u16>();
            if !ptr.is_null() {
                ptr.copy_from_nonoverlapping(data.as_ptr(), data.len());
                let _ = GlobalUnlock(mem);
                if EmptyClipboard().is_ok()
                    && SetClipboardData(UNICODE, Some(HANDLE(mem.0))).is_ok()
                {
                    return true;
                }
            }
            let _ = GlobalFree(Some(mem));
        }
        false
    }
    fn get(&mut self) -> Option<String> {
        let _guard = self.open()?;
        // SAFETY: size is from the handle just acquired. Copy before unlock.
        unsafe {
            let mem = HGLOBAL(GetClipboardData(UNICODE).ok()?.0);
            let n = GlobalSize(mem) / 2;
            let ptr = GlobalLock(mem).cast::<u16>();
            if ptr.is_null() {
                return None;
            }
            let result = decode(std::slice::from_raw_parts(ptr, n));
            let _ = GlobalUnlock(mem);
            result
        }
    }
}
#[cfg(test)]
#[test]
fn unicode_transfer_is_terminated_and_bounds_checked() {
    assert_eq!(decode(&encode("한\n😀")).as_deref(), Some("한\r\n😀"));
    assert_eq!(decode(&[65]), None);
    assert_eq!(decode(&[0xd800, 0, 66]).as_deref(), Some("�"));
}

#[cfg(test)]
thread_local! {static PROBE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
#[test]
fn ledger_availability_never_opens_the_clipboard() {
    PROBE.set(true);
    let _ = System(0).available();
    PROBE.set(false);
}
#[test]
fn a_copy_for_no_window_leaves_the_clipboard_as_it_is() {
    PROBE.set(true);
    let put = System(0).put("words");
    PROBE.set(false);
    assert!(!put);
}
