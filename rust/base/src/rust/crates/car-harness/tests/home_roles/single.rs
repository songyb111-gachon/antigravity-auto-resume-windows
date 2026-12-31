use super::*;

#[test]
fn readable_but_unwritable_legacy_words_do_not_block_the_plain_recovery() {
    use std::os::windows::fs::OpenOptionsExt;
    let w = scratch("roles-no-replace");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let thread = fail(&side);
    reader(&w, &side, "", "").tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Keep privately");
    let path = w.store.state_dir.join("once-words.json");
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    let mut engine = reader(&w, &side, &"a".repeat(64), "");
    for _ in 0..2 {
        side.clock.turn(330.);
        engine.tick().unwrap();
    }
    assert_eq!(sent(&side), 1);
    assert!(!message(&side).contains("Keep privately"));
    drop(file);
    side.clock.turn(60.);
    engine.tick().unwrap();
    assert!(
        std::fs::read_to_string(path)
            .unwrap()
            .contains("Keep privately")
    );
}

#[test]
fn a_reader_with_no_folder_identity_cannot_spend_a_file_draft() {
    let w = scratch("roles-unidentified");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let thread = fail(&side);
    let mut engine = reader(&w, &side, "", "");
    engine.tick().unwrap();
    draft(&w, &w.record(thread), "Private instructions");
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    side.clock.turn(130.);
    engine.tick().unwrap();
    assert_eq!(sent(&side), 0);
    side.clock.turn(330.);
    engine.tick().unwrap();
    assert_eq!(sent(&side), 1);
    assert!(!message(&side).contains("Private instructions"));
}

#[test]
fn a_busy_owner_lookup_does_not_park_a_proven_draft() {
    let w = scratch("roles-owner-read");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let folder = "a".repeat(64);
    let thread = fail(&side);
    let mut engine = reader(&w, &side, &folder, "");
    engine.tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Proven before the lock");
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    let receipts =
        rusqlite::Connection::open(w.store.state_dir.join("usage-answers.sqlite")).unwrap();
    receipts.execute_batch("BEGIN EXCLUSIVE").unwrap();
    side.clock.turn(130.);
    engine.tick().unwrap();
    assert_eq!(sent(&side), 0);
    receipts.execute_batch("ROLLBACK").unwrap();
    side.clock.turn(330.);
    engine.tick().unwrap();
    assert_eq!(sent(&side), 1);
    assert!(message(&side).contains("Proven before the lock"));
}

#[test]
fn saving_again_confirms_the_draft_for_this_home_only() {
    for copied in [false, true] {
        let w = scratch(&format!("legacy-save-{copied}"));
        let [a, b] = ["a", "b"].map(|name| Side::at(&w.store.state_dir.join(name), BASE));
        let thread = fail(&a);
        assert_eq!(thread, fail(&b));
        reader(&w, &a, "", "").tick().unwrap();
        let id = w.record(thread);
        let folder = "a".repeat(64);
        let other = "b".repeat(64);
        w.store.note_default_home(&folder).unwrap();
        w.store.bind_home(&other, &folder).unwrap();
        draft(&w, &id, "Old draft");
        a.clock.turn(130.);
        reader(&w, &a, &folder, "").tick().unwrap();
        assert_eq!(sent(&a), 0);
        let path = w.store.state_dir.join("once-words.json");
        let host = car_control::host::SystemHost::new("");
        let held = car_control::oncewords::OnceWords::of(path.to_str().unwrap(), &host);
        assert!(
            held.in_home(&folder)
                .put(&id, &Value::from("Confirmed for A"), None, || Ok::<_, ()>(
                    ()
                ))
                .unwrap()
        );
        let (target, key) = if copied { (&b, &other) } else { (&a, &folder) };
        target.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
        for _ in 0..3 {
            target.clock.turn(330.);
            reader(&w, target, key, "").tick().unwrap();
            if sent(target) > 0 {
                assert_eq!(message(target).contains("Confirmed for A"), !copied);
                break;
            }
        }
        assert_eq!(sent(target), 1);
    }
}

