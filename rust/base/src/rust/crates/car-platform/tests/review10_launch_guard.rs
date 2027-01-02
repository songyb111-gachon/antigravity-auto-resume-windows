//! Seat review10 (REVIEW-gate2 finding on seat coreport2's launch guard): `CAR_NO_REAL_LAUNCH` is said by the lane
//! (tests/rustdiff/shim.py at coreharness: "no window or program of ours started where the core reaches them - the
//! test's patches of ... subprocess are Python's") to keep every program of ours from starting, but car-platform's
//! guard sat in `SystemStarter::start_inheriting_nothing` and `handover::hand_over` only. The core's other starters of a
//! program of ours - `start_detached` (car-control SystemHost::launch: `start-watcher`, the Dashboard's Start, setup's
//! watcher start; car-bin's Dashboard after setup) and the start car-surface SystemLaunch makes (a card's link through
//! explorer.exe) - started their program with the guard set. This test FAILED while that was so.
//!
//! Seat guardfix: SystemLaunch now starts through `SystemStarter::launch` (guarded), and the third half below asks that
//! starter where review10 asked `start`. The helpers' start (`start_listed` since seat spawnfix2; guardfix's `start`
//! at Integration 16) stays unguarded on purpose: it is the start of the helpers a caller holds the streams of - the
//! MCP and hook launchers' relay of the core (which the tag test test_no_console_windows pins as
//! `SystemStarter.start_listed(`, and test_hook_launcher runs on the Rust lane with the guard set), the setup's
//! installer, car-legacy's start, the install test's double - and the last half holds that it still starts and records
//! nothing.
//!
//! Safe by construction: the program is this PC's cmd.exe with CREATE_NO_WINDOW, and all it can do is leave an empty
//! file in this test's own scratch folder, as tests/realworld_guard.rs's launch half does.

use car_platform::realworld::NO_REAL_LAUNCH;
use car_platform::spawn::{Spawn, SystemStarter};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn marker_command(marker: &std::path::Path) -> Vec<String> {
    let comspec =
        std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into());
    // Plain words (no quote for list2cmdline to escape): the quoted form realworld_guard.rs used leaves no file even
    // unguarded (tests/review10_marker_check.rs).
    vec![
        comspec,
        "/c".to_owned(),
        "type".to_owned(),
        "nul".to_owned(),
        ">".to_owned(),
        marker.display().to_string(),
    ]
}

#[test]
fn every_start_of_the_core_is_refused_where_the_launch_guard_is_set() {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-review10-launch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let record = folder.join("launches.txt");
    // SAFETY: this file's one test, before anything else runs.
    unsafe {
        std::env::set_var(car_brand::names::ENV_CAR_NO_REAL_ENGINE, "1");
        std::env::set_var(car_platform::powerdown::NO_POWER_ACTION, "1");
        std::env::set_var(NO_REAL_LAUNCH, &record);
    }
    let mut ran = Vec::new();

    // The guarded starter: refused and recorded (coreport2's own case, the control).
    let guarded = folder.join("inheriting_nothing.txt");
    let _ = SystemStarter.start_inheriting_nothing(
        &Spawn::new(marker_command(&guarded)).with_flags(CREATE_NO_WINDOW),
        false,
    );

    // start_detached: car-control SystemHost::launch (start-watcher, the Dashboard's Start), car-bin lib.rs's Dashboard.
    let detached = folder.join("detached.txt");
    let refused = match SystemStarter.start_detached(
        &Spawn::new(marker_command(&detached)).with_flags(CREATE_NO_WINDOW),
        false,
    ) {
        Ok(mut child) => {
            let _ = child.wait();
            None
        }
        Err(error) => Some(error.to_string()),
    };

    // launch: car-surface SystemLaunch (a card's link handed to explorer.exe).
    let plain = folder.join("launch.txt");
    if let Ok(mut child) =
        SystemStarter.launch(&Spawn::new(marker_command(&plain)).with_flags(CREATE_NO_WINDOW))
    {
        let _ = child.wait();
    }

    std::thread::sleep(std::time::Duration::from_millis(500));
    for (name, marker) in [
        ("start_inheriting_nothing", &guarded),
        ("start_detached", &detached),
        ("launch", &plain),
    ] {
        if marker.exists() {
            ran.push(name);
        }
    }
    let recorded = std::fs::read_to_string(&record).unwrap_or_default();
    // One `start` line for each refusal, in the order asked.
    let expected: Vec<String> = [&guarded, &detached, &plain]
        .iter()
        .map(|marker| {
            format!(
                "start\t{}",
                car_platform::cmdline::list2cmdline(&marker_command(marker))
            )
        })
        .collect();

    // A helper's start is not guarded: the relays of the core (the MCP and hook launchers) must start on the lane.
    let helper = folder.join("helper.txt");
    let helped = SystemStarter
        .start_listed(&Spawn::new(marker_command(&helper)).with_flags(CREATE_NO_WINDOW))
        .map(|mut child| child.wait().map(|status| status.code()));
    let helper_ran = helper.exists();
    let after = std::fs::read_to_string(&record).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&folder);
    assert!(
        ran.is_empty(),
        "started with CAR_NO_REAL_LAUNCH set: {ran:?}; the guard recorded only:\n{recorded}"
    );
    assert_eq!(
        recorded.lines().collect::<Vec<_>>(),
        expected,
        "what the guard recorded"
    );
    assert_eq!(
        refused.as_deref(),
        Some(
            "the program could not be started: refused: CAR_NO_REAL_LAUNCH is set, so no program of ours is \
             started here"
        ),
        "a refused detached start answers the refusal"
    );
    assert!(
        matches!(helped, Ok(Ok(Some(0)))) && helper_ran,
        "a helper's start was refused under the launch guard: {helped:?}"
    );
    assert_eq!(after, recorded, "a helper's start was recorded as a launch");
}
