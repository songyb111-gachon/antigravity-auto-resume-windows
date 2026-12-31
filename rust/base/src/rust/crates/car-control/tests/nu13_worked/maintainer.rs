use super::*;

pub(super) fn maintainers_home(marker_free: bool) -> worked::Worked {
    let mut home = Home::new(&format!("v23w2-maintainer-{marker_free}"), &[]);
    let rows = [
        (
            1796760530.3316717,
            1796763224.8430412,
            1796763235.801012,
            1796766104.823228,
        ),
        (
            1796814668.6223447,
            1796821726.8884,
            1796821735.000894,
            1796822105.2235994,
        ),
    ];
    for (detected, claimed, resumed, outcome) in rows {
        let key = home.record(detected, "recovered", true, &[]);
        let client = if marker_free {
            car_machine::domain::ids::continuation_client_id(&key)
        } else {
            "5f0c3b1e-8a2d-4c6f-9e17-2b3a4c5d6e7f".to_owned()
        };
        rusqlite::Connection::open(home.state().join("state.sqlite"))
            .unwrap()
            .execute(
                "UPDATE interruptions SET detected_at = ?1, last_claim_at = ?2, submitted_at = ?2, resumed_at = ?3, \
                 outcome_at = ?4, recovery_turn_status = 'completed', last_error = 'progress_observed', \
                 uncertain = 1, home_key = '', recovery_client_id = ?5 WHERE interruption_id = ?6",
                (
                    detected,
                    claimed,
                    resumed,
                    outcome,
                    client.as_str(),
                    key.as_str(),
                ),
            )
            .unwrap();
    }
    let advanced = std::path::PathBuf::from(&home.control().paths.advanced_dir);
    std::fs::create_dir_all(&advanced).unwrap();
    std::fs::write(advanced.join(car_config::paths::OWNER_MARKER), b"ours").unwrap();
    let pair = |version: &str, word: &str| {
        vec![
            format!(
                "engine {version} is {word}: the engine checks pass. Delivery is still proven per interruption \
                 before anything is marked resumed."
            ),
            format!(
                "compatibility: acting {word}, found {word} (engine {version}; data cache, cache ok)"
            ),
        ]
    };
    let mut lines: Vec<(f64, String)> = Vec::new();
    // Six weeks of a watcher's lines before (10-20 to 12-08), none of them an engine line, as filler of the log's size.
    let first = kst("2026-10-20 05:59:00");
    for index in 0..5200 {
        lines.push((
            first + f64::from(index) * 900.0,
            "conversation 0a1b2c3d-0001-7000-8000-000000000001 is idle; nothing to recover yet (polled the Codex \
             state database, 0 waiting)"
                .to_owned(),
        ));
    }
    let mut say = |stamp: &str, texts: Vec<String>| {
        for text in texts {
            lines.push((kst(stamp), text));
        }
    };
    let start = |pid: u32| {
        vec![format!(
            "watcher started (pid {pid}, state C:\\Users\\ExampleUser\\.codex-auto-resume\\config)"
        )]
    };
    let doctor = |version: &str| {
        vec![format!(
            "(doctor, pid 9001) engine {version} is verified: the engine checks pass. Delivery is still proven per \
             interruption before anything is marked resumed."
        )]
    };
    for (when, pid) in [
        ("2026-12-08 20:55:42", 100),
        ("2026-12-08 22:47:57", 101),
        ("2026-12-09 00:51:33", 102),
    ] {
        say(when, start(pid));
    }
    say("2026-12-08 20:55:42", pair(CLI, "verified"));
    say("2026-12-08 20:56:19", pair(APP, "structurally_compatible"));
    say("2026-12-08 20:57:26", doctor(CLI));
    say("2026-12-08 20:57:27", doctor(APP));
    say("2026-12-08 22:47:58", pair(CLI, "verified"));
    say("2026-12-08 22:47:58", doctor(CLI));
    say("2026-12-08 22:48:01", doctor(APP));
    say("2026-12-08 22:48:34", pair(APP, "structurally_compatible"));
    say("2026-12-09 00:51:34", pair(CLI, "verified"));
    say("2026-12-09 00:52:13", pair(APP, "structurally_compatible"));
    say(
        "2026-12-09 05:08:50",
        vec!["blocking limit bucket uncertain".to_owned()],
    );
    say(
        "2026-12-09 05:53:45",
        vec!["reserved interruption; submitting continuation via codex queue".to_owned()],
    );
    say(
        "2026-12-09 06:41:44",
        vec!["recovered (progress_observed)".to_owned()],
    );
    say("2026-12-09 17:06:18", start(103));
    say("2026-12-09 17:06:20", pair(CLI, "verified"));
    say("2026-12-09 17:07:07", pair(APP, "structurally_compatible"));
    say(
        "2026-12-09 22:08:47",
        vec!["reserved interruption; submitting continuation via codex queue".to_owned()],
    );
    say(
        "2026-12-09 22:15:05",
        vec!["recovered (progress_observed)".to_owned()],
    );
    say("2026-12-09 23:34:14", start(104));
    say("2026-12-09 23:34:14", pair(CLI, "verified"));
    say("2026-12-09 23:34:49", pair(APP, "structurally_compatible"));
    say("2026-12-10 00:41:44", doctor(CLI));
    say("2026-12-10 00:41:46", doctor(APP));
    say("2026-12-10 00:42:02", start(105));
    say("2026-12-10 00:42:03", pair(CLI, "verified"));
    say("2026-12-10 00:42:38", pair(APP, "structurally_compatible"));
    say("2026-12-10 01:10:46", doctor(CLI));
    say("2026-12-13 03:03:50", start(106));
    say("2026-12-13 03:03:51", pair(CLI, "verified"));
    say("2026-12-13 03:03:54", pair(APP, "structurally_compatible"));
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    home.log(&lines);
    let size = std::fs::metadata(&home.control().paths.log_file)
        .unwrap()
        .len();
    assert!(size > 500_000 && size < 1_000_000, "{size}");
    home.control().worked_here(&view_of(APP))
}