#[test]
fn a_clear_after_spending_still_wins_before_launch() {
    let w = scratch("roles-clear");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let folder = "a".repeat(64);
    let thread = fail(&side);
    let mut engine = reader(&w, &side, &folder, "");
    engine.tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Cleared before launch");
    let path = w.store.state_dir.join("once-words.json");
    let key = id.clone();
    engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            let host = car_control::host::SystemHost::new("");
            let held = car_control::oncewords::OnceWords::of(path.to_str().unwrap(), &host);
            assert!(held.clear(&key, || Ok::<_, ()>(())).unwrap());
        }
    });
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    side.clock.turn(130.);
    engine.tick().unwrap();
    assert_eq!(sent(&side), 0);
    assert_eq!(
        w.store.get(&id).unwrap().unwrap()["attempt_count"],
        0.into()
    );
    engine.log_sink = Box::new(|_, _, _| {});
    side.clock.turn(130.);
    engine.tick().unwrap();
    assert_eq!(sent(&side), 1);
    assert!(!message(&side).contains("Cleared before launch"));
}

#[test]
fn an_unreadable_draft_waits_for_a_definite_read() {
    use std::os::windows::fs::OpenOptionsExt;
    let w = scratch("roles-unreadable");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let folder = "a".repeat(64);
    let thread = fail(&side);
    let mut engine = reader(&w, &side, &folder, "");
    engine.tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Include this once");
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(w.store.state_dir.join("once-words.json"))
        .unwrap();
    for _ in 0..2 {
        side.clock.turn(930.);
        engine.tick().unwrap();
        assert_eq!(sent(&side), 0);
    }
    assert_eq!(
        w.store.get(&id).unwrap().unwrap()["attempt_count"],
        0.into()
    );
    drop(file);
    for _ in 0..2 {
        side.clock.turn(130.);
        engine.tick().unwrap();
    }
    assert_eq!(sent(&side), 1);
    assert!(message(&side).contains("Include this once"));
}

#[test]
fn an_unproven_legacy_draft_is_kept_once_without_blocking_recovery() {
    legacy(true);
}

#[test]
fn a_second_home_does_not_strand_an_unproven_legacy_draft() {
    legacy(false);
}

fn legacy(copied: bool) {
    let w = scratch(&format!("roles-unknown-{copied}"));
    let [a, b] = ["a", "b"].map(|name| Side::at(&w.store.state_dir.join(name), BASE));
    let thread = fail(&a);
    assert_eq!(thread, fail(&b));
    reader(&w, &a, "", "").tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Private legacy instructions");
    let (target, folder) = if copied {
        (&b, "b".repeat(64))
    } else {
        (&a, "a".repeat(64))
    };
    w.store.note_default_home(&folder).unwrap();
    if !copied {
        w.store.bind_home(&"b".repeat(64), &folder).unwrap();
    }
    target.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    target.clock.turn(130.);
    let notices = std::rc::Rc::new(std::cell::Cell::new(0));
    for _ in 0..5 {
        let mut engine = reader(&w, target, &folder, "");
        let count = notices.clone();
        engine.log_sink = Box::new(move |_, event, _| {
            if event == "once_words_kept" {
                count.set(count.get() + 1);
            }
        });
        let prior = sent(target);
        engine.tick().unwrap();
        if sent(target) > prior {
            assert!(!message(target).contains("Private legacy instructions"));
        }
        target.clock.turn(320.);
    }
    assert_eq!(sent(target), 1);
    assert_eq!(notices.get(), 1);
    let path = w.store.state_dir.join("once-words.json");
    let host = car_control::host::SystemHost::new("");
    assert_eq!(
        car_control::oncewords::OnceWords::of(path.to_str().unwrap(), &host)
            .words(&id)
            .unwrap()
            .unwrap()
            .as_str(),
        Some("Private legacy instructions")
    );
}

#[test]
fn upgrading_the_only_home_spends_its_proven_pending_words_once() {
    for note in ["missing", "unchanged", "damaged"] {
        let w = scratch(&format!("roles-upgrade-{note}"));
        let side = Side::at(&w.store.state_dir.join("a"), BASE);
        let folder = "a".repeat(64);
        let thread = fail(&side);
        match note {
            "unchanged" => w.store.note_default_home(&folder).unwrap(),
            "damaged" => {
                std::fs::write(w.store.state_dir.join("default-home.txt"), "unknown\n").unwrap()
            }
            _ => {}
        }
        // A receipt survives missing or damaged notes. Without that evidence
        // the same bytes could belong to a copy (covered above).
        reader(&w, &side, &folder, "").tick().unwrap();
        draft(&w, &w.record(thread), "Already waiting");
        side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
        side.clock.turn(130.);
        for _ in 0..2 {
            reader(&w, &side, &folder, "").tick().unwrap();
            side.clock.turn(120.);
        }
        assert_eq!(sent(&side), 1);
        assert!(message(&side).contains("Already waiting"));
        assert_eq!(w.store.schema_version().unwrap(), 5);
    }
}

