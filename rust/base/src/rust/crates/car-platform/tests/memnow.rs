//! Seat memnow: the private bytes the running watcher holds now, read from its process by the id and the start its
//! heartbeat recorded (`kernel::private_bytes_of`, behind `watcher_private_bytes`'s lane guard).
//!
//! The child is this test binary again, holding a known number of megabytes (`CAR_MEMNOW_CHILD_MIB`): the one test that
//! is no test unless that variable is set. It starts with no window and is ended by the test that started it.

use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use car_platform::ownprocess::{private_bytes_of, watcher_private_bytes};

const CHILD_MIB: &str = "CAR_MEMNOW_CHILD_MIB";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MIB: u64 = 1024 * 1024;

/// The child's side: hold `CAR_MEMNOW_CHILD_MIB` megabytes of touched memory, say so, and wait until the parent ends it.
#[test]
fn child_holds_memory() {
    let Ok(text) = std::env::var(CHILD_MIB) else {
        return;
    };
    let mib: usize = text.parse().unwrap();
    let mut held = vec![0u8; mib * 1024 * 1024];
    for at in (0..held.len()).step_by(4096) {
        held[at] = 1;
    }
    println!("ready {}", held.iter().step_by(4096).count());
    let mut rest = String::new();
    let _ = std::io::stdin().read_line(&mut rest);
}

fn own_name() -> String {
    std::env::current_exe()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
}

/// A child of this binary holding `mib` megabytes, once it says it does.
fn child(mib: u64) -> (Child, f64) {
    let started = now();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "child_holds_memory",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_MIB, mib.to_string())
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert!(
            lines.read_line(&mut line).unwrap() > 0,
            "the child ended before it held its memory"
        );
        // libtest has written "test child_holds_memory ... " without a newline before the test's own line
        if line.contains("ready ") {
            break;
        }
    }
    // the pipe stays open: the child is ended by `kill`, never by its stdout closing under it
    std::mem::forget(lines);
    (child, started)
}

#[test]
fn a_real_child_of_known_size_is_read() {
    let (mut child, started) = child(64);
    let read = private_bytes_of(child.id(), started + 0.5, &[&own_name()]);
    let _ = child.kill();
    let _ = child.wait();
    let bytes = read.expect("a running child of ours, created just before its start, is read");
    assert!(
        bytes >= 64 * MIB,
        "{bytes} is less than the 64 MiB it holds"
    );
    assert!(
        bytes < 64 * MIB + 48 * MIB,
        "{bytes} is far more than the 64 MiB it holds"
    );
}

#[test]
fn the_image_is_matched_by_file_name_in_any_case() {
    let (mut child, started) = child(1);
    let upper = own_name().to_uppercase();
    let same = private_bytes_of(child.id(), started + 0.5, &[&upper]);
    let other = private_bytes_of(child.id(), started + 0.5, &["notepad.exe", "pythonw.exe"]);
    let none = private_bytes_of(child.id(), started + 0.5, &[]);
    let _ = child.kill();
    let _ = child.wait();
    assert!(same.is_some());
    assert_eq!(other, None, "another program's name is not the watcher");
    assert_eq!(none, None);
}

#[test]
fn a_reused_pid_is_another_process_and_gives_no_value() {
    let (mut child, started) = child(1);
    let id = child.id();
    // the heartbeat says the watcher of this id started an hour after, or ten minutes before, this process was created
    let after = private_bytes_of(id, started + 3600.0, &[&own_name()]);
    let before = private_bytes_of(id, started - 600.0, &[&own_name()]);
    let at_start = private_bytes_of(id, started + 0.5, &[&own_name()]);
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(after, None, "created an hour before the recorded start");
    assert_eq!(before, None, "created ten minutes after the recorded start");
    assert!(at_start.is_some());
}

#[test]
fn a_missing_process_gives_none() {
    let (mut child, started) = child(1);
    let id = child.id();
    // ended, its handle still held here: the exit time says so
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(private_bytes_of(id, started + 0.5, &[&own_name()]), None);
    drop(child);
    // an id nothing has any more, and ids no process can have
    assert_eq!(private_bytes_of(id, started + 0.5, &[&own_name()]), None);
    assert_eq!(private_bytes_of(0, started, &[&own_name()]), None);
    assert_eq!(
        private_bytes_of(u32::MAX - 3, started, &[&own_name()]),
        None
    );
    assert_eq!(private_bytes_of(id, f64::NAN, &[&own_name()]), None);
}

#[test]
fn the_lane_guard_reads_nothing_of_this_pc() {
    let named = own_name();
    let read = watcher_private_bytes(std::process::id(), now(), &[&named]);
    if car_platform::realworld::stand_in_processes().is_some() {
        assert_eq!(
            read, None,
            "CAR_NO_REAL_PROCESSES: no process of this PC is read"
        );
    } else {
        assert!(read.is_some());
    }
}
