//! Decision 15 item 1 (seat dec15): "why a second Codex server starts", re-checked on the Rust port.
//!
//! The cause, measured on 2026-10-04 (Codex app 26.930): the app runs a second process of the same engine file beside
//! its `app-server`, an `exec-server --remote ...` for cloud environments, and from 26.1117 (#67) the app-server itself
//! runs under one of the app's own helpers, a grandchild of the main. The exec-server holds none of Codex's databases.
//! v0.6.12 paired with the one Restart Manager names as the holder of the home's newest state/queue database, and failed
//! closed (`desktop_server_missing_or_ambiguous`, waited as `app_server_unmatched`) where none can be told apart.
//!
//! The same layouts on car-codex's `bind_desktop`, with a stand-in process list, holders and identities and a scratch
//! Codex home: never this PC's processes. One test, its cases in turn: the pairing's module state is one per process.

#[path = "support/desktop.rs"]
mod desktop;

use car_codex::errors::Error;
use car_codex::pairing;
use car_machine::json::{Map, Value};
use desktop::{Stand, home, main_path, row};

const ENGINE: &str =
    "C:\\Users\\ExampleUser\\AppData\\Local\\OpenAI\\Codex\\bin\\0a1b2c\\codex.exe";

#[test]
fn the_writer_can_be_below_an_engine_but_not_below_a_shell() {
    let app = main_path("26.1218.6710.0");
    let stand = Stand::new(vec![], &[]);
    let service = row(50, 1, r"C:\Windows\System32\services.exe", 80, false);
    let remote = row(20, 50, ENGINE, 90, true);
    assert!(!pairing::under_app(&stand, &[service], &remote, &10.into()).unwrap());
    let conflict = [
        row(10, 1, &app, 100, true),
        row(10, 1, ENGINE, 150, false),
        row(11, 10, &app, 105, true),
    ];
    let mut stale = conflict.clone();
    stale[2] = row(11, 10, &app, 99, true);
    assert_eq!(pairing::app_mains(&stand, &stale).unwrap().len(), 2);
    let mut missing = row(12, 10, ENGINE, 120, false);
    let mut child = row(20, 12, ENGINE, 150, false);
    if let (Value::Object(m), Value::Object(c)) = (&mut missing, &mut child) {
        m.insert("pid".into(), Value::Null);
        c.insert("parent".into(), Value::Null);
    }
    assert!(
        !pairing::under_app(
            &stand,
            &[conflict[0].clone(), missing],
            &child,
            &Value::from(10)
        )
        .unwrap()
    );
    for (parent, when, valid) in [
        (ENGINE, 140, true),
        (ENGINE, 201, false),
        (r"C:\Windows\System32\cmd.exe", 140, false),
    ] {
        let rows = [
            row(10, 1, &app, 100, true),
            row(12, 10, parent, when, false),
            row(20, 12, ENGINE, 200, false),
        ];
        assert_eq!(
            pairing::under_app(&stand, &rows, &rows[2], &Value::from(10)).unwrap(),
            valid
        );
    }
}

fn pair(stand: &Stand, home: &str) -> std::result::Result<(i64, Map), String> {
    pair_rows(stand, home, &stand.rows, ENGINE)
}

fn pair_rows(
    stand: &Stand,
    home: &str,
    rows: &[Value],
    engine: &str,
) -> std::result::Result<(i64, Map), String> {
    let mut seen = Map::new();
    match pairing::bind_desktop(stand, rows, engine, home, false, &mut seen) {
        Ok(Value::Object(ref paired)) => match paired.get("server") {
            Some(Value::Object(server)) => match server.get("pid") {
                Some(Value::Int(pid)) => Ok((pid.as_i64().unwrap(), seen)),
                other => Err(format!("server pid {other:?}")),
            },
            other => Err(format!("server {other:?}")),
        },
        Ok(other) => Err(format!("not a pairing: {other:?}")),
        Err(Error::Adapter(code)) => Err(code.to_owned()),
        Err(other) => Err(format!("{other:?}")),
    }
}