#[test]
fn a_receipts_write_failure_does_not_block_a_known_local_draft() {
    let w = scratch("roles-receipts-write");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let folder = "a".repeat(64);
    w.store.note_default_home(&folder).unwrap();
    std::fs::create_dir(w.store.state_dir.join("usage-answers.sqlite")).unwrap();
    let thread = fail(&side);
    let mut engine = reader(&w, &side, &folder, "");
    engine.tick().unwrap();
    draft(&w, &w.record(thread), "Keep this draft");
    side.clock.turn(130.);
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    engine.tick().unwrap();
    assert_eq!(sent(&side), 1);
    assert!(message(&side).contains("Keep this draft"));
    assert_eq!(w.store.schema_version().unwrap(), 5);
}

#[test]
fn a_busy_owner_read_can_be_retried_before_the_role_change() {
    let w = scratch("roles-receipts-read");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let folder = "a".repeat(64);
    w.store.note_default_home(&folder).unwrap();
    let thread = fail(&side);
    reader(&w, &side, &folder, "").tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Keep my time");
    w.store
        .postpone(&id, thread, &Value::Float(BASE + 3600.), BASE + 2., "gui")
        .unwrap();
    let reopened =
        car_store::Store::open(&w.store.state_dir, Arc::new(car_control::host::Probe)).unwrap();
    let receipts =
        rusqlite::Connection::open(w.store.state_dir.join("usage-answers.sqlite")).unwrap();
    receipts.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(reopened.bind_home(&folder, "").is_err());
    assert_eq!(reopened.schema_version().unwrap(), 5);
    receipts.execute_batch("ROLLBACK").unwrap();
    reopened.bind_home(&folder, "").unwrap();
    let row = reopened.get(&id).unwrap().unwrap();
    assert_eq!(row["home_key"], Value::from(folder.as_str()));
    assert_eq!(row["not_before"], Value::Float(BASE + 3600.));
    assert_eq!(backups(&w), 1);
}

#[test]
fn a_lock_cannot_hide_a_change_of_default_when_the_text_note_is_missing() {
    let w = scratch("roles-no-note");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    let thread = fail(&side);
    reader(&w, &side, &first, "").tick().unwrap();
    let id = w.record(thread);
    let receipts =
        rusqlite::Connection::open(w.store.state_dir.join("usage-answers.sqlite")).unwrap();
    receipts.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(w.store.bind_home("", &second).is_err());
    assert_eq!(w.store.schema_version().unwrap(), 5);
    receipts.execute_batch("ROLLBACK").unwrap();
    w.store.bind_home("", &second).unwrap();
    assert_eq!(
        w.store.get(&id).unwrap().unwrap()["home_key"],
        Value::from(first.as_str())
    );
    assert_eq!(backups(&w), 1);
}

#[test]
fn an_obsolete_receipt_does_not_name_a_restored_record() {
    let w = scratch("roles-obsolete");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    let thread = fail(&side);
    reader(&w, &side, &first, "").tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Private before restore");
    rusqlite::Connection::open(w.store.state_dir.join("usage-answers.sqlite"))
        .unwrap()
        .execute(
            "UPDATE default_records SET detected=detected-60 WHERE id=?",
            [&id],
        )
        .unwrap();
    w.store.note_default_home(&first).unwrap();
    w.store.bind_home(&second, &first).unwrap();
    assert_eq!(w.store.schema_version().unwrap(), 6);
    let row = w.store.get(&id).unwrap().unwrap();
    assert_eq!(w.store.default_owner(&row), None);
    side.clock.turn(130.);
    reader(&w, &side, &first, "").tick().unwrap();
    assert_eq!(sent(&side), 0);
}

