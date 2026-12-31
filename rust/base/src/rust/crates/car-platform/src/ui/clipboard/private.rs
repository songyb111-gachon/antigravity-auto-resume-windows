//! AdvancedRemote.PutOnClipboard. Transfer all three Windows opt-outs
//! before the text while the owner has exclusive access. A failed copy
//! must never retry through the ordinary clipboard.
use super::{System, UNICODE};
use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL},
        System::{
            DataExchange::{EmptyClipboard, RegisterClipboardFormatW, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
        UI::Input::KeyboardAndMouse::GetActiveWindow,
    },
    core::{PCWSTR, w},
};

const MARKERS: [PCWSTR; 3] = [
    w!("ExcludeClipboardContentFromMonitorProcessing"),
    w!("CanIncludeInClipboardHistory"),
    w!("CanUploadToCloudClipboard"),
];

struct Block(HGLOBAL, usize);
impl Block {
    fn new(units: impl Iterator<Item = u16> + Clone) -> Option<Self> {
        let size = units.clone().count().checked_mul(2)?;
        // SAFETY: both passes yield the same units (the only inputs are
        // the constant marker and a borrowed string). Bound writes to
        // the allocation even if a future caller supplies a shorter count.
        unsafe {
            let block = Self(GlobalAlloc(GMEM_MOVEABLE, size).ok()?, size);
            let data = GlobalLock(block.0).cast::<u16>();
            if data.is_null() {
                return None;
            }
            for (i, u) in units.take(size / 2).enumerate() {
                data.add(i).write(u);
            }
            let _ = GlobalUnlock(block.0);
            Some(block)
        }
    }
    fn transfer(self, format: u32) -> bool {
        // SAFETY: the caller holds the open clipboard. Windows takes
        // ownership of the unlocked movable handle only on success.
        if unsafe { SetClipboardData(format, Some(HANDLE(self.0.0))).is_err() } {
            return false;
        }
        std::mem::forget(self);
        true
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: this allocation was never handed over. Wipe the
        // unpublished text on failure before releasing its handle.
        unsafe {
            let data = GlobalLock(self.0).cast::<u8>();
            if !data.is_null() {
                for i in 0..self.1 {
                    data.add(i).write_volatile(0);
                }
                let _ = GlobalUnlock(self.0);
            }
            let _ = GlobalFree(Some(self.0));
        }
    }
}

fn publish<B>(
    formats: [u32; 3],
    markers: [B; 3],
    text: B,
    mut send: impl FnMut(B, u32) -> bool,
) -> bool {
    markers
        .into_iter()
        .zip(formats)
        .all(|(block, id)| send(block, id))
        && send(text, UNICODE)
}

fn copy(text: &str) -> Option<bool> {
    if text.is_empty()
        || text.contains('\0')
        || std::env::var_os(crate::realworld::NO_REAL_SECRETS).is_some()
    {
        return None;
    }
    // SAFETY: the active window belongs to this UI thread. A render job
    // or an inactive window must not open the clipboard with a null owner.
    let hwnd = unsafe { GetActiveWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    // SAFETY: these names are constant, nul-terminated UTF-16 strings.
    let formats = MARKERS.map(|name| unsafe { RegisterClipboardFormatW(name) });
    if formats.contains(&0) {
        return None;
    }
    // Allocate everything before replacing any existing clipboard data.
    let marker = || Block::new([0, 0].into_iter());
    let markers = [marker()?, marker()?, marker()?];
    let data = Block::new(text.encode_utf16().chain([0]))?;
    let _open = System(hwnd.0 as isize).open()?;
    // SAFETY: _open covers the entire transaction, including failures.
    unsafe {
        EmptyClipboard().ok()?;
    }
    Some(publish(formats, markers, data, Block::transfer))
}

/// CF_UNICODETEXT with monitoring, history and cloud sharing excluded.
/// Call only on the window thread in response to a user copy action.
pub fn put_private(text: &str) -> bool {
    copy(text).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protection_precedes_text_and_failure_never_falls_back() {
        for fail in 0..=4 {
            let mut seen = Vec::new();
            let ok = publish([100, 101, 102], [0u32; 3], 1, |value, id| {
                seen.push((id, value));
                seen.len() != fail + 1
            });
            assert_eq!(ok, fail == 4);
            assert_eq!(
                seen,
                [(100, 0), (101, 0), (102, 0), (UNICODE, 1)][..(fail + 1).min(4)]
            );
        }
        assert!(!put_private(""));
        assert!(!put_private("abc\0def"));
    }
}
