//! For tests only (feature `repeat-probe`; a shipped build has none of it): this product's own windows, really shown, where
//! nobody sees them.
//!
//! The test program starts itself again on a desktop of its own that is never switched to (tests/repeatcheck's
//! RepeatDesktop.cs, for Rust): nothing drawn there is on any screen, no key or pointer reaches it, and Explorer is not
//! there, so no icon is added to anybody's notification area. [`proved`] reads that back before the first window. What a
//! surface reads of this PC that a test needs to vary - high contrast, the text size, the date, the pointer - is
//! [`Look`]'s, set by [`look_as`]; until then every one of them is Windows' own answer.

mod explorer;

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use windows::Win32::Foundation::{GENERIC_ALL, HANDLE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, DESKTOP_ENUMERATE, DESKTOP_READOBJECTS,
    EnumDesktopWindows, GetThreadDesktop, GetUserObjectInformationW, HDESK, OpenDesktopW, UOI_NAME,
};
use windows::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateWaitableTimerW, GetCurrentThreadId, SetWaitableTimer,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GUITHREADINFO, GetClassNameW, GetGUIThreadInfo, GetWindowRect,
    GetWindowThreadProcessId, IsWindowVisible, PostMessageW, RegisterWindowMessageW,
    SMTO_ABORTIFHUNG, SW_SHOWNOACTIVATE, SendMessageTimeoutW, ShowWindow, WM_DPICHANGED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{BOOL, HSTRING, w};

use crate::spawn::{Spawn, Stream, SystemStarter, place};

pub use super::access::probe::{Reader, serve};
pub use explorer::Explorer;

const DESKTOP: &str = "CAR_REPEAT_DESKTOP";

/// What a surface reads of the PC, as a test wants it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub contrast: bool,
    pub text: f64,
    pub day: (i64, i64, i64),
    pub pointer: (i32, i32),
    /// Whether a window that asks for the keyboard gets it, as where a person sits: Windows gives it to none on a desktop
    /// nobody looks at. Without it a menu of ours refuses, and Windows' own opens in its place.
    pub front: bool,
}
static LOOK: Mutex<Option<Look>> = Mutex::new(None);

