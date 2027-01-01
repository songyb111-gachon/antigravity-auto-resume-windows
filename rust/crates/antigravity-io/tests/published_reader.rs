//! Real files under a synthetic desktop, including the exact transcript size boundary.
mod app;
mod world;
use antigravity_io::data::{Home, summaries::Summaries, transcript};
use antigravity_io::files::Fault;
use antigravity_io::home::key;
use app::*;
use app_antigravity::relay::name::HomeKind;
use app_contract::evidence::Look;
use app_contract::ids::Time;
use app_contract::traits::{ActivityReader, ActivityRequest, Reader};
use serde_json::json;
use std::fs;

#[test]
fn record_key_resolves_the_home_before_hashing() {
    let app = App::new("alias");
    let parent = app.scene.root.join("longhome for the desktop");
    fs::create_dir(&parent).unwrap();
    let expected = key(HomeKind::Record, &parent).unwrap();
    assert_ne!(key(HomeKind::Record, &app.scene.root).unwrap(), expected);
    // Short names are optional on NTFS. A directory with an extra component
    // exercises resolution on volumes that do not assign them.
    fs::create_dir(parent.join("child")).unwrap();
    assert_eq!(
        key(HomeKind::Record, &parent.join(r"child\..")).unwrap(),
        expected
    );
    let short = app.scene.root.join("LONGHO~1");
    if short.is_dir() {
        assert_eq!(key(HomeKind::Record, &short).unwrap(), expected);
    }
}

#[test]
fn a_sensitive_word_above_the_store_does_not_hide_its_list() {
    let app = App::new("folders");
    let top = Talk::stopped(1);
    let mut child = Talk::stopped(2);
    child.over = json!({"parent_conversation_id":top.id.as_str(),"nesting_depth":1});
    app.write(&top);
    app.write(&child);
    let db = app.summaries();
    app.put_summary(&db, &Talk::stopped(3));
    db.execute(
        "UPDATE conversation_summaries SET conversation_id='invalid' WHERE conversation_id=?",
        [id(3).as_str()],
    )
    .unwrap();
    db.pragma_update(None, "journal_mode", "DELETE").unwrap();
    drop(db);
    let folder = app.scene.root.join("my tokens").join("antigravity");
    fs::create_dir_all(&folder).unwrap();
    let file = "conversation_summaries.db";
    fs::copy(app.home().join(file), folder.join(file)).unwrap();
    let home = Home::open(&folder).unwrap();
    let (rows, whole) = Summaries::open(&home).unwrap().all().unwrap();
    assert!(whole);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|row| row.id == top.id));
    assert!(rows.iter().any(|row| row.id == child.id));
    for suffix in ["-wal", "-shm"] {
        assert!(!folder.join(format!("{file}{suffix}")).exists());
    }
    let forbidden = folder.with_file_name("oauth_cache");
    fs::create_dir(&forbidden).unwrap();
    assert_eq!(Home::open(&forbidden).unwrap_err(), Fault::Forbidden);
}

#[test]
fn the_last_byte_decides_whether_a_marker_can_be_read() {
    let app = App::new("edge");
    let home = Home::open(&app.home()).unwrap();
    let first = Talk::stopped(1);
    let second = Talk::stopped(2);
    app.write(&first);
    app.write(&second);
    let row = json!({"type":"USER_INPUT","step_index":4,"source":"USER_EXPLICIT","content":MARK});
    let mut raw = row.to_string().into_bytes();
    raw.resize(32 * 1024 * 1024, b' ');
    fs::write(app.transcript(&first.id), raw).unwrap();
    let read = || transcript::read(&home, &first.id);
    assert_eq!(read().unwrap().unwrap().parsed.markers, [MARK]);
    app.append(&first.id, b"\n");
    assert_eq!(read().unwrap_err(), Fault::TooLarge);
    let scan = app
        .desktop()
        .scan(&scope(), app_contract::ids::Time::new(0.0).unwrap())
        .unwrap();
    let found = |talk: &Talk| {
        &scan
            .items
            .iter()
            .find(|r| r.conversation == talk.conversation())
            .unwrap()
            .look
    };
    assert!(matches!(found(&first), Look::Unread(_)));
    assert!(matches!(found(&second), Look::Failure(_)));
}

