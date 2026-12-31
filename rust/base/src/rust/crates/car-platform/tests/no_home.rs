//! portfixc: where `Path.home()` has no answer (USERPROFILE and HOMEPATH both unset) every name win/sync.py makes, the home
//! lock's folder (`LOCALAPPDATA` unset too) and the Start menu folder (`APPDATA` unset too) raise RuntimeError("Could not
//! determine home directory."), outside any `except AdapterError` of a caller, as the reference does. Held in a child of
//! this test binary whose environment is made here, so no other test of the process sees a variable missing; nothing of
//! the real installation, the registry or any kernel object is touched (the raise comes before the first call).

use std::os::windows::process::CommandExt;

use car_machine::caught::{catch, raised};
use car_platform::{names, paths, shortcut, sync};

const CHILD: &str = "CAR_PLATFORM_NO_HOME_CHILD";
const TEST: &str = "without_a_profile_the_home_dependent_names_raise_runtime_error";

fn raises(body: impl FnOnce() + std::panic::UnwindSafe) -> bool {
    match catch(body) {
        Ok(()) => false,
        Err(payload) => {
            let found = raised(&*payload).expect("a Raised, not a panic of the port's own");
            assert_eq!(found.class, "RuntimeError");
            assert_eq!(found.message, "Could not determine home directory.");
            true
        }
    }
}

type Call = (&'static str, Box<dyn FnOnce() + std::panic::UnwindSafe>);

/// Every call that reads `Path.home()` in the reference, answered as it answers.
fn every_call(expect_raise: bool) {
    let scratch = std::env::temp_dir().join("car-platform-no-home-test");
    let state = scratch.to_string_lossy().into_owned();
    let calls: Vec<Call> = vec![
        (
            "Mutex",
            Box::new({
                let state = state.clone();
                move || {
                    let _ = sync::Mutex::new(&state, 0.0);
                }
            }),
        ),
        (
            "StopEvent",
            Box::new({
                let state = state.clone();
                move || {
                    let _ = sync::StopEvent::new(&state);
                }
            }),
        ),
        (
            "WakeEvent",
            Box::new({
                let state = state.clone();
                move || {
                    let _ = sync::WakeEvent::new(&state);
                }
            }),
        ),
        (
            "DemoEvent",
            Box::new({
                let state = state.clone();
                move || {
                    let _ = sync::DemoEvent::new(&state);
                }
            }),
        ),
        (
            "watcher_names",
            Box::new({
                let state = state.clone();
                move || {
                    let _ = names::watcher_names(&state);
                }
            }),
        ),
        (
            "lock_root",
            Box::new(|| {
                let _ = names::lock_root(None);
            }),
        ),
        (
            "start_menu_dir",
            Box::new(|| {
                let _ = shortcut::start_menu_dir();
            }),
        ),
        (
            "path_home",
            Box::new(|| {
                let _ = paths::path_home();
            }),
        ),
        (
            "path_home_identity",
            Box::new(|| {
                let _ = paths::path_home_identity();
            }),
        ),
    ];
    for (name, call) in calls {
        assert_eq!(
            raises(call),
            expect_raise,
            "{name}: raised or not as the reference does"
        );
    }
    assert_eq!(paths::home_text().is_none(), expect_raise);
}

#[test]
fn without_a_profile_the_home_dependent_names_raise_runtime_error() {
    match std::env::var(CHILD).as_deref() {
        Ok("none") => {
            every_call(true);
            return;
        }
        Ok("only-profile") => {
            assert!(names::lock_root(None).is_none(), "missing LOCALAPPDATA");
            return;
        }
        Ok("profile") => {
            every_call(false);
            return;
        }
        _ => {}
    }
    for (mode, strip_profile) in [("none", true), ("profile", false), ("only-profile", false)] {
        let mut command =
            std::process::Command::new(std::env::current_exe().expect("this test binary"));
        command
            .args(["--exact", TEST, "--test-threads=1", "--quiet"])
            .env(CHILD, mode)
            .creation_flags(car_platform::spawn::CREATE_NO_WINDOW);
        for name in [
            "USERPROFILE",
            "HOMEPATH",
            "HOMEDRIVE",
            "LOCALAPPDATA",
            "APPDATA",
        ] {
            command.env_remove(name);
        }
        if !strip_profile {
            command
                .env("USERPROFILE", std::env::temp_dir())
                .env("LOCALAPPDATA", std::env::temp_dir());
        }
        if mode == "only-profile" {
            command.env_remove("LOCALAPPDATA");
        }
        let done = command.output().expect("the child runs");
        assert!(
            done.status.success(),
            "{mode}: {}\n{}",
            String::from_utf8_lossy(&done.stdout),
            String::from_utf8_lossy(&done.stderr)
        );
    }
}