#[test]
fn conflicting_rows_in_an_unknown_receipt_table_never_release_a_legacy_draft() {
    let w = scratch("roles-conflicting-receipts");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    let thread = fail(&side);
    reader(&w, &side, "", "").tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Legacy private draft");
    let db = rusqlite::Connection::open(w.store.state_dir.join("usage-answers.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE default_records(id TEXT, detected REAL, folder TEXT)")
        .unwrap();
    for folder in [&first, &second] {
        db.execute(
            "INSERT INTO default_records VALUES (?,?,?)",
            rusqlite::params![id, BASE + 1., folder],
        )
        .unwrap();
    }
    w.store.bind_home(&second, &first).unwrap();
    side.clock.turn(130.);
    reader(&w, &side, &first, "").tick().unwrap();
    assert_eq!(sent(&side), 0);
    assert_eq!(
        w.store.default_owner(&w.store.get(&id).unwrap().unwrap()),
        None
    );
}

#[test]
fn an_unrecognized_receipt_table_is_optional() {
    let w = scratch("roles-malformed-receipt");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let folder = "a".repeat(64);
    rusqlite::Connection::open(w.store.state_dir.join("usage-answers.sqlite"))
        .unwrap()
        .execute_batch("CREATE TABLE default_records(other TEXT)")
        .unwrap();
    let _ = fail(&side);
    let mut engine = reader(&w, &side, &folder, "");
    engine.tick().unwrap();
    side.clock.turn(130.);
    engine.tick().unwrap();
    assert_eq!(sent(&side), 1);
    assert_eq!(w.store.schema_version().unwrap(), 5);
}

fn backups(w: &World) -> usize {
    std::fs::read_dir(&w.store.state_dir)
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("state.v5-backup-")
        })
        .count()
}

fn ordinary(w: &World, side: &Side, folder: &str) -> Vec<String> {
    let mut engine = reader(w, side, folder, "");
    for thread in &side.own[..3] {
        side.sim.home().fail_usage(thread, BASE, BASE + 60.);
    }
    side.clock.turn(1.);
    engine.tick().unwrap();
    let ids: Vec<_> = side.own[..3].iter().map(|t| w.record(t)).collect();
    assert!(
        w.store
            .postpone(
                &ids[1],
                &side.own[1],
                &Value::Float(BASE + 3600.),
                BASE + 2.,
                "gui"
            )
            .unwrap()
            .0
    );
    w.store
        .cancel_interruption(&ids[2], BASE + 3., "gui")
        .unwrap();
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    for i in 0..16 {
        side.clock.turn(12.);
        if i == 7 {
            engine = reader(w, side, folder, "");
        }
        engine.tick().unwrap();
    }
    assert_eq!(sent(side), 1);
    assert_eq!(
        w.store.get(&ids[0]).unwrap().unwrap()["state"],
        Value::from("queued")
    );
    assert_eq!(
        w.store.get(&ids[1]).unwrap().unwrap()["not_before"],
        Value::Float(BASE + 3600.)
    );
    assert_eq!(
        w.store.get(&ids[2]).unwrap().unwrap()["state"],
        Value::from("cancelled")
    );
    ids
}

#[test]
fn one_home_keeps_the_original_state_until_a_second_is_watched() {
    let w = scratch("roles-one-home");
    let a = Side::at(&w.store.state_dir.join("a"), BASE);
    let first = "a".repeat(64);
    w.store.note_default_home(&first).unwrap();
    let ids = ordinary(&w, &a, &first);
    assert_eq!(w.store.schema_version().unwrap(), 5);
    assert_eq!(backups(&w), 0);
    for id in &ids {
        let row = w.store.get(id).unwrap().unwrap();
        assert_eq!(w.store.default_owner(&row).as_deref(), Some(first.as_str()));
    }
    let old = scratch("roles-bare");
    let same = Side::at(&old.store.state_dir.join("a"), BASE);
    assert_eq!(ordinary(&old, &same, ""), ids);
    assert!(std::fs::read(&w.store.path).unwrap() == std::fs::read(&old.store.path).unwrap());
    let b = Side::at(&w.store.state_dir.join("b"), BASE);
    let second = "b".repeat(64);
    for _ in 0..2 {
        reader(&w, &b, &first, &second).tick().unwrap();
        assert_eq!(w.store.schema_version().unwrap(), 6);
        reader(&w, &a, &first, "").tick().unwrap();
    }
    assert_eq!(backups(&w), 1);
    assert_eq!(w.store.schema_version().unwrap(), 6);
    for id in ids {
        let row = w.store.get(&id).unwrap().unwrap();
        assert_eq!(w.store.default_owner(&row).as_deref(), Some(first.as_str()));
    }
    assert_eq!(sent(&a), 1);
}