#[test]
fn the_last_user_must_agree_in_the_same_conversation() {
    let app = App::new("moved");
    let mut talk = Talk::new(1, &[(EVENING, Some(Error::Limit(GEMINI, NOW + 3600.)))]);
    talk.steps[0].index = 34;
    talk.steps[1].index = 35;
    talk.over = json!({"step_count":36});
    app.write(&talk);
    let other = Talk::new(2, &[(EVENING, None)]);
    app.write(&other);
    let scan = || {
        app.desktop()
            .scan(&scope(), Time::new(0.).unwrap())
            .unwrap()
    };
    let before = scan();
    let stops: Vec<_> = before
        .items
        .iter()
        .filter(|r| matches!(r.look, Look::Failure(_)))
        .map(|r| &r.conversation)
        .collect();
    assert_eq!(stops, [&talk.conversation()]);
    let summaries = app.summaries();
    summaries
        .execute(
            "UPDATE conversation_summaries SET step_count=37 WHERE conversation_id=?",
            [talk.id.as_str()],
        )
        .unwrap();
    assert!(
        app.home()
            .join("conversation_summaries.db-wal")
            .metadata()
            .unwrap()
            .len()
            > 0
    );
    let failures = || {
        scan()
            .items
            .iter()
            .filter(|r| matches!(r.look, Look::Failure(_)))
            .count()
    };
    assert_eq!(failures(), 1);
    summaries.execute("UPDATE conversation_summaries SET last_user_input_step_index=36 WHERE conversation_id=?",
        [talk.id.as_str()]).unwrap();
    assert_eq!(failures(), 0);
    app.put_summary(&summaries, &talk);
    let file = app.transcript(&talk.id);
    let original = fs::read(&file).unwrap();
    app.append(&talk.id, b"{\"type\":\"USER_INPUT\",\"step_index\":36}\n");
    assert_eq!(failures(), 0);
    fs::write(file, original).unwrap();
    assert_eq!(failures(), 1);
    let writer = app.steps(&talk.id);
    writer
        .execute("UPDATE steps SET idx=33 WHERE idx=34", [])
        .unwrap();
    let after = scan();
    let item = after
        .items
        .iter()
        .find(|r| r.conversation == talk.conversation())
        .unwrap();
    assert!(matches!(item.look, Look::Unread(_)), "{:?}", item.look);
}

#[test]
fn the_completion_time_is_separate_from_the_message_and_sets_the_window() {
    use antigravity_io::data::steps::Conversation;
    let stamp = |n, at: f64| bytes(n, &int(1, at as u64));
    let stop = NOW - 30.;
    let complete = [stamp(1, stop - 9.), stamp(32, stop - 8.), stamp(8, stop)].concat();
    for (meta, embedded, expected) in [
        (Some(stamp(1, stop)), false, stop),
        (Some(complete), false, stop),
        (Some(stamp(1, stop)), true, stop),
        (None, false, EVENING),
        (Some(vec![]), false, EVENING),
        (Some(vec![128; 11]), false, EVENING),
        (Some(stamp(1, EVENING - 1.)), false, EVENING),
        (Some(stamp(1, 12.)), false, EVENING),
        (Some(stamp(1, NOW + 300.)), false, NOW + 300.),
        (Some(stamp(1, NOW + 301.)), false, EVENING),
    ] {
        let app = App::new("times");
        let talk = Talk::stopped(1);
        app.write(&talk);
        let db = app.steps(&talk.id);
        if embedded {
            let mut payload = talk.steps[3].payload().unwrap();
            payload.extend(bytes(5, &meta.unwrap()));
            db.execute_batch("ALTER TABLE steps DROP COLUMN metadata")
                .unwrap();
            db.execute("UPDATE steps SET step_payload=? WHERE idx=3", [payload])
                .unwrap();
        } else {
            db.execute("UPDATE steps SET metadata=? WHERE idx=3", [meta])
                .unwrap();
        }
        let home = Home::open(&app.home()).unwrap();
        let reader = Conversation::open(&home, &talk.id).unwrap();
        let steps = reader.steps().unwrap();
        assert_eq!(steps.latest_turn(), Some(3));
        let time = steps.error.unwrap().times.stop_epoch();
        assert_eq!(reader.errors().unwrap()[0].times.stop_epoch(), time);
        if expected != EVENING {
            assert_eq!(time, Some(expected));
        }
        let scan = |at| {
            app.desktop()
                .scan(&scope(), Time::new(at).unwrap())
                .unwrap()
        };
        let inside = scan(expected - 1.);
        let Look::Failure(failure) = &inside.items[0].look else {
            panic!("{inside:?}")
        };
        assert_eq!(
            failure.occurrence.identity_at(),
            Time::new(EVENING).unwrap()
        );
        assert!(
            failure
                .occurrence
                .stopped_at()
                .holds(|t| t.seconds() == expected)
        );
        let outside = scan(expected + 1.);
        let Look::PassedOver(old) = &outside.items[0].look else {
            panic!("{outside:?}")
        };
        assert_eq!(old.reason.as_str(), "before_window");
    }
}

