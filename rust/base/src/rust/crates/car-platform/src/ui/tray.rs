//! Shell notification icon, identified by the hidden top-level HWND and
//! UID 1. Only this thread reads the queue or hands the shell a new HICON.
use super::{Drawn, Pixels, Step, dpi::PerMonitor, taskbar::Icon};
use std::{
    cell::RefCell,
    collections::VecDeque,
    path::Path,
    sync::atomic::{AtomicU32, Ordering},
};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{
                NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
                WTSUnRegisterSessionNotification,
            },
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, w},
};
pub mod fonts;
pub mod layer;
mod native;
pub use native::Tracking;
pub mod notice;
mod placement;
mod plain;
#[cfg(feature = "soak-tray")]
mod soak;
pub use placement::Placement;

const CALLBACK: u32 = WM_APP + 1;
const FRAMES: u32 = WM_APP + 2;
const UID: u32 = 1;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Callback { note: u16, point: (i32, i32) },
    Session(usize),
    Timer(usize),
    Restart,
    Frames,
    Close,
}
fn decode(msg: u32, w: usize, l: isize, restart: u32) -> Option<Message> {
    Some(match msg {
        CALLBACK => Message::Callback {
            note: l as u16,
            point: (w as i16 as i32, (w >> 16) as i16 as i32),
        },
        WM_TIMER => Message::Timer(w),
        WM_WTSSESSION_CHANGE => Message::Session(w),
        FRAMES => Message::Frames,
        WM_ENDSESSION if w != 0 => Message::Close,
        WM_CLOSE | WM_DESTROY => Message::Close,
        m if restart != 0 && m == restart => Message::Restart,
        _ => return None,
    })
}
struct Queue {
    window: HWND,
    restart: u32,
    messages: VecDeque<Message>,
    ending: Option<Box<dyn FnOnce()>>,
}
thread_local! {static QUEUES:RefCell<Vec<Queue>>=const{RefCell::new(Vec::new())};}

unsafe extern "system" fn receive(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    car_machine::caught::catch(|| {
        let taken = QUEUES.with_borrow_mut(|all| {
            let q = all.iter_mut().find(|q| q.window == window)?;
            q.messages.push_back(decode(msg, w.0, l.0, q.restart)?);
            Some(if msg == WM_ENDSESSION {
                q.ending.take()
            } else {
                None
            })
        });
        if let Some(end) = taken {
            // Windows need not give the pump another turn after we return.
            if let Some(settle) = end {
                settle();
            }
            return LRESULT(0);
        }
        // SAFETY: forward the original arguments outside the queue borrow.
        unsafe { DefWindowProcW(window, msg, w, l) }
    })
    .unwrap_or_default()
}

