//! Windows that are shown, on a desktop of the test's own that is never on a screen: which of them is asked to come
//! forward, and how they are ordered. The other program is this one again, started for the purpose.
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::GENERIC_ALL;
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, HDESK, SetThreadDesktop,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GWLP_HWNDPARENT, SetWindowLongPtrW};
use windows::core::HSTRING;

use super::*;
use crate::spawn::{Child, Spawn, Stream, SystemStarter};
use crate::ui::r#loop::{Until, pump, rest};
use crate::ui::window::tests::{alone, made};
use crate::ui::window::{Kind, Show, Window};

const ROLE: &str = "CAR_PEER_ROLE";
const FOLDER: &str = "CAR_PEER_FOLDER";
const DESK: &str = "CAR_PEER_DESK";

/// Closed with the last thread and program that stand on it.
struct Desk(HDESK);
impl Desk {
    /// Makes it, or opens the one that is there, and moves this thread to it. The thread has no window yet.
    fn enter(name: &str) -> Desk {
        // SAFETY: the name outlives the call; the desktop is this value's own.
        unsafe {
            let desk = CreateDesktopW(
                &HSTRING::from(name),
                None,
                None,
                DESKTOP_CONTROL_FLAGS(0),
                GENERIC_ALL.0,
                None,
            )
            .unwrap();
            SetThreadDesktop(desk).unwrap();
            Desk(desk)
        }
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        // SAFETY: opened by `enter`.
        let _ = unsafe { CloseDesktop(self.0) };
    }
}

struct Other {
    child: Child,
    folder: PathBuf,
}
impl Other {
    fn start(name: &str, role: &str) -> Other {
        let folder = std::env::temp_dir().join(format!("{name}-{role}"));
        std::fs::create_dir(&folder).unwrap();
        let exe = std::env::current_exe().unwrap();
        let mut env: Vec<_> = std::env::vars_os().collect();
        env.extend([
            (ROLE.into(), role.into()),
            (FOLDER.into(), folder.as_os_str().to_owned()),
            (DESK.into(), name.into()),
        ]);
        let program = Spawn::new([
            exe.to_str().unwrap(),
            "--exact",
            "ui::peer::elsewhere::the_other_program",
        ])
        .with_env(env)
        .with_streams(Stream::Piped, Stream::Null, Stream::Null);
        let child = SystemStarter.start_listed(&program).unwrap();
        let other = Other { child, folder };
        let since = Instant::now();
        while !other.folder.join("ready").exists() {
            assert!(since.elapsed() < Duration::from_secs(60), "{role}");
            std::thread::sleep(Duration::from_millis(10));
        }
        other
    }
    /// What it was asked for so far.
    fn asked(&self) -> String {
        std::fs::read_to_string(self.folder.join("asked")).unwrap_or_default()
    }
}
impl Drop for Other {
    fn drop(&mut self) {
        // The end of its standard input ends it.
        drop(self.child.stdin.take());
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Not a test of its own: what [`Other`] starts.
#[test]
fn the_other_program() {
    let (Ok(role), Ok(folder), Ok(desk)) = (
        std::env::var(ROLE),
        std::env::var(FOLDER).map(PathBuf::from),
        std::env::var(DESK),
    ) else {
        return;
    };
    let _desk = Desk::enter(&desk);
    let _alone = alone();
    let (main, _book) = made(Kind::Main, false);
    let (owner, _book) = made(Kind::Main, false);
    let (takes, asked) = (role == "takes", folder.join("asked"));
    main.open_to_others(move |request| {
        let line = format!("{:?} {:?}\n", request.page, request.row);
        let before = std::fs::read_to_string(&asked).unwrap_or_default();
        std::fs::write(&asked, before + &line).unwrap();
        takes
    });
    if role == "owned" {
        let owner = owner.number();
        // SAFETY: both windows are this test's.
        unsafe { SetWindowLongPtrW(HWND(main.number() as *mut _), GWLP_HWNDPARENT, owner) };
    }
    let dialog = (role == "beside").then(|| {
        made(
            Kind::Dialog {
                owner: &owner,
                sizable: false,
                holds: false,
            },
            false,
        )
    });
    if let Some((dialog, _)) = &dialog {
        dialog.show(Show::Beside);
    } else if role != "hidden" {
        main.show(Show::Beside);
    }
    let over = Arc::new(AtomicBool::new(false));
    let told = over.clone();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut vec![]);
        told.store(true, Ordering::Release);
    });
    std::fs::write(folder.join("ready"), "").unwrap();
    while !over.load(Ordering::Acquire) {
        let _ = pump();
        rest(Until::Time(Duration::from_millis(20)));
    }
}

/// `body` on a thread of its own, on a desktop nobody sees.
fn elsewhere(body: impl FnOnce(&str) + Send + 'static) {
    let name = format!("car-peer-{}", crate::random::token_hex(8).unwrap());
    std::thread::spawn(move || {
        let _desk = Desk::enter(&name);
        let _alone = alone();
        body(&name)
    })
    .join()
    .unwrap()
}