fn request(talk: &Talk) -> ActivityRequest {
    ActivityRequest {
        scope: scope(),
        since_boot: Time::new(EVENING - 1200.).unwrap(),
        own: vec![talk.conversation()],
    }
}

#[test]
fn only_another_engine_can_take_responsibility_for_unopened_cli_work() {
    let app = App::new("cli");
    let idle = Talk::new(1, &[(EVENING, None)]);
    app.write(&idle);
    let mut cli = Talk::new(2, &[(NOW - 10., None)]);
    cli.over = json!({"source":"CORTEX_TRAJECTORY_SOURCE_CLI"});
    let db = app.summaries();
    app.put_summary(&db, &cli);
    let req = request(&idle);
    let alone = app.desktop().activity(&req).unwrap();
    assert!(alone.running.why_unknown().is_some(), "{alone:?}");
    let beside = || app.desktop().beside_cli_engine().activity(&req).unwrap();
    assert!(beside().running.holds(|n| *n == 0));
    cli.over["parent_conversation_id"] = json!(idle.id.as_str());
    cli.over["nesting_depth"] = json!(1);
    app.write(&cli);
    for (status, kind, count) in [("RUNNING", 2, 1), ("IDLE", 1, 0)] {
        cli.over["status"] = json!(format!("CASCADE_RUN_STATUS_{status}"));
        cli.summary[0] = Some(kind);
        app.put_summary(&db, &cli);
        let wal = app.home().join("conversation_summaries.db-wal");
        assert!(wal.metadata().unwrap().len() > 0);
        let result = beside();
        assert!(result.running.holds(|n| *n == count), "{result:?}");
        assert!(result.pending.holds(|n| *n == 0));
    }
}

#[test]
fn an_old_gap_matters_for_our_batch_and_a_recent_gap_for_every_batch() {
    use std::time::{Duration, UNIX_EPOCH};
    let app = App::new("old");
    let mut old = Talk::new(1, &[(NOW - 7200., None)]);
    old.over = json!({"step_count":1});
    let recent = Talk::new(2, &[(NOW - 10., None)]);
    app.write(&recent);
    app.write(&old);
    let file = fs::File::options()
        .write(true)
        .open(app.transcript(&old.id))
        .unwrap();
    let touched = |at| {
        file.set_modified(UNIX_EPOCH + Duration::from_secs_f64(at))
            .unwrap()
    };
    let activity = |talk| app.desktop().activity(&request(talk)).unwrap();
    touched(NOW - 7200.);
    assert!(activity(&recent).running.holds(|n| *n == 0));
    assert!(activity(&old).running.why_unknown().is_some());
    touched(NOW - 10.);
    assert!(activity(&recent).running.why_unknown().is_some());
}

#[test]
fn pre_boot_work_is_neither_running_nor_queued() {
    let app = App::new("boot");
    let mut old = Talk::new(1, &[(EVENING - 2000., None)]);
    old.push(14, EVENING - 1900., "Old message", None);
    old.steps.last_mut().unwrap().status = 11;
    old.over = json!({"status":"CASCADE_RUN_STATUS_RUNNING"});
    app.write(&old);
    let result = app.desktop().activity(&request(&old)).unwrap();
    assert!(result.running.holds(|n| *n == 0), "{result:?}");
    assert!(result.pending.holds(|n| *n == 0));
}

