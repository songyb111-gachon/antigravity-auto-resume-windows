//! The window that is open already and the program started beside it (issue #55; HostApp.cs `HandOver`, WindowReopen.cs
//! `TakeOpenRequest`; WINDOW-DESIGN.md 3.9; seat W0a).
//!
//! Asking is [`crate::handover`]'s, which the watcher uses too: a `WM_COPYDATA` marked "CARP" that carries a page, and on
//! a second line a row's dialog, answered "OPEN" by the window that takes it. Here is the other end. Not a byte differs
//! from the C# window's, so during an update an old program finds a new window and a new program an old one.
//!
//! And here is what a window does to come forward, which Windows allows only a program a person just used: whoever it
//! does not allow stands above the others for a moment and takes nothing, no keyboard and no focus.

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWM_CLOAKED_APP, DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW,
    GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, HWND_NOTOPMOST,
    HWND_TOPMOST, IsIconic, IsWindowVisible, MSGFLT_ALLOW, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindow, WM_COPYDATA, WS_EX_TOPMOST,
};
use windows::core::BOOL;

use crate::handover::{self, FORMS_CLASS, OPEN_REQUEST_MARK};
use crate::paths::{from_wide, normcase};

/// The longest text a request carries, in bytes: a page alone is at most 64, a page with a row's dialog 240.
const LONGEST: usize = 512;

/// What a window is asked to show as it comes forward.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// None: where it is.
    pub page: Option<String>,
    /// A row's dialog on that page, as the asking program wrote it.
    pub row: Option<String>,
}

impl Request {
    /// The text of one, taken apart; whether the page is one of the window's is the window's to say.
    pub fn read(text: &str) -> Request {
        let (page, row) = match text.split_once('\n') {
            Some((page, row)) => (page, Some(row)),
            None => (text, None),
        };
        Request {
            page: Some(page)
                .filter(|page| !page.is_empty())
                .map(str::to_owned),
            row: row.map(str::to_owned),
        }
    }
}

/// The request a `WM_COPYDATA` carries, or None where it is another program's message or a damaged one.
///
/// # Safety
/// `l` is the message's own, while it is being answered.
pub(super) unsafe fn received(l: LPARAM) -> Option<Request> {
    // SAFETY: Windows copied the structure and the bytes it names into this process, for the time of the message.
    let copy = unsafe { (l.0 as *const COPYDATASTRUCT).as_ref() }?;
    let length = copy.cbData as usize;
    if copy.dwData != OPEN_REQUEST_MARK || length > LONGEST || !length.is_multiple_of(2) {
        return None;
    }
    if length == 0 {
        return Some(Request::default());
    }
    if copy.lpData.is_null() {
        return None;
    }
    // SAFETY: as above, `cbData` bytes; read as bytes, for nothing says they lie on an even address.
    let bytes = unsafe { std::slice::from_raw_parts(copy.lpData.cast::<u8>(), length) };
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .collect();
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    String::from_utf16(&units[..end])
        .ok()
        .map(|text| Request::read(&text))
}

/// Lets a program of a lower level ask a window that runs elevated.
pub(super) fn hear(window: HWND) {
    // SAFETY: allows one message to one window of ours.
    let _ = unsafe { ChangeWindowMessageFilterEx(window, WM_COPYDATA, MSGFLT_ALLOW, None) };
}

/// Whether a window of `exe` in another process took the request; then this one has nothing left to do.
pub fn to_an_open_one(exe: &str, page: Option<&str>, row: Option<&str>) -> bool {
    if crate::realworld::hand_over_refused(exe, page, row) {
        return false;
    }
    let text = handover::request_text(page, row);
    taken(exe, &text, &crate::kernel::process_image)
}

fn taken(exe: &str, text: &str, image: &dyn Fn(u32) -> Option<String>) -> bool {
    handover::windows_by(exe, image)
        .into_iter()
        .filter(|(_, process)| *process != std::process::id())
        .any(|(window, process)| handover::ask(window, process, text))
}

/// Whether another process runs `exe`, that very file, with a window on the screen yet or none: what a Dashboard from
/// before v0.6.20, which answers no request, can still be asked.
pub fn runs_already(exe: &str) -> bool {
    let wanted = handover::spelled(exe);
    let name = car_machine::winpath::split(&wanted).1;
    let named = crate::kernel::processes_named(&[&name], &[]).unwrap_or_default();
    let named = named.into_iter().map(|process| (process.pid, process.path));
    another_runs(&wanted, named)
}

fn another_runs(wanted: &str, named: impl IntoIterator<Item = (u32, Option<String>)>) -> bool {
    named
        .into_iter()
        .filter(|(process, _)| *process != std::process::id())
        .filter_map(|(_, path)| path)
        .any(|path| handover::spelled(&path) == wanted)
}

/// Whether a person can see `window`: it is shown, and nobody holds it off the screen.
pub(super) fn on_screen(window: HWND) -> bool {
    // SAFETY: a question about a window.
    unsafe { IsWindowVisible(window) }.as_bool() && cloaked(window) == 0
}

/// Whether a window, of this process or another, still keeps itself off the screen until it is drawn: a window that
/// opens itself again stays until this is over. Another virtual desktop's window is not waited for, and one that cannot
/// be asked is on the screen.
pub fn held_off(window: isize) -> bool {
    cloaked(HWND(window as *mut _)) & DWM_CLOAKED_APP != 0
}

/// Why the window is held off the screen, by the bits of Windows' answer; nought where it is not.
pub(super) fn cloaked(window: HWND) -> u32 {
    let mut why = 0u32;
    // SAFETY: the number is of this frame and as large as the attribute.
    let asked = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut why).cast(),
            size_of::<u32>() as u32,
        )
    };
    if asked.is_ok() { why } else { 0 }
}

