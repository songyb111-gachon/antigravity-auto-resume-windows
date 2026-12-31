//! Fixed program frame and close provenance for the installer.
use super::window::Window;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub(super) fn style(owned: bool) -> (WINDOW_STYLE, WINDOW_EX_STYLE) {
    (
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
        if owned {
            WS_EX_CONTROLPARENT
        } else {
            WS_EX_APPWINDOW
        },
    )
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Close {
    User,
    TaskManager,
    Owner,
}

/// WM_SYSCOMMAND / SC_CLOSE precedes the WM_CLOSE from the caption,
/// system menu or Alt+F4. An unsolicited WM_CLOSE is not that consent.
#[derive(Default)]
pub struct Watch {
    command: Cell<bool>,
    pending: RefCell<VecDeque<Close>>,
    keep: Cell<bool>,
}
impl Watch {
    pub fn attach(window: &Window) -> Rc<Self> {
        let watch = Rc::new(Self::default());
        let q = Rc::clone(&watch);
        window.answer_with(Box::new(move |msg, w, l| q.handle(msg, w.0 as u32, l.0)));
        watch
    }
    fn handle(&self, msg: u32, w: u32, l: isize) -> Option<isize> {
        match msg {
            WM_SYSCOMMAND if w & 0xfff0 == SC_CLOSE => self.command.set(true),
            WM_CLOSE => {
                let why = if self.command.replace(false) {
                    Close::User
                } else {
                    Close::TaskManager
                };
                self.pending.borrow_mut().push_back(why)
            }
            WM_SHOWWINDOW if w == 0 && l == SW_PARENTCLOSING.0 as isize && self.keep.get() => {
                return Some(0);
            }
            _ => {}
        }
        None
    }
    pub fn keep_visible(&self, yes: bool) {
        self.keep.set(yes)
    }
    pub fn take(&self) -> Close {
        self.pending
            .borrow_mut()
            .pop_front()
            .unwrap_or(Close::TaskManager)
    }
}

pub fn allow_foreground(pid: u32) {
    // SAFETY: grant only the launched child permission to present its window.
    let _ = unsafe { AllowSetForegroundWindow(pid) };
}

pub fn mouse() -> (u32, u32, i32, i32) {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
    let mut lines = 3u32;
    // SAFETY: SPI_GETWHEELSCROLLLINES writes one UINT.
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            Some((&raw mut lines).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        (
            lines,
            GetDoubleClickTime(),
            GetSystemMetrics(SM_CXDOUBLECLK),
            GetSystemMetrics(SM_CYDOUBLECLK),
        )
    }
}

pub fn guide() {
    let url = include!("../../../car-brand/src/product.in").guide;
    if !crate::realworld::launch_refused(&[url.into()]) {
        let _ = super::desktop::shell(url, "", "");
    }
}

#[test]
fn fixed_taskbar_program_and_external_close() {
    let (base, extra) = style(false);
    assert!(!base.contains(WS_THICKFRAME) && !base.contains(WS_MAXIMIZEBOX));
    assert!(extra.contains(WS_EX_APPWINDOW) && !extra.contains(WS_EX_TOOLWINDOW));
    let watch = Watch::default();
    watch.handle(WM_SYSCOMMAND, SC_CLOSE, 0);
    watch.handle(WM_CLOSE, 0, 0);
    watch.handle(WM_CLOSE, 0, 0);
    assert_eq!(watch.take(), Close::User);
    assert_eq!(watch.take(), Close::TaskManager);
    watch.keep_visible(true);
    assert_eq!(
        watch.handle(WM_SHOWWINDOW, 0, SW_PARENTCLOSING.0 as isize),
        Some(0)
    );
    assert_eq!(watch.handle(WM_SHOWWINDOW, 0, 0), None);
}