#[test]
fn only_the_first_unchanged_stop_matches_its_claim() {
    use antigravity_io::reader::rescan::projection_current;
    use app_antigravity::passed::{ClaimedStop, is_still_at};
    let app = App::new("match");
    let talk = Talk::new(1, &[(EVENING, Some(Error::Server(GEMINI)))]);
    app.write(&talk);
    let home = Home::open(&app.home()).unwrap();
    assert!(projection_current(&home, &talk.id, &app.clock));
    let found = app.desktop().unmarked_stop(&talk.id, MARK).unwrap();
    let summary = Summaries::open(&home)
        .unwrap()
        .one(&talk.id)
        .unwrap()
        .unwrap();
    let lines = transcript::read(&home, &talk.id).unwrap().unwrap();
    let claim = ClaimedStop {
        interruption_id: "first",
        marker: MARK,
        turn_id: &found.turn_id,
        step_index: 1,
        blocked_pool: None,
    };
    let same = |claim: &ClaimedStop<'_>, key| {
        is_still_at(
            claim,
            summary.row.as_deref(),
            Some(&lines.parsed),
            Some(&found),
            Some(key),
        )
    };
    assert!(same(&claim, "first"));
    assert!(!same(&claim, "another-time"));
    assert!(!same(
        &ClaimedStop {
            step_index: 2,
            ..claim
        },
        "first"
    ));
    assert!(!same(
        &ClaimedStop {
            turn_id: event(&talk.id, 2).as_str(),
            ..claim
        },
        "first"
    ));
}

#[test]
fn labels_and_counts_are_taken_from_the_published_columns() {
    use antigravity_io::data::steps::Conversation;
    use app_antigravity::{listing::labels, task::row_project_key};
    let app = App::new("columns");
    let talk = Talk::new(1, &[(EVENING, None)]);
    app.write(&talk);
    let mut line = talk.steps[0].line().unwrap();
    line["input_tokens"] = json!(100);
    line["output_tokens"] = json!(50);
    line["cache_read_tokens"] = json!(25);
    fs::write(app.transcript(&talk.id), format!("{line}\n")).unwrap();
    let db = app.steps(&talk.id);
    db.execute_batch(
        "UPDATE steps SET step_type=4 WHERE idx=0;
        UPDATE steps SET step_type=19,status=4,error_details=X'71756f74612d626c6f62' WHERE idx=1;",
    )
    .unwrap();
    db.pragma_update(None, "journal_mode", "DELETE").unwrap();
    drop(db);
    let home = Home::open(&app.home()).unwrap();
    let steps = Conversation::open(&home, &talk.id)
        .unwrap()
        .step_summaries()
        .unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[1].error_details_bytes, 10);
    for suffix in ["db-wal", "db-shm"] {
        assert!(!app.database(&talk.id).with_extension(suffix).exists());
    }
    let lines = transcript::read(&home, &talk.id).unwrap().unwrap();
    assert_eq!(lines.parsed.token_total, Some(175));
    let labels_for = |title: &str, folder: &str| {
        let mut talk = talk.clone();
        talk.over =
            json!({"title":title, "workspace_uris":format!("file:///d%3A/sample/{folder}")});
        app.put_summary(&app.summaries(), &talk);
        let one = Summaries::open(&home)
            .unwrap()
            .one(&talk.id)
            .unwrap()
            .unwrap();
        let row = one.row.as_deref();
        assert_eq!(row_project_key(row).unwrap().len(), 64);
        labels(row)
    };
    let short = labels_for("  Port Antigravity   Engine  ", "antigravity-repo");
    assert_eq!(short.name.unwrap(), "Port Antigravity Engine");
    assert_eq!(short.project.unwrap(), "antigravity-repo");
    let long = format!(
        "Port the watcher\nto Antigravity {}",
        "and keep every rule ".repeat(6)
    );
    let shown = labels_for(&long, &"f".repeat(90));
    let name = shown.name.unwrap();
    assert!(name.starts_with("Port the watcher to Antigravity and keep"));
    for line in [name, shown.project.unwrap()] {
        assert_eq!(line.chars().count(), 72);
        assert!(line.ends_with('…'));
        assert!(!line.contains('\n'));
    }
    let exact = "x".repeat(72);
    assert_eq!(labels_for(&exact, "sample").name.unwrap(), exact);
}