/// StartHandsOverTests: who is asked, and what becomes of the start.
#[test]
#[ignore = "shows windows on a desktop of its own that is never on a screen: run it through gui_lock.sh"]
fn only_an_open_window_of_that_program_takes_the_start_on_its_page() {
    elsewhere(|desk| {
        let exe = std::env::current_exe().unwrap();
        let exe = exe.to_str().unwrap();
        // This program's own window, which is open too, is nobody's to ask.
        let (own, book) = made(Kind::Main, false);
        own.open_to_others(|_| true);
        own.show(Show::Beside);
        for (role, found, takes) in [
            ("takes", true, true),
            ("refuses", true, false),
            ("hidden", false, false),
            ("owned", false, false),
            ("beside", false, false),
        ] {
            let other = Other::start(desk, role);
            let process = other.child.id();
            let image = |of: u32| {
                [process, std::process::id()]
                    .contains(&of)
                    .then(|| exe.to_owned())
            };
            let of_the_other: Vec<_> = handover::windows_by(exe, &image)
                .into_iter()
                .filter(|(_, of)| *of == process)
                .collect();
            assert_eq!(of_the_other.len(), usize::from(found), "{role}");
            // One of another program is never asked.
            let foreign = |of: u32| (of == process).then(|| r"C:\elsewhere\x.exe".to_owned());
            assert!(!taken(exe, "history", &foreign), "{role}");
            assert_eq!(other.asked(), "", "{role}");
            for (page, row, line) in [
                (Some("history"), None, "Some(\"history\") None\n"),
                (None, None, "None None\n"),
                (
                    Some("pending"),
                    Some("message:1"),
                    "Some(\"pending\") Some(\"message:1\")\n",
                ),
            ] {
                let before = other.asked();
                let text = handover::request_text(page, row);
                assert_eq!(taken(exe, &text, &image), takes, "{role} {text}");
                let expected = if found { line } else { "" };
                assert_eq!(other.asked(), before + expected, "{role}");
            }
        }
        let _ = pump();
        let opened = |event: &_| matches!(event, crate::ui::window::Event::Open(_));
        assert!(!book.borrow().told.iter().any(opened), "asked itself");
    })
}

fn handle(window: &Window) -> HWND {
    HWND(window.number() as *mut _)
}
/// Whether `upper` stands above `lower`.
fn above(upper: HWND, lower: HWND) -> bool {
    let mut at = upper;
    // SAFETY: questions about windows that stand.
    while let Ok(next) = unsafe { GetWindow(at, GW_HWNDNEXT) } {
        if next == lower {
            return true;
        }
        at = next;
    }
    false
}
fn topmost(window: HWND) -> bool {
    // SAFETY: a question about a window that stands.
    unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}
fn active() -> HWND {
    // SAFETY: a question without a parameter.
    unsafe { GetActiveWindow() }
}

/// RaiseWithoutFocusTests, and a window the setup opened again (SettingsForm.ShowWithoutActivation, StandBehind).
#[test]
#[ignore = "shows windows on a desktop of its own that is never on a screen: run it through gui_lock.sh"]
fn a_window_is_ordered_without_taking_the_keyboard_or_staying_on_top() {
    elsewhere(|desk| {
        let (low, _a) = made(Kind::Main, false);
        let (high, _b) = made(Kind::Main, false);
        low.show(Show::Normal);
        high.show(Show::Normal);
        let (low_, high_) = (handle(&low), handle(&high));
        assert!(above(high_, low_) && active() == high_);
        raise(low_);
        assert!(above(low_, high_));
        assert!(!topmost(low_) && active() == high_);

        let (beside, _c) = made(Kind::Main, false);
        beside.show(Show::Beside);
        assert!(
            beside.visible() && active() == high_,
            "shown, not activated"
        );

        let other = Other::start(desk, "takes");
        let process = other.child.id();
        let image = |of: u32| (of == process).then(|| "x.exe".to_owned());
        let front = HWND(handover::windows_by("x.exe", &image)[0].0 as *mut _);
        let (after, _d) = made(Kind::Main, false);
        let after_ = handle(&after);
        let behind = || {
            // SAFETY: a question about a window that stands.
            let next = unsafe { GetWindow(front, GW_HWNDNEXT) };
            assert_eq!(next.unwrap(), after_, "directly behind");
            assert!(!topmost(after_) && active() == high_);
        };
        assert!(stand_behind(after_, front), "as it is made");
        behind();
        after.show(Show::Beside);
        assert!(stand_behind(after_, front), "and as it is shown");
        assert!(after.visible());
        behind();
        // Behind one of our own, or none, the order stays.
        assert!(!stand_behind(after_, low_) && !stand_behind(after_, HWND::default()));
        behind();
    })
}
