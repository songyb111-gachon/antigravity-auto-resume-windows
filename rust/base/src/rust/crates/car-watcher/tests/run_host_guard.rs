//! Seat guardfix (REVIEW-gate2 NOTE 1): the command line's `run` handed to the home's host starts it through
//! car-platform's detached start, so the Rust lane's launch guard (`CAR_NO_REAL_LAUNCH`) keeps it from a test: refused,
//! recorded, and the run goes on in its own process (`run_through_host` answers None). One test in a file of its own:
//! the variable is this process's.
//!
//! Starts nothing even with the guard broken: the planted host is an empty file, which Windows refuses to start (the
//! record is what tells the two apart).

#[test]
fn a_run_handed_to_the_host_is_refused_and_recorded_under_the_launch_guard() {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-guardfix-runhost-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let home = folder.join("home");
    let host = car_platform::startup::host_program(&home);
    std::fs::create_dir_all(host.parent().unwrap()).unwrap();
    std::fs::write(&host, b"").unwrap();
    let record = folder.join("launches.txt");
    // SAFETY: this file's one test, before anything else runs.
    unsafe {
        std::env::set_var(car_config::names::ENV_CAR_NO_REAL_ENGINE, "1");
        std::env::set_var(car_platform::realworld::NO_REAL_LAUNCH, &record);
    }
    let home_text = home.to_string_lossy().into_owned();
    let state = home.join("state").to_string_lossy().into_owned();
    let log = home.join("logs").join("watcher.log");
    let ran = car_watcher::cliengine::run_through_host(
        &home_text,
        &state,
        &log.to_string_lossy(),
        &folder.join("codex").to_string_lossy(),
        false,
    );
    let said = std::fs::read_to_string(&record).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(ran, None, "the run goes on in its own process");
    assert_eq!(
        said,
        format!(
            "start\t{}\n",
            car_platform::cmdline::list2cmdline(&car_platform::startup::host_argv(&home_text))
        )
    );
}