struct Search {
    inside: String,
    name: String,
    found: Option<isize>,
}

/// The window on the screen of a program `name` anywhere under `folder`, in another process: the setup program's own,
/// once it has unpacked itself.
pub fn shown_from(folder: &str, name: &str) -> Option<isize> {
    let mut search = Search {
        inside: format!("{}\\", handover::spelled(folder)),
        name: format!("\\{}", normcase(name)),
        found: None,
    };
    // SAFETY: `search` outlives the call, and only `each` touches it.
    let _ = unsafe { EnumWindows(Some(each), LPARAM((&raw mut search) as isize)) };
    search.found
}

unsafe extern "system" fn each(window: HWND, l: LPARAM) -> BOOL {
    // SAFETY: `shown_from`'s own structure. No panic leaves a callback of Windows' (D15).
    let going = std::panic::catch_unwind(|| judge(window, unsafe { &mut *(l.0 as *mut Search) }));
    BOOL::from(going.unwrap_or(true))
}

fn judge(window: HWND, search: &mut Search) -> bool {
    let mut process = 0;
    let mut class = [0u16; 256];
    // SAFETY: questions about a window, into values of this frame.
    let forms = unsafe {
        let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        GetWindowThreadProcessId(window, Some(&mut process));
        !owned && GetClassNameW(window, &mut class) > 0
    };
    if !forms
        || !on_screen(window)
        || process == 0
        || process == std::process::id()
        || !from_wide(&class).starts_with(FORMS_CLASS)
    {
        return true;
    }
    let ours = crate::kernel::process_image(process)
        .map(|image| handover::spelled(&image))
        .is_some_and(|image| image.starts_with(&search.inside) && image.ends_with(&search.name));
    if ours {
        search.found = Some(window.0 as isize);
    }
    !ours
}

/// In front, and with the keyboard where Windows allows it.
pub(super) fn come_forward(window: HWND) {
    // SAFETY: calls on a window of this thread's.
    unsafe {
        forward(
            IsIconic(window).as_bool(),
            || {
                let _ = ShowWindow(window, SW_RESTORE);
            },
            || SetForegroundWindow(window).as_bool(),
            || raise(window),
        );
    }
}
fn forward(
    iconic: bool,
    restore: impl FnOnce(),
    activate: impl FnOnce() -> bool,
    above: impl FnOnce(),
) {
    if iconic {
        restore()
    }
    if !activate() {
        above()
    }
}
#[test]
fn restore_before_activation_and_raise_only_on_denial() {
    for iconic in [false, true] {
        for allowed in [false, true] {
            let trace = std::cell::RefCell::new(String::new());
            let record = |s| trace.borrow_mut().push(s);
            forward(
                iconic,
                || record('R'),
                || {
                    record('F');
                    allowed
                },
                || record('A'),
            );
            assert_eq!(
                trace.into_inner(),
                format!(
                    "{}F{}",
                    if iconic { "R" } else { "" },
                    if allowed { "" } else { "A" }
                )
            );
        }
    }
}

/// Above the others, and nothing taken from whoever is typing: topmost for a moment and back.
pub(super) fn raise(window: HWND) {
    for order in [HWND_TOPMOST, HWND_NOTOPMOST] {
        // SAFETY: the order of a window of this thread's.
        let _ = unsafe {
            SetWindowPos(
                window,
                Some(order),
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
            )
        };
    }
}

/// `next` comes forward where `window` is in front now, which Windows allows the program in front to do; where another
/// program is, nothing moves.
pub(super) fn hand_front(window: HWND, next: isize) {
    // SAFETY: no memory is passed.
    unsafe {
        if GetForegroundWindow() == window {
            let _ = SetForegroundWindow(HWND(next as *mut _));
        }
    }
}

/// What a window to stand behind is.
#[derive(Clone, Copy, Debug)]
struct Front<'a> {
    ours: bool,
    visible: bool,
    minimised: bool,
    topmost: bool,
    class: &'a str,
}

/// Whether a window put behind it is still seen, and stays an ordinary one.
fn stands_before(front: Front<'_>) -> bool {
    // Behind the desktop's or the taskbar's windows it would be out of sight.
    const SHELL: [&str; 4] = [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
    ];
    front.visible
        && !front.ours
        && !front.minimised
        && !front.topmost
        && !SHELL.contains(&front.class)
}

/// Puts `window` directly behind the one a person is working in, without making it active: true once it stands there.
/// The order is left as it is where that is a window of our own, the desktop, or one always on top.
pub(super) fn stand_behind_front(window: HWND) -> bool {
    // SAFETY: a question without a parameter.
    stand_behind(window, unsafe { GetForegroundWindow() })
}

fn stand_behind(window: HWND, front: HWND) -> bool {
    let (mut process, mut class) = (0, [0u16; 64]);
    // SAFETY: questions about a window, into values of this frame; then the order of our own.
    unsafe {
        if front.is_invalid() || front == window {
            return false;
        }
        GetWindowThreadProcessId(front, Some(&mut process));
        GetClassNameW(front, &mut class);
        let topmost = GetWindowLongPtrW(front, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        stands_before(Front {
            ours: process == 0 || process == std::process::id(),
            visible: IsWindowVisible(front).as_bool(),
            minimised: IsIconic(front).as_bool(),
            topmost,
            class: &from_wide(&class),
        }) && SetWindowPos(
            window,
            Some(front),
            0,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
        )
        .is_ok()
    }
}

#[cfg(test)]
mod elsewhere;
#[cfg(test)]
mod tests;
