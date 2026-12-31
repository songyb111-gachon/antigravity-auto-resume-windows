use windows::Win32::Foundation::LPARAM;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;

use super::*;

/// A request as it arrives: the mark, the length it says, and its bytes.
fn arrived(mark: usize, length: u32, bytes: &[u8]) -> Option<Request> {
    let copy = COPYDATASTRUCT {
        dwData: mark,
        cbData: length,
        lpData: if bytes.is_empty() {
            std::ptr::null_mut()
        } else {
            bytes.as_ptr().cast_mut().cast()
        },
    };
    // SAFETY: a structure and bytes of this frame, as long as they are read.
    unsafe { received(LPARAM((&raw const copy) as isize)) }
}

fn text(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn taken(asked: &str) -> Option<Request> {
    let bytes = text(asked);
    arrived(OPEN_REQUEST_MARK, bytes.len() as u32, &bytes)
}

#[test]
fn a_request_is_read_as_every_program_of_ours_writes_it() {
    for (page, row) in [
        (None, None),
        (Some("history"), None),
        (Some("pending"), Some("edit:3")),
    ] {
        let asked = Request {
            page: page.map(str::to_owned),
            row: row.map(str::to_owned),
        };
        assert_eq!(taken(&handover::request_text(page, row)), Some(asked));
    }
}

#[test]
fn another_programs_message_and_a_damaged_one_are_nobodys_request() {
    let bytes = text("history");
    let length = bytes.len() as u32;
    assert_eq!(arrived(OPEN_REQUEST_MARK + 1, length, &bytes), None);
    assert_eq!(
        arrived(OPEN_REQUEST_MARK, length - 1, &bytes),
        None,
        "half a letter"
    );
    assert_eq!(
        arrived(OPEN_REQUEST_MARK, length, &[]),
        None,
        "no text where one is said to be"
    );
    let long = text(&"p".repeat(LONGEST / 2 + 1));
    assert_eq!(arrived(OPEN_REQUEST_MARK, long.len() as u32, &long), None);
    assert_eq!(
        arrived(OPEN_REQUEST_MARK, 2, &[0x00, 0xD8]),
        None,
        "half a character"
    );
    // SAFETY: nothing is read of no structure.
    assert_eq!(unsafe { received(LPARAM(0)) }, None);
}

#[test]
fn a_window_stands_only_behind_one_it_is_still_seen_behind() {
    let good = Front {
        ours: false,
        visible: true,
        minimised: false,
        topmost: false,
        class: "Notepad",
    };
    assert!(stands_before(good));
    for bad in [
        Front { ours: true, ..good },
        Front {
            visible: false,
            ..good
        },
        Front {
            minimised: true,
            ..good
        },
        Front {
            topmost: true,
            ..good
        },
        Front {
            class: "Progman",
            ..good
        },
        Front {
            class: "WorkerW",
            ..good
        },
        Front {
            class: "Shell_TrayWnd",
            ..good
        },
        Front {
            class: "Shell_SecondaryTrayWnd",
            ..good
        },
    ] {
        assert!(!stands_before(bad), "{bad:?}");
    }
}

#[test]
fn nothing_is_held_off_the_screen_that_is_no_window() {
    assert!(!held_off(0));
    assert_eq!(shown_from("C:\\no such folder", "nobody.exe"), None);
}

/// NotOpenedTwiceSourceTests: another process, and that very file however its path is written.
#[test]
fn only_that_very_program_in_another_process_is_running_already() {
    let own = std::process::id();
    let file = std::env::current_exe().unwrap();
    let file = file.to_str().unwrap();
    let wanted = handover::spelled(file);
    let slashes = file.to_uppercase().replace('\\', "/");
    let runs = |named: &[(u32, Option<&str>)]| {
        let named = named
            .iter()
            .map(|(process, path)| (*process, path.map(str::to_owned)));
        another_runs(&wanted, named)
    };
    let elsewhere = r"C:\elsewhere\CodexAutoResumeSettings.exe";
    assert!(!runs(&[]));
    assert!(!runs(&[(own, Some(file)), (own, Some(&slashes))]));
    assert!(!runs(&[(own + 1, Some(elsewhere)), (own + 2, None)]));
    assert!(runs(&[(own, Some(file)), (own + 1, Some(&slashes))]));
}