#[test]
fn the_second_server_is_the_cloud_exec_server_and_the_pairing_takes_the_database_holder() {
    let scratch = home();
    let home = scratch.to_string_lossy().into_owned();
    let v930 = main_path("26.930.2377.0");
    let v1117 = main_path("26.1117.4957.0");

    // Codex 26.930: the main runs app-server (20) and exec-server (21), the same engine file; 20 holds the databases.
    let layout = vec![
        row(10, 1, &v930, 100, true),
        row(20, 10, ENGINE, 200, false),
        row(21, 10, ENGINE, 210, false),
    ];
    let stand = Stand::new(layout.clone(), &[20]);
    let (server, seen) = pair(&stand, &home).expect("paired with the holder");
    assert_eq!(server, 20, "the app-server, which holds Codex's databases");
    assert_eq!(seen.get("server_holds"), Some(&Value::Bool(true)));

    // The exec-server started first and the app-server second: still the holder, never the first one listed.
    let stand = Stand::new(
        vec![
            row(10, 1, &v930, 100, true),
            row(21, 10, ENGINE, 150, false),
            row(20, 10, ENGINE, 200, false),
        ],
        &[20],
    );
    assert_eq!(pair(&stand, &home).map(|(pid, _)| pid), Ok(20));

    // No holder, or both holding: name neither server. The live main is still the same app.
    for holders in [&[][..], &[20, 21][..]] {
        let stand = Stand::new(layout.clone(), holders);
        unnamed(&stand, &home, ENGINE, !holders.is_empty());
    }

    // Codex 26.1117 (#67): the app-server runs under one of the app's helpers, the exec-server under the main.
    let stand = Stand::new(
        vec![
            row(10, 1, &v1117, 100, true),
            row(11, 10, &v1117, 110, true),
            row(20, 11, ENGINE, 200, false),
            row(21, 10, ENGINE, 210, false),
        ],
        &[20],
    );
    assert_eq!(
        pair(&stand, &home).map(|(pid, _)| pid),
        Ok(20),
        "the grandchild that holds the databases"
    );

    chatgpt_1215(&home);
    let _ = std::fs::remove_dir_all(&scratch);
}

fn unnamed(stand: &Stand, home: &str, engine: &str, proven: bool) {
    use car_codex::system::System;
    let mut facts = Map::new();
    let mut app = stand.process_identity(&Value::from(10)).unwrap();
    if let Value::Object(map) = &mut app {
        map.insert("server".into(), Value::Null);
    }
    assert_eq!(
        pairing::bind_desktop(stand, &stand.rows, engine, home, false, &mut facts).unwrap(),
        app
    );
    assert_eq!(facts.get("server_holds"), Some(&Value::Bool(proven)));
    assert_eq!(
        pairing::bind_desktop(stand, &stand.rows, engine, home, true, &mut facts).is_ok(),
        proven
    );
}

