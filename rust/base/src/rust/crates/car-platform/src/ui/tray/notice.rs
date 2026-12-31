//! Read-only notification preferences and the appbar end when the icon
//! rectangle is unavailable. No process or foreground change.
use super::*;
pub fn duration_ms() -> Option<u64> {
    let mut seconds = 0u32;
    // SAFETY: SPI_GETMESSAGEDURATION fills one DWORD.
    unsafe {
        SystemParametersInfoW(
            SPI_GETMESSAGEDURATION,
            0,
            Some(std::ptr::from_mut(&mut seconds).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?
    }
    (seconds > 0).then_some(seconds as u64 * 1000)
}
pub fn corner() -> Option<Pixels> {
    let _dpi = PerMonitor::enter();
    let mut data = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    // SAFETY: the shell fills the sized local APPBARDATA.
    if unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut data) } == 0 {
        return None;
    }
    let r = data.rc;
    if r.right <= r.left || r.bottom <= r.top {
        return None;
    }
    Some(if matches!(data.uEdge, 0 | 2) {
        Pixels::new(r.left, r.bottom - 2, r.right - r.left, 1)
    } else {
        Pixels::new(r.right - 2, r.top, 1, r.bottom - r.top)
    })
}

/// Just the three plain names CardStack compares. Never keep window text,
/// a full path, a window handle or a process identifier.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Focus {
    front: Option<String>,
    process: Option<String>,
    focus: Option<String>,
}

fn plain(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let safe = name.encode_utf16().count() <= 64
        && name.chars().all(|c| {
            c.len_utf16() == 1
                && (car_machine::pytext::is_alpha(c.encode_utf8(&mut [0; 4]))
                    || car_machine::pytext::decimal_value(c).is_some()
                    || matches!(c, '_' | '.' | ':' | '-'))
        });
    Some(if safe { name } else { "other" }.to_owned())
}
impl Focus {
    pub fn line(&self, after: &Self) -> Option<String> {
        let said = |s: &Self| {
            format!(
                "{} ({}), focus {}",
                s.front.as_deref().unwrap_or("None"),
                s.process.as_deref().unwrap_or("None"),
                s.focus.as_deref().unwrap_or("None")
            )
        };
        (self != after).then(|| {
            format!(
                "notification card: the keyboard moved while it was shown: {} -> {}",
                said(self),
                said(after)
            )
        })
    }
    pub fn read() -> Self {
        if crate::realworld::stand_in_processes().is_some() {
            return Self::default();
        }
        fn class(hwnd: HWND) -> Option<String> {
            if hwnd.0.is_null() {
                return None;
            }
            let mut name = [0u16; 256];
            // SAFETY: Windows writes at most the supplied class buffer.
            let count = unsafe { GetClassNameW(hwnd, &mut name) };
            plain(&String::from_utf16_lossy(&name[..count as usize]))
        }
        // SAFETY: transient handles are only used as inputs, never owned.
        let front = unsafe { GetForegroundWindow() };
        if front.0.is_null() {
            return Self::default();
        }
        let mut pid = 0;
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: both outputs are owned locals. The thread can vanish.
        let thread = unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) };
        // SAFETY: sized GUITHREADINFO lives through the query.
        let focus = if thread != 0 && unsafe { GetGUIThreadInfo(thread, &mut info) }.is_ok() {
            class(info.hwndFocus)
        } else {
            None
        };
        let process = crate::win::open_process(0x1000, pid)
            .and_then(|p| crate::kernel::image_of(p.raw(), 1024))
            .and_then(|path| plain(path.rsplit(['\\', '/']).next()?));
        Self {
            front: class(front),
            process,
            focus,
        }
    }
}
#[test]
fn ledger_focus_names() {
    let before = Focus {
        front: plain("Frame_1"),
        process: plain("editor.exe"),
        focus: plain("Edit"),
    };
    assert!(before.line(&before).is_none());
    let after = Focus {
        front: plain("한글-2"),
        process: plain("a folder/title"),
        focus: plain(""),
    };
    assert_eq!(
        before.line(&after).unwrap(),
        "notification card: the keyboard moved while it was shown: Frame_1 (editor.exe), focus Edit -> 한글-2 (other), focus None"
    );
    for name in ["text with words", "C:\\name", "Ⅳ", "a\nb", &"a".repeat(65)] {
        assert_eq!(plain(name).as_deref(), Some("other"))
    }
}
