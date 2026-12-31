//! Seat R2's properties of the owned Windows resources (RUSTIFY-DESIGN 3.3, "car-platform (R2)"): the process's
//! handle count is the same after 10,000 calls of each wrapper as before them, on the success and the error paths.
//!
//! Every call here is read-only or on objects of this test's own (an unnamed or test-named event and mutex, the test's
//! own process and files, a pipe name nobody serves). One test, so no other test of this binary opens or closes a
//! handle while the count is read; each call is made 100 times first, so whatever Windows opens once per process (a
//! cache, a loaded library's own handles) is open before the count is taken.

use std::path::PathBuf;

use car_platform::win::{self, Handle};
use car_platform::{acl, cmdline, files, homelock, ipc_pipe, kernel, links, powerdown, sync};

const CALLS: usize = 10_000;
/// A Toolhelp snapshot of every process takes milliseconds; its wrappers run this many times.
const SNAPSHOT_CALLS: usize = 1_000;

fn scratch() -> PathBuf {
    let folder = std::env::temp_dir().join(format!("car-platform-handles-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn same_count_after(name: &str, calls: usize, mut call: impl FnMut()) {
    for _ in 0..100 {
        call();
    }
    let before = win::handle_count().expect("the handle count");
    for _ in 0..calls {
        call();
    }
    let after = win::handle_count().expect("the handle count");
    assert_eq!(
        after, before,
        "{name}: {calls} calls changed the handle count"
    );
}

#[test]
fn the_handle_count_is_the_same_after_ten_thousand_calls_of_each_wrapper() {
    let folder = scratch();
    let file = folder.join("file.txt");
    std::fs::write(&file, b"x").unwrap();
    let missing = folder.join("missing").join("nothing.txt");
    let own = std::process::id();
    let home = folder.to_string_lossy().into_owned();
    let tag = format!("car-platform-handles-{own}");

    // Under the Rust lane's process guard (CAR_NO_REAL_PROCESSES) the process wrappers read the stand-in list, which
    // does not name this process: they answer as for a process that cannot be read, and still open no handle.
    let processes_real = car_platform::realworld::stand_in_processes().is_none();
    same_count_after("process_identity", CALLS, || {
        assert_eq!(kernel::process_identity(own).is_ok(), processes_real);
    });
    same_count_after("process_identity (error)", CALLS, || {
        assert!(kernel::process_identity(0).is_err());
    });
    same_count_after("process_image", CALLS, || {
        assert_eq!(kernel::process_image(own).is_some(), processes_real);
    });
    same_count_after("process_context", CALLS, || {
        let _ = kernel::process_context();
    });
    same_count_after("user_sid", CALLS, || {
        assert!(kernel::user_sid().is_some());
    });
    same_count_after("processes_named", SNAPSHOT_CALLS, || {
        let _ = kernel::processes_named(&["car-platform-no-such.exe"], &[]);
    });
    same_count_after("host_app", SNAPSHOT_CALLS, || {
        let _ = kernel::host_app(None, None);
    });
    // A named object: an unnamed one has no security descriptor to read.
    let event_name: Vec<u16> = format!("{tag}-event").encode_utf16().chain([0]).collect();
    same_count_after("owner and label of an event", CALLS, || {
        let (made, _) = win::create_event(true, false, Some(&event_name));
        let event = Handle::new(made.unwrap()).unwrap();
        assert!(kernel::owner_sid(event.raw()).is_some());
        assert!(kernel::integrity_rid(event.raw()).is_ok());
    });
    same_count_after("a named mutex taken and given", CALLS, || {
        let mut mutex = sync::Mutex::for_home(&home, &tag, 1.0);
        mutex.enter().unwrap();
        mutex.exit();
    });
    same_count_after("a named mutex busy (error)", CALLS / 10, || {
        let mut first = sync::Mutex::for_home(&home, "busy", 0.0);
        first.enter().unwrap();
        let taken = std::thread::scope(|scope| {
            scope
                .spawn(|| sync::Mutex::for_home(&home, "busy", 0.0).enter())
                .join()
                .unwrap()
        });
        assert!(taken.is_err());
        first.exit();
    });
    same_count_after("stop, wake and demo events", CALLS, || {
        let mut stop = sync::StopEvent::for_home(&home, &tag);
        stop.enter().unwrap();
        assert!(stop.signal());
        assert!(stop.wait(0.0));
        let mut wake = sync::WakeEvent::for_home(&home, &tag);
        wake.enter().unwrap();
        let mut demo = sync::DemoEvent::for_home(&home, &tag);
        demo.enter().unwrap();
        assert!(!demo.taken());
    });
    same_count_after("a signal nobody holds (error)", CALLS, || {
        assert!(!sync::StopEvent::for_home(&home, "nobody").signal());
    });
    same_count_after("a kept mutex", CALLS, || {
        let kept = sync::KeptMutex::new(&format!("{tag}-kept"));
        assert_eq!(kept.take(), Ok(false));
        kept.give();
    });
    same_count_after("file_identity", CALLS, || {
        assert!(files::file_identity(&file).is_some());
    });
    same_count_after("file_identity (error)", CALLS, || {
        assert!(files::file_identity(&missing).is_none());
    });
    same_count_after("folder_identity", CALLS, || {
        assert!(homelock::folder_identity(&folder).is_some());
    });
    same_count_after("install_in_progress", CALLS, || {
        let _ = homelock::install_in_progress();
    });
    same_count_after("reparse_tag", CALLS, || {
        assert!(links::reparse_tag(&file).is_none());
    });
    same_count_after("parse_command", CALLS, || {
        assert_eq!(cmdline::parse_command(r#"a "b c" d"#).len(), 3);
    });
    same_count_after("described_entries", CALLS, || {
        assert!(acl::described_entries("D:P(A;OICI;FA;;;SY)").is_some());
    });
    same_count_after("allowed_entries", CALLS, || {
        assert!(acl::allowed_entries(&folder).is_some());
    });
    same_count_after("holds_shutdown_privilege", CALLS, || {
        let _ = powerdown::holds_shutdown_privilege();
    });
    same_count_after("a pipe nobody serves (error)", CALLS, || {
        let name = format!(r"\\.\pipe\{tag}-nobody");
        assert!(ipc_pipe::open(&name).is_err());
        assert!(!ipc_pipe::look(&name, 0).exists);
    });
    same_count_after("server_trusted", CALLS, || {
        assert!(ipc_pipe::server_trusted(Some(own)));
    });
    let _ = std::fs::remove_dir_all(&folder);
}
