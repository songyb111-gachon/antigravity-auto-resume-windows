//! One owner for a window handle, and the one procedure every window of ours is made with.
//!
//! [`Own`] is the handle: made by [`Own::new`], destroyed when it is dropped, on the thread that made it. What answers
//! its messages is a [`Procedure`], held by the window itself from its first message to its last, so nothing a message
//! needs can be gone while Windows still sends one. No panic leaves the procedure (D15).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow, GCLP_WNDPROC,
    GWLP_USERDATA, GetClassLongPtrW, GetWindowLongPtrW, HMENU, IDC_ARROW, LoadCursorW, LoadIconW,
    RegisterClassExW, SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_NCCREATE, WM_NCDESTROY,
    WNDCLASSEXW,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::ui::dpi::PerMonitor;
use crate::ui::{DrawError, Drawn, Pixels, Step};

/// What kind of window it is, by the name Windows knows its class by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// A window a person opens. The name is part of how programs of ours find one that is open, the released ones too:
    /// it begins as every Windows Forms window's does ([`crate::handover::FORMS_CLASS`]).
    Main,
    /// Everything beside one: dialogs, the edge, the surfaces of the notification area. Never found by that name.
    Beside,
    Probe,
}

#[test]
fn a_dialog_has_no_icon_of_its_own() {
    assert!(Class::Main.icon().is_some());
    assert!(Class::Beside.icon().is_none());
}

#[test]
fn only_the_main_class_carries_the_released_prefix() {
    // SAFETY: both names point into terminated, static string literals.
    unsafe {
        assert_eq!(
            Class::Main.name().to_string().unwrap(),
            "WindowsForms10.CodexAutoResume.Window"
        );
        assert!(
            !Class::Beside
                .name()
                .to_string()
                .unwrap()
                .starts_with("WindowsForms10.")
        );
    }
}

impl Class {
    fn name(self) -> PCWSTR {
        match self {
            Class::Main => crate::wide_name::wide_name!(
                include!("../../../../car-brand/src/product.in").forms_class
            ),
            Class::Beside => crate::wide_name::wide_name!(
                include!("../../../../car-brand/src/product.in").beside_class
            ),
            Class::Probe => w!("CarOpening.Hidden"),
        }
    }

    /// The program's icon in the caption and the window switcher: a window a person opens has it, what stands beside
    /// one does not.
    fn icon(self) -> Option<PCWSTR> {
        (self != Class::Beside).then_some(PCWSTR(std::ptr::without_provenance(1)))
    }

    /// Registers it, once for the process; it stays for as long as the process does.
    fn register(self) -> Drawn<HINSTANCE> {
        static MADE: [OnceLock<Result<(), DrawError>>; 3] = [const { OnceLock::new() }; 3];
        // SAFETY: the program's own module, which is never unloaded while it runs.
        let module = unsafe { GetModuleHandleW(None) }.step("GetModuleHandleW")?;
        MADE[self as usize]
            .get_or_init(|| {
                // SAFETY: Windows' own arrow, and the program's first icon where it has one; both are shared and never freed.
                let (cursor, icon) = unsafe {
                    (
                        LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        self.icon()
                            .and_then(|name| LoadIconW(Some(module.into()), name).ok())
                            .unwrap_or_default(),
                    )
                };
                let class = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: CS_DBLCLKS,
                    lpfnWndProc: Some(procedure),
                    hInstance: module.into(),
                    hIcon: icon,
                    hCursor: cursor,
                    lpszClassName: self.name(),
                    ..Default::default()
                };
                // SAFETY: the structure and the name it points to outlive the call; the procedure lives as long as the
                // program.
                if unsafe { RegisterClassExW(&class) } == 0 {
                    return Err(windows::core::Error::from_thread()).step("RegisterClassExW");
                }
                Ok(())
            })
            .map(|()| module.into())
    }
}

/// Windows' own answer.
pub(super) fn default(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    handed_on(message, l);
    // SAFETY: a message as Windows sent it, but for a parameter whose meaning is documented where it is changed.
    unsafe { DefWindowProcW(window, message, w, l) }
}

#[cfg(not(test))]
fn handed_on(_: u32, _: LPARAM) {}