fn chatgpt_1215(home: &str) {
    let app = main_path("26.1215.5372.0");
    let bundled = app.replace("ChatGPT.exe", r"resources\codex.exe");
    // Only the fixture sees argv. As in the Windows inventory, the matcher gets image paths,
    // ancestry and times. Both commands have the same image even with leading config overrides.
    let command =
        |args: &str| car_platform::cmdline::parse_command(&format!(r#""{bundled}" {args}"#));
    let server = command("-c features.code_mode_host=true app-server -c a=b");
    let exec = command(
        r#"-c "a=app-server test" -c x=y exec-server --concurrent-requests 32 --remote example"#,
    );
    assert_eq!(server[3], "app-server");
    assert_eq!(exec[5], "exec-server");
    assert_eq!(server[0], exec[0]);
    let layout = vec![
        row(10, 1, &app, 100, true),
        row(11, 10, &app, 110, true),
        row(21, 10, &exec[0], 120, true),
        row(20, 11, &server[0], 130, true),
        row(30, 20, r"C:\plugin\codex-auto-resume-mcp.exe", 140, false),
        row(31, 30, r"C:\bin\codex-auto-resume.exe", 150, false), // mcp --home ...
        row(40, 1, r"C:\bin\CodexAutoResumeSettings.exe", 160, false),
        row(41, 40, r"C:\bin\codex-auto-resume.exe", 170, false), // bridge serve
    ];
    let matched = |rows: &[Value], holders: &[i64]| {
        let stand = Stand::new(rows.to_vec(), holders);
        pair_rows(&stand, home, rows, &bundled).map(|(pid, _)| pid)
    };
    let ambiguous = Err("desktop_server_missing_or_ambiguous".to_owned());
    assert_eq!(matched(&layout, &[20]), Ok(20));
    // The settings bridge and MCP children are outside the real inventory. No child marker is required.
    assert_eq!(matched(&layout[..4], &[20]), Ok(20));
    let mut deeper = layout.clone();
    deeper.push(row(12, 11, &app, 115, true));
    deeper[3] = row(20, 12, &bundled, 130, true);
    assert_eq!(matched(&deeper, &[20]), Ok(20));
    for reused in [10, 11] {
        let mut duplicate = layout.clone();
        duplicate.push(row(reused, 1, r"C:\unrelated\helper.exe", 105, false));
        assert_eq!(matched(&duplicate, &[20]), ambiguous);
    }
    let mut later = layout.clone();
    later[1] = row(11, 10, &app, 135, true);
    assert_eq!(matched(&later, &[20]), ambiguous);
    let mut extra = layout.clone();
    extra.push(row(22, 11, &bundled, 180, true));
    assert_eq!(matched(&extra, &[20]), Ok(20));
    for holders in [&[][..], &[20, 21], &[20, 22]] {
        unnamed(
            &Stand::new(extra.clone(), holders),
            home,
            &bundled,
            !holders.is_empty(),
        );
    }
    let mut foreign = layout.clone();
    foreign[1] = row(11, 10, r"C:\unrelated\ChatGPT.exe", 110, false);
    assert_eq!(matched(&foreign, &[20]), ambiguous);
    // One engine and nobody seen holding the databases: paired as v0.6.26 pairs it, and said not to be proven. That may be
    // the exec-server a restart left; desktop_locks.rs holds that nothing is taken for loaded on it.
    let lone = |rows: &[Value]| {
        let stand = Stand::new(rows.to_vec(), &[]);
        let (pid, seen) = pair_rows(&stand, home, rows, &bundled).expect("the one engine there is");
        (pid, seen.get("server_holds").cloned())
    };
    assert_eq!(lone(&layout[..3]), (21, Some(Value::Bool(false))));
    // An unscoped inventory query describes that process too. Asked for a proven holder, both refuse it.
    let last = Stand::new(layout[..3].to_vec(), &[]);
    let mut facts = Map::new();
    pairing::desktop_pair(&last, &last.rows, &bundled, None, false, Some(&mut facts))
        .expect("the diagnostic query still sees the sole engine");
    assert_eq!(facts.get("server_holds"), Some(&Value::Bool(false)));
    assert!(pairing::desktop_pair(&last, &last.rows, &bundled, None, true, None).is_err());
    assert!(pairing::desktop_pair(&last, &last.rows, &bundled, Some(home), true, None).is_err());
    let mut alone = layout.clone();
    alone.remove(2);
    assert_eq!(matched(&alone, &[20]), Ok(20));
    // The same process can be listed for each file. Two candidates still require unique proof.
    assert_eq!(matched(&alone, &[20, 20]), Ok(20));
    unnamed(&Stand::new(layout.clone(), &[20, 20]), home, &bundled, true);
    assert_eq!(lone(&alone), (20, Some(Value::Bool(false))));
    let mut conflict = alone.clone();
    conflict.push(row(20, 1, r"C:\unrelated\worker.exe", 150, false));
    assert_eq!(matched(&conflict, &[20]), ambiguous);
    // The non-package fallback still has to match the cached creation time before use.
    let old = vec![row(10, 1, &app, 100, true), row(20, 10, ENGINE, 130, false)];
    let mut reused = old.clone();
    reused[1] = row(20, 10, ENGINE, 131, false);
    let stale = Stand::new(reused, &[]);
    let mut seen = Map::new();
    assert!(matches!(
        pairing::bind_desktop(&stale, &old, ENGINE, home, false, &mut seen),
        Err(Error::Adapter("process_identity_changed"))
    ));
    assert!(seen.is_empty());
    // The same pid and image reappearing between inventory and the holder check is a different process.
    for (index, changed) in [
        (0, row(10, 1, &app, 105, true)),
        (3, row(20, 11, &bundled, 131, true)),
    ] {
        let mut live = layout.clone();
        live[index] = changed;
        let stand = Stand::new(live, &[20]);
        assert_eq!(
            pair_rows(&stand, home, &layout, &bundled).map(|(pid, _)| pid),
            Err("process_identity_changed".to_owned())
        );
    }
}

#[test]
fn lock_batches_never_report_database_holders() {
    use car_codex::system::System;
    let stand = Stand::new(vec![row(30, 1, "database.exe", 300, false)], &[30]);
    stand.set_lock("first.lock", vec![(20, 200)]);
    stand.set_lock("second.lock", vec![(21, 210), (20, 200)]);
    let users = |names: &[&str]| {
        stand
            .resource_users(&names.iter().map(|s| s.to_string()).collect::<Vec<_>>())
            .unwrap()
    };
    assert_eq!(users(&["first.lock", "empty.lock"]), users(&["first.lock"]));
    assert_eq!(users(&["first.lock", "second.lock"]).len(), 2);
    assert!(users(&["empty.lock", "other.lock"]).is_empty());
}