struct Hidden {
    window: HWND,
    name: HSTRING,
    instance: HINSTANCE,
    watch: bool,
}
impl Hidden {
    fn new() -> Drawn<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(1);
        let name = HSTRING::from(format!(
            car_machine::product_text!(tray_class),
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        // SAFETY: program module and callback are permanent. The class name
        // lives in Hidden until both the window and class are gone.
        unsafe {
            let instance = GetModuleHandleW(None).step("GetModuleHandleW")?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                hInstance: instance,
                lpszClassName: windows::core::PCWSTR(name.as_ptr()),
                lpfnWndProc: Some(receive),
                ..Default::default()
            };
            if RegisterClassExW(&class) == 0 {
                return Err(windows::core::Error::from_thread()).step("RegisterClassExW");
            }
            let mut hidden = Self {
                window: HWND::default(),
                name,
                instance,
                watch: false,
            };
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                &hidden.name,
                crate::wide_name::wide_name!(include!("../../../car-brand/src/product.in").name),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
            .step("CreateWindowExW")?;
            hidden.window = hwnd;
            let restart = RegisterWindowMessageW(w!("TaskbarCreated"));
            QUEUES.with_borrow_mut(|all| {
                all.push(Queue {
                    window: hwnd,
                    restart,
                    messages: VecDeque::new(),
                    ending: None,
                })
            });
            hidden.watch = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).is_ok();
            Ok(hidden)
        }
    }
}
impl Drop for Hidden {
    fn drop(&mut self) {
        // SAFETY: this thread owns both. Removing the queue first also
        // prevents a late WM_DESTROY being delivered to a recycled handle.
        unsafe {
            if !self.window.0.is_null() {
                if self.watch {
                    let _ = WTSUnRegisterSessionNotification(self.window);
                }
                QUEUES.with_borrow_mut(|all| all.retain(|q| q.window != self.window));
                let _ = DestroyWindow(self.window);
            }
            let _ = UnregisterClassW(&self.name, Some(self.instance));
        }
    }
}
pub struct Tray {
    hidden: Hidden,
    base: HICON,
    owned: bool,
    frame: Option<Icon>,
    size: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Add,
    Modify,
    Frame,
    Version,
    Delete,
}
impl Change {
    /// The probe observes the same flags and bounded text as the shell.
    /// No window, image or notification-area registration is required.
    pub fn recorded(self, text: &str, system: bool) -> String {
        let d = data(HWND::default(), HICON::default(), self, text, system);
        let call = "Shell_NotifyIconW";
        match self {
            Change::Version => format!("{call} {} {NOTIFYICON_VERSION_4}", NIM_SETVERSION.0),
            Change::Delete => format!("{call} {}", NIM_DELETE.0),
            _ => {
                let op = if self == Change::Add {
                    NIM_ADD
                } else {
                    NIM_MODIFY
                };
                let flags = d.uFlags.0;
                let label = crate::paths::from_wide(&d.szTip).replace('\n', "\\n");
                format!("{call} {} {flags} app {label}", op.0)
            }
        }
    }
}
fn data(
    window: HWND,
    icon: HICON,
    change: Change,
    text: &str,
    system_tip: bool,
) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: UID,
        ..Default::default()
    };
    match change {
        Change::Version => d.Anonymous.uVersion = NOTIFYICON_VERSION_4,
        Change::Delete => {}
        Change::Frame => {
            d.uFlags = NIF_ICON;
            d.hIcon = icon
        }
        Change::Add | Change::Modify => {
            d.uFlags = NIF_MESSAGE | NIF_TIP | NIF_ICON;
            if system_tip {
                d.uFlags |= NIF_SHOWTIP;
            }
            d.hIcon = icon;
            d.uCallbackMessage = CALLBACK;
            // TrayWords counts scalar values. The shell's final buffer
            // counts UTF-16 code units and must still have a terminator.
            let mut used = 0;
            for ch in text.chars() {
                let end = used + ch.len_utf16();
                if ch == '\0' || end >= d.szTip.len() {
                    break;
                }
                ch.encode_utf16(&mut d.szTip[used..end]);
                used = end
            }
        }
    }
    #[cfg(feature = "soak-tray")]
    if matches!(change, Change::Add | Change::Modify | Change::Frame) {
        d.uFlags |= NIF_STATE;
        d.dwState = NIS_HIDDEN;
        d.dwStateMask = NIS_HIDDEN;
    }
    d
}
impl Tray {
    pub fn on_session_end(&self, settle: impl FnOnce() + 'static) {
        QUEUES.with_borrow_mut(|all| {
            if let Some(q) = all.iter_mut().find(|q| q.window == self.hidden.window) {
                q.ending = Some(Box::new(settle));
            }
        });
    }