/// A hidden window shows nothing of what Windows would paint: what it was handed is written down.
#[cfg(test)]
fn handed_on(message: u32, l: LPARAM) {
    super::tests::HANDED.with_borrow_mut(|handed| handed.push((message, l.0)));
}

/// Whether the window's procedure is ours.
pub(super) fn ours(window: HWND) -> bool {
    // SAFETY: a question about a window; the answer is only compared.
    unsafe { GetClassLongPtrW(window, GCLP_WNDPROC) == procedure as *const () as usize }
}

/// Answers a window's messages.
pub trait Procedure {
    /// None hands the message on to Windows' own answer. Called again inside itself whenever a call made in it sends one.
    fn message(&self, window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT>;

    /// A panic was caught while it answered `message`; Windows answers it instead.
    fn failed(&self, _message: u32) {}
}

type Held = Rc<dyn Procedure>;

/// What a window is made with.
pub struct Make<'a> {
    pub class: Class,
    pub style: WINDOW_STYLE,
    pub extended: WINDOW_EX_STYLE,
    pub owner: Option<HWND>,
    pub at: Pixels,
    pub title: &'a str,
}

/// A window this thread made, destroyed when it is dropped.
pub struct Own(HWND);

impl Own {
    pub fn new(make: Make<'_>, procedure: Held) -> Drawn<Own> {
        let module = make.class.register()?;
        let title = HSTRING::from(make.title);
        // A window is of the awareness its thread has as it is made, whatever the program's manifest says.
        let _scale = PerMonitor::enter();
        let mut handed = Some(procedure);
        // SAFETY: the class is registered; the title and `handed` outlive the call, and `handed` is only read through
        // this pointer, by the first message, inside it.
        let window = unsafe {
            CreateWindowExW(
                make.extended,
                make.class.name(),
                &title,
                make.style,
                make.at.x,
                make.at.y,
                make.at.w,
                make.at.h,
                make.owner,
                None::<HMENU>,
                Some(module),
                Some((&raw mut handed).cast_const().cast()),
            )
        }
        .step("CreateWindowExW")?;
        Ok(Own(window))
    }

    pub fn handle(&self) -> HWND {
        self.0
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        // SAFETY: a window this thread made (the handle is not Send). One that is gone already, with its owner, makes
        // the call fail: a handle of this thread's is not given to another window while the thread knows it by it.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let answered = catch_unwind(AssertUnwindSafe(|| answer(window, message, w, l)));
    let answered = answered.unwrap_or_else(|_| {
        // SAFETY: as in `answer`: the pointer is the window's own, or null.
        let held = unsafe { held(window) };
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if let Some(held) = held {
                held.failed(message);
            }
        }));
        None
    });
    if message == WM_NCDESTROY {
        // Whatever became of the answer: this is the last message, and nobody comes back for the box.
        let _ = catch_unwind(|| {
            // SAFETY: the box of the first message, taken back once: the word is null afterwards and no message follows.
            unsafe {
                let kept = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut Held;
                if !kept.is_null() {
                    drop(Box::from_raw(kept));
                }
            }
        });
    }
    answered.unwrap_or_else(|| default(window, message, w, l))
}

/// A share of what answers `window`.
///
/// # Safety
/// `window` is of a class of this module, and the caller is on its thread.
unsafe fn held(window: HWND) -> Option<Held> {
    // SAFETY: the window's own word is null or the box `answer` put there at its first message; it is taken away and
    // freed at its last, on this thread, so it is whole now.
    unsafe {
        let kept = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Held;
        kept.as_ref().cloned()
    }
}

fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    if message == WM_NCCREATE {
        // SAFETY: Windows hands WM_NCCREATE the structure of the creation in progress, whose parameter is `Own::new`'s
        // `handed`. The box is the window's from here on.
        unsafe {
            let made = &*(l.0 as *const CREATESTRUCTW);
            if let Some(held) = (*made.lpCreateParams.cast::<Option<Held>>()).take() {
                SetWindowLongPtrW(
                    window,
                    GWLP_USERDATA,
                    Box::into_raw(Box::new(held)) as isize,
                );
            }
        }
    }
    // A share of its own for the time of this message: a window may be dropped inside one.
    // SAFETY: Windows calls a window's procedure on its thread.
    let held = unsafe { held(window) }?;
    held.message(window, message, w, l)
}
