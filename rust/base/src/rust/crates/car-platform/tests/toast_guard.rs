//! The Rust lane's toast guard (seat corefix): where `CAR_NO_REAL_TOAST` is set, `pwsh::run` never starts a toast
//! script, and each refusal is one line of the file the variable names (tests/rustdiff/shim.py hands each to
//! tests/no_real_toast.py, which fails the test that reached it). Any other script runs as before. One test in a file
//! of its own: the variable is this process's.

use std::cell::RefCell;
use std::time::Duration;

use car_platform::pwsh::{self, NO_REAL_TOAST, RunError, TOAST_MARK};
use car_platform::spawn::{Spawn, SpawnError, Starter};

/// A starter that starts nothing and records what it was asked to start.
#[derive(Default)]
struct Recording(RefCell<Vec<Vec<String>>>);

impl Starter for Recording {
    fn run(&self, spawn: &Spawn, _timeout: Duration) -> Result<i32, SpawnError> {
        self.0.borrow_mut().push(spawn.argv().to_vec());
        Ok(0)
    }
}

#[test]
fn a_toast_script_is_refused_and_recorded_and_any_other_script_runs() {
    let toast =
        format!("$x = [Windows.UI.Notifications.ToastNotificationManager]::{TOAST_MARK}('id')");
    let other = "Write-Output 1";
    let record =
        std::env::temp_dir().join(format!("car-corefix-toasts-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&record);
    let starter = Recording::default();
    let wait = Duration::from_secs(1);
    // Without the variable both reach the starter (nothing is started: the stand-in records).
    if pwsh::executable().is_some() {
        assert_eq!(pwsh::run(&starter, &toast, &[], wait).ok(), Some(0));
        assert_eq!(pwsh::run(&starter, other, &[], wait).ok(), Some(0));
        assert_eq!(starter.0.borrow().len(), 2);
    }
    let before = starter.0.borrow().len();
    // SAFETY: this file's one test; nothing else reads the environment while it runs.
    unsafe { std::env::set_var(NO_REAL_TOAST, &record) };
    for _ in 0..2 {
        match pwsh::run(&starter, &toast, &[], wait) {
            Err(RunError::PowerShell(error)) => assert_eq!(error.0, "a real toast is refused here"),
            other => panic!("a toast ran under the guard: {other:?}"),
        }
    }
    assert_eq!(
        starter.0.borrow().len(),
        before,
        "the toast reached the starter"
    );
    assert_eq!(
        std::fs::read_to_string(&record).expect("the record"),
        "toast\ntoast\n"
    );
    if pwsh::executable().is_some() {
        assert_eq!(pwsh::run(&starter, other, &[], wait).ok(), Some(0));
        assert_eq!(starter.0.borrow().len(), before + 1);
    }
    // A variable that names no absolute file refuses all the same, recording nothing.
    // SAFETY: as above.
    unsafe { std::env::set_var(NO_REAL_TOAST, "1") };
    assert!(pwsh::run(&starter, &toast, &[], wait).is_err());
    assert_eq!(std::fs::read_to_string(&record).unwrap().lines().count(), 2);
    let _ = std::fs::remove_file(&record);
}