pub fn look_as(look: Look) {
    *LOOK.lock().unwrap_or_else(PoisonError::into_inner) = Some(look);
}
/// None outside a test that set one.
pub fn look() -> Option<Look> {
    *LOOK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The window of this thread that would have the keyboard, where the test lets one have it.
pub(super) fn front() -> Option<isize> {
    // SAFETY: a question without a parameter.
    look()
        .filter(|look| look.front)
        .map(|_| unsafe { GetActiveWindow() }.0 as isize)
}

/// Nothing until a check holds it: the bits of the seconds.
static TIME: AtomicU64 = AtomicU64::new(0);
/// What the windows of this process take for the time: so that a countdown writes nothing it has not written before.
pub fn time_is(seconds: f64) {
    TIME.store(seconds.to_bits(), Ordering::Release);
}
pub(super) fn time() -> Option<f64> {
    let held = f64::from_bits(TIME.load(Ordering::Acquire));
    (held > 0. && here()).then_some(held)
}

/// When a screen would take the next frame of a window here. Nobody's screen does: its frames are thrown away at once, and a
/// window that is told so draws as fast as it can, for which a card's driver keeps memory no window ever has.
pub(super) struct Pace(pub(super) OwnedHandle);
impl Default for Pace {
    fn default() -> Pace {
        // SAFETY: a new timer of this process's own, and nobody else's to close.
        let made = unsafe {
            let timer = CreateWaitableTimerW(None, true, None).expect("a timer");
            Pace(OwnedHandle::from_raw_handle(timer.0))
        };
        made.set(0);
        made
    }
}
impl Pace {
    /// A frame was handed over: the next is taken a sixtieth of a second later.
    pub(super) fn shown(&self) {
        self.set(-166_667);
    }
    fn set(&self, due: i64) {
        // SAFETY: this value's timer, with a time of this frame and nothing to call.
        let _ = unsafe {
            let timer = HANDLE(self.0.as_raw_handle());
            SetWaitableTimer(timer, &due, 0, None, None, false)
        };
    }
}

static LOSE: AtomicBool = AtomicBool::new(false);
/// The next frame a window of this process draws loses its device, as when a driver is updated.
pub fn lose_device() {
    LOSE.store(true, Ordering::Release);
}
pub(super) fn loses() -> bool {
    LOSE.swap(false, Ordering::AcqRel)
}

/// Whether this process is the one on the desktop of its own.
pub fn here() -> bool {
    std::env::var_os(DESKTOP).is_some()
}

struct Desk(HDESK);
impl Drop for Desk {
    fn drop(&mut self) {
        // SAFETY: a desktop this module opened, closed once.
        let _ = unsafe { CloseDesktop(self.0) };
    }
}

/// A copy of this program with a product program's own manifest, beside it, where its names are found; gone with this
/// value. A manifest says what heap a process has (the segment heap), and a test program's own says nothing.
pub struct Program(PathBuf);
impl Program {
    pub fn with(manifest: &[u8]) -> Program {
        let this = std::env::current_exe().expect("this program");
        let copy = this.with_extension(format!("{}.exe", std::process::id()));
        std::fs::copy(&this, &copy).expect("a copy of this program");
        let copy = Program(copy);
        crate::memprobe::write_manifest(&copy.0, manifest).expect("its manifest");
        copy
    }
    /// The same as `path`, in an installation a test has made: what a program finds beside itself, it finds there. The
    /// names of its calls are linked beside it.
    pub fn installed(path: PathBuf, manifest: &[u8]) -> Program {
        let this = std::env::current_exe().expect("this program");
        std::fs::copy(&this, &path).expect("a copy of this program");
        let names = this.with_extension("pdb");
        let beside = path.with_file_name(names.file_name().expect("a name"));
        let _ = std::fs::hard_link(&names, beside);
        crate::memprobe::write_manifest(&path, manifest).expect("its manifest");
        Program(path)
    }
}
impl Drop for Program {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// `program` with `args`, and `env` beside this one's own, on a desktop of its own, and what it ended with. It ends with
/// this process: it is in a job before it has run anything. It has no console and writes where this one does.
pub fn again(program: &Program, args: &[&str], env: &[(&str, &str)]) -> std::io::Result<i32> {
    static MADE: AtomicU32 = AtomicU32::new(0);
    let made = MADE.fetch_add(1, Ordering::Relaxed);
    let name = format!("CarRepeat-{}-{made}", std::process::id());
    // SAFETY: the name outlives the call. Nobody switches to it.
    let _desk = Desk(unsafe {
        CreateDesktopW(
            &HSTRING::from(name.as_str()),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            GENERIC_ALL.0,
            None,
        )?
    });
    let added = env
        .iter()
        .chain(&[(DESKTOP, name.as_str())])
        .copied()
        .collect::<Vec<_>>();
    let mut all: Vec<_> = std::env::vars_os()
        .filter(|(key, _)| !added.iter().any(|(each, _)| key == *each))
        .collect();
    all.extend(added.iter().map(|(key, value)| (key.into(), value.into())));
    let path = program.0.to_str().expect("a name in Unicode");
    let spawn = Spawn::new(std::iter::once(path).chain(args.iter().copied()))
        .with_env(all)
        .with_flags(CREATE_SUSPENDED.0)
        .with_streams(Stream::Null, Stream::Inherit, Stream::Inherit);
    let mut child = place::on_desktop(&name, || SystemStarter.start_listed(&spawn))
        .map_err(|error| std::io::Error::other(format!("{error:?}")))?;
    let _job = crate::job::own_tree(&mut child)?;
    Ok(child.wait()?.code().unwrap_or(-1))
}

fn name_of(desk: HDESK) -> String {
    let mut name = [0u16; 128];
    // SAFETY: Windows writes at most the bytes said.
    unsafe {
        GetUserObjectInformationW(
            HANDLE(desk.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            size_of_val(&name) as u32,
            None,
        )
    }
    .expect("a desktop has a name");
    crate::paths::from_wide(&name)
}

/// This process's top-level windows on `desk`.
fn mine(desk: HDESK) -> Vec<HWND> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        let _ = car_machine::caught::catch(|| {
            let mut process = 0;
            // SAFETY: `found` is the list of the frame that waits for the enumeration, and `process` this one's.
            unsafe {
                GetWindowThreadProcessId(window, Some(&mut process));
                if process == std::process::id() {
                    (*(found.0 as *mut Vec<HWND>)).push(window);
                }
            }
        });
        true.into()
    }
    let mut found = Vec::new();
    // SAFETY: the list outlives the enumeration, which has ended when the call returns. An empty desktop is an error of
    // Windows' and an empty list here.
    let _ = unsafe { EnumDesktopWindows(Some(desk), Some(each), LPARAM(&raw mut found as isize)) };
    found
}
fn own() -> HDESK {
    // SAFETY: a question; the desktop is the thread's own and is not closed.
    unsafe { GetThreadDesktop(GetCurrentThreadId()) }.expect("a thread has a desktop")
}

/// Nothing of this process's is on the desktop a person sees.
pub fn nothing_there() {
    // SAFETY: a plain request, read only.
    let seen = Desk(
        unsafe {
            OpenDesktopW(
                w!("Default"),
                DESKTOP_CONTROL_FLAGS(0),
                false,
                DESKTOP_READOBJECTS.0 | DESKTOP_ENUMERATE.0,
            )
        }
        .expect("the person's desktop can be read"),
    );
    assert_eq!(mine(seen.0).len(), 0, "windows on the person's desktop");
}

/// Stops the test unless this process stands on the desktop it was started on, the smallest window there is appears
/// there, and none of it does where a person looks.
pub fn proved() {
    let wanted = std::env::var(DESKTOP).unwrap_or_default();
    let name = name_of(own());
    assert!(
        wanted.starts_with("CarRepeat-") && name == wanted,
        "the desktop is {name}, not its own"
    );
    // SAFETY: a class of Windows' own, one pixel, on the desktop just named; destroyed here.
    unsafe {
        let smallest = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            None,
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
        .expect("the smallest window");
        let _ = ShowWindow(smallest, SW_SHOWNOACTIVATE);
        let there = mine(own()).contains(&smallest);
        nothing_there();
        let _ = DestroyWindow(smallest);
        assert!(there, "the smallest window is not on its own desktop");
    }
}

/// Explorer's word to every window that it began again.
pub fn restarted() -> u32 {
    // SAFETY: a string Windows copies.
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

/// One of this process's windows here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub window: isize,
    pub class: String,
    pub shown: bool,
    /// Left, top, right, bottom on the screen.
    pub at: [i32; 4],
    /// Where what the window draws begins on the screen.
    pub inside: (i32, i32),
}
/// This process's top-level windows on its own desktop, from the top.
pub fn windows() -> Vec<Standing> {
    mine(own())
        .into_iter()
        .map(|window| {
            let mut name = [0u16; 256];
            let mut at = Default::default();
            let mut inside = POINT::default();
            // SAFETY: Windows writes at most the buffer given, one rectangle and one point; a window gone meanwhile
            // answers an error.
            let (count, shown) = unsafe {
                let _ = GetWindowRect(window, &mut at);
                let _ = ClientToScreen(window, &mut inside);
                (GetClassNameW(window, &mut name), IsWindowVisible(window))
            };
            Standing {
                window: window.0 as isize,
                class: String::from_utf16_lossy(&name[..count.max(0) as usize]),
                shown: shown.as_bool(),
                at: [at.left, at.top, at.right, at.bottom],
                inside: (inside.x, inside.y),
            }
        })
        .collect()
}

fn mine_alone(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: a question about a number.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process == std::process::id()
}
/// A message for one of this process's windows, as Windows posts one. False where the window is gone, or not ours.
pub fn post(window: isize, message: u32, w: usize, l: isize) -> bool {
    let window = HWND(window as *mut _);
    // SAFETY: numbers, to a window of this process alone.
    mine_alone(window)
        && unsafe { PostMessageW(Some(window), message, WPARAM(w), LPARAM(l)) }.is_ok()
}
/// The window of `window`'s thread that has its keyboard, or else the one that is active there.
pub fn keyboard(window: isize) -> Option<isize> {
    let mut found = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Windows looks the number up and writes one structure of this frame.
    unsafe {
        let thread = GetWindowThreadProcessId(HWND(window as *mut _), None);
        GetGUIThreadInfo(thread, &mut found).ok()?;
    }
    [found.hwndFocus, found.hwndActive]
        .into_iter()
        .find(|each| !each.is_invalid())
        .map(|each| each.0 as isize)
}
/// Tells `window` that it came to a screen of the scale it has: it lays everything out anew, and lets go of the words it
/// remembers laid out.
pub fn laid_out_anew(window: isize) -> bool {
    let mut at = Default::default();
    // SAFETY: questions about a number; one rectangle of this frame is written.
    let dots = unsafe {
        let window = HWND(window as *mut _);
        let _ = GetWindowRect(window, &mut at);
        GetDpiForWindow(window) as usize
    };
    // `send` returns once the window has read the rectangle.
    send(
        window,
        WM_DPICHANGED,
        dots << 16 | dots,
        &raw const at as isize,
    )
}
/// The same, handled before this returns; at most ten seconds.
pub fn send(window: isize, message: u32, w: usize, l: isize) -> bool {
    let window = HWND(window as *mut _);
    // SAFETY: as `post`.
    mine_alone(window)
        && unsafe {
            SendMessageTimeoutW(
                window,
                message,
                WPARAM(w),
                LPARAM(l),
                SMTO_ABORTIFHUNG,
                10_000,
                None,
            )
        }
        .0 != 0
}

/// What Windows charges this process alone for (its private bytes), and the most of it that was in memory at once.
pub fn private_bytes() -> (u64, u64) {
    let mut found = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: this process's pseudo handle, and a structure of the size said that begins as the smaller one does.
    unsafe {
        GetProcessMemoryInfo(
            crate::win::CURRENT_PROCESS,
            (&raw mut found).cast::<PROCESS_MEMORY_COUNTERS>(),
            found.cb,
        )
    }
    .expect("this process's memory");
    (found.PrivateUsage as u64, found.PeakWorkingSetSize as u64)
}