    pub fn new(path: &Path) -> Drawn<Self> {
        let hidden = Hidden::new()?;
        // SAFETY: an installation image is loaded by file name with no
        // LR_SHARED. IDI_APPLICATION, on the other hand, is never destroyed.
        unsafe {
            let size = GetSystemMetrics(SM_CXSMICON);
            let height = GetSystemMetrics(SM_CYSMICON);
            let loaded = if path.is_file() {
                LoadImageW(
                    None,
                    &HSTRING::from(path.as_os_str()),
                    IMAGE_ICON,
                    size,
                    height,
                    LR_LOADFROMFILE,
                )
                .ok()
            } else {
                None
            };
            let base = match loaded {
                Some(i) => HICON(i.0),
                None => LoadIconW(None, IDI_APPLICATION).step("LoadIconW")?,
            };
            Ok(Self {
                hidden,
                base,
                owned: loaded.is_some(),
                frame: None,
                size,
            })
        }
    }
    pub fn frame_size(&self) -> Option<i32> {
        self.owned.then_some(self.size)
    }
    pub fn take(&self) -> VecDeque<Message> {
        QUEUES.with_borrow_mut(|all| {
            all.iter_mut()
                .find(|q| q.window == self.hidden.window)
                .map(|q| std::mem::take(&mut q.messages))
                .unwrap_or_default()
        })
    }
    pub fn timer(&self, id: usize, ms: Option<u32>) {
        // SAFETY: the window is ours, no callback is given.
        unsafe {
            match ms {
                Some(ms) => {
                    SetTimer(Some(self.hidden.window), id, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(self.hidden.window), id);
                }
            }
        }
    }
    pub fn rect(&self) -> Option<Pixels> {
        let _scale = PerMonitor::enter();
        let id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.hidden.window,
            uID: UID,
            ..Default::default()
        };
        // SAFETY: the identifier is borrowed only for this call.
        let r = unsafe { Shell_NotifyIconGetRect(&id) }.ok()?;
        (r.right > r.left && r.bottom > r.top)
            .then(|| Pixels::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
    pub fn notify(&self, change: Change, text: &str, system_tip: bool) -> bool {
        let message = match change {
            Change::Add => NIM_ADD,
            Change::Modify | Change::Frame => NIM_MODIFY,
            Change::Delete => NIM_DELETE,
            Change::Version => NIM_SETVERSION,
        };
        let d = data(
            self.hidden.window,
            self.frame.as_ref().map_or(self.base, Icon::handle),
            change,
            text,
            system_tip,
        );
        // SAFETY: both image and inline text live until the shell has copied them.
        unsafe { Shell_NotifyIconW(message, &d).as_bool() }
    }
    /// Hold the previous handle across the notify, including on a fallback
    /// to the installed icon.
    pub fn replace(
        &mut self,
        next: Option<Icon>,
        change: Change,
        text: &str,
        system_tip: bool,
    ) -> bool {
        #[cfg(feature = "soak-tray")]
        soak::drawn();
        let old = std::mem::replace(&mut self.frame, next);
        let applied = self.notify(change, text, system_tip);
        if !applied {
            self.frame = old;
        }
        applied
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        self.notify(Change::Delete, "", false);
        self.frame.take();
        if self.owned {
            // SAFETY: loaded without LR_SHARED and no longer shown.
            let _ = unsafe { DestroyIcon(self.base) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_instrumented_host_hides_the_icon_on_add_modify_and_frame() {
        for system in [true, false] {
            for (change, changes_icon) in [
                (Change::Add, true),
                (Change::Version, false),
                (Change::Frame, true),
                (Change::Modify, true),
                (Change::Delete, false),
                (Change::Add, true),
            ] {
                let d = data(HWND::default(), HICON::default(), change, "Working", system);
                let hidden = cfg!(feature = "soak-tray") && changes_icon;
                assert_eq!(d.uFlags.0 & 8 != 0, hidden, "{change:?}");
                assert_eq!(d.dwState.0, u32::from(hidden), "{change:?}");
                assert_eq!(d.dwStateMask.0, u32::from(hidden), "{change:?}");
            }
        }
    }

    #[test]
    fn identity_flags_and_message_coordinates_are_the_shells() {
        for change in [
            Change::Add,
            Change::Modify,
            Change::Frame,
            Change::Delete,
            Change::Version,
        ] {
            let d = data(
                HWND::default(),
                HICON::default(),
                change,
                &"한".repeat(129),
                true,
            );
            assert_eq!(d.uID, 1);
            // Match the actual shell request in both builds. A status update
            // and an animation frame must never undo the probe's hidden state.
            let state = if cfg!(feature = "soak-tray") {
                NIF_STATE.0
            } else {
                0
            };
            match change {
                Change::Add | Change::Modify => {
                    assert_eq!(
                        d.uFlags.0,
                        (NIF_MESSAGE | NIF_TIP | NIF_ICON | NIF_SHOWTIP).0 | state
                    );
                    assert_eq!(d.szTip[127], 0);
                    assert_eq!(d.uCallbackMessage, 0x8001);
                }
                Change::Frame => assert_eq!(d.uFlags.0, NIF_ICON.0 | state),
                Change::Delete | Change::Version => assert_eq!(d.uFlags.0, 0),
            }
        }
        assert_eq!(
            decode(CALLBACK, 0xfffe_ffff, 0x10406, 9),
            Some(Message::Callback {
                note: 0x406,
                point: (-1, -2)
            })
        );
        let label = "a".repeat(126) + "\u{1F514}";
        let tip = data(
            HWND::default(),
            HICON::default(),
            Change::Modify,
            &label,
            true,
        )
        .szTip;
        assert_eq!(tip[126..], [0, 0]);
        assert_eq!(decode(0, 0, 0, 0), None);
        assert_eq!(decode(9001, 0, 0, 9001), Some(Message::Restart));
    }
}

#[test]
fn only_confirmed_sign_out_closes_the_tray() {
    assert_eq!(decode(WM_QUERYENDSESSION, 0, 0, 0), None);
    assert_eq!(decode(WM_ENDSESSION, 0, 0, 0), None);
    assert_eq!(decode(WM_ENDSESSION, 1, 0, 0), Some(Message::Close));
}
