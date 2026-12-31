//! The Rust lane's power and launch guards (seat coreport2): where `CAR_NO_REAL_POWER` / `CAR_NO_REAL_LAUNCH` name a
//! file, `powerdown::act`, `handover::hand_over` and `SystemStarter::start_inheriting_nothing` do nothing and append
//! one line each to it. One test in a file of its own: the variables are this process's.
//!
//! The program the launch half asks for is cmd.exe told, in plain words, to leave an empty file: unguarded it leaves
//! one (seat guardfix, REVIEW-gate2 FIX 2 - the quoted `"type nul > \"...\""` it used before never left its file,
//! guard or no guard, so "the program ran under the guard" could not fail), and the file is looked for before anything
//! else is asserted, so a dropped guard fails on it first.
//!
//! The power half never relies on its own guard alone: `CAR_NO_POWER_ACTION` is set and `refuse_power_actions()` called
//! first, so even a broken `CAR_NO_REAL_POWER` cannot sleep or shut down this PC; what is held is that the action is
//! refused before anything else and recorded.

use car_platform::realworld::{NO_REAL_LAUNCH, NO_REAL_POWER};
use car_platform::spawn::{Spawn, SystemStarter};

#[test]
fn a_power_action_and_a_window_are_refused_and_recorded() {
    let folder = std::env::temp_dir().join(format!("car-coreport2-guard-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let power = folder.join("power.txt");
    let launch = folder.join("launch.txt");
    // SAFETY: this file's one test, before anything else runs; nothing else reads the environment meanwhile.
    unsafe {
        std::env::set_var(car_platform::powerdown::NO_POWER_ACTION, "1");
        std::env::set_var(NO_REAL_POWER, &power);
        std::env::set_var(NO_REAL_LAUNCH, &launch);
    }
    car_platform::powerdown::refuse_power_actions();
    for action in ["sleep", "shut_down", "hibernate"] {
        assert!(!car_platform::powerdown::act(action), "{action}");
    }
    assert_eq!(
        std::fs::read_to_string(&power).unwrap(),
        "power\tsleep\npower\tshut_down\npower\thibernate\n"
    );

    // A window of ours: a program that would leave a file behind is not started; the start answers pid 0.
    let marker = folder.join("started.txt");
    let comspec =
        std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into());
    // Plain words, no quote for list2cmdline to escape: the scratch path has no space.
    let argv = vec![
        comspec.clone(),
        "/c".to_owned(),
        "type".to_owned(),
        "nul".to_owned(),
        ">".to_owned(),
        marker.display().to_string(),
    ];
    let started = SystemStarter.start_inheriting_nothing(&Spawn::new(argv.clone()), false);
    let handed = car_platform::handover::hand_over(
        r"C:\scratch\CodexAutoResumeSettings.exe",
        Some("pending"),
        None,
    );
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(!marker.exists(), "the program ran under the guard");
    assert_eq!(started.ok(), Some(0));
    assert!(!handed);
    let said = std::fs::read_to_string(&launch).unwrap();
    assert_eq!(
        said,
        format!(
            "start\t{}\nhand_over\tC:\\scratch\\CodexAutoResumeSettings.exe\tpending\t\n",
            car_platform::cmdline::list2cmdline(&argv)
        )
    );

    // A variable that names no absolute file refuses all the same, recording nothing.
    // SAFETY: as above.
    unsafe { std::env::set_var(NO_REAL_LAUNCH, "1") };
    let again = SystemStarter
        .start_inheriting_nothing(&Spawn::new(argv), false)
        .ok();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(!marker.exists(), "the program ran under the guard");
    assert_eq!(again, Some(0));
    assert_eq!(std::fs::read_to_string(&launch).unwrap(), said);
    let _ = std::fs::remove_dir_all(&folder);
}
