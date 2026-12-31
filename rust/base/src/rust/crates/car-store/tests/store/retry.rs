use super::*;

fn waiting(name: &str) -> (PathBuf, Store, String) {
    let home = scratch(name);
    let store = Store::open_with(&home, pinned(false)).unwrap();
    store.set_enabled(true, NOW).unwrap();
    store
        .register(&record(0, "server_5xx"), NOW, &Register::default())
        .unwrap();
    (home, store, key(0))
}

#[test]
fn retries_never_create_a_second_history() {
    let (home, store, id) = waiting("no-receipt");
    for at in [NOW + 1.0, NOW + 2.0] {
        assert!(store.request_retry_now(&id, at, "gui").unwrap().0);
        assert!(store.retried_at(&id, at).unwrap());
    }
    assert!(!store.retried_at(&id, NOW + 1.0).unwrap());
    assert!(!home.join("usage-answers.sqlite").exists());
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn gate_refresh_does_not_invent_another_would_send() {
    let (home, store, id) = waiting("gates");
    let gates = car_policy::classify::gates::Vector::default();
    store.request_retry_now(&id, NOW, "gui").unwrap();
    store.record_gates(&id, &gates, NOW).unwrap();
    assert!(
        !store
            .record_would_send(&id, &gates, NOW, NOW + 5.0)
            .unwrap()
    );
    assert!(store.retried_at(&id, NOW).unwrap());
    assert!(!store.retried_at(&id, NOW + 5.0).unwrap());
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn rescheduling_is_not_another_click() {
    let (home, store, id) = waiting("ordinary");
    let at = NOW + 1.25;
    store.request_retry_now(&id, at, "gui").unwrap();
    drop(store);
    let side = home.join("usage-answers.sqlite");
    if side.is_file() {
        std::fs::remove_file(side).unwrap();
    }
    let db = rusqlite::Connection::open(home.join("state.sqlite")).unwrap();
    db.execute_batch("DELETE FROM events").unwrap();
    db.execute("UPDATE interruptions SET next_retry_at=?", [at + 20.0])
        .unwrap();
    drop(db);
    let store = Store::open_with(&home, pinned(false)).unwrap();
    assert!(!store.retried_at(&id, at + 20.0).unwrap());
    assert!(store.retried_at(&id, at).unwrap());
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn unavailable_receipts_do_not_block_a_retry() {
    let (home, store, id) = waiting("blocked");
    std::fs::create_dir(home.join("usage-answers.sqlite")).unwrap();
    assert!(store.request_retry_now(&id, NOW, "gui").unwrap().0);
    assert!(store.retried_at(&id, NOW).unwrap());
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn unavailable_receipts_do_not_block_a_usage_answer() {
    let (home, store, id) = waiting("unavailable");
    std::fs::create_dir(home.join("usage-answers.sqlite")).unwrap();
    assert!(store.ask_usage_check(&id, NOW, "retry_now").unwrap());
    assert!(!store.usage_check_done(&id, NOW, NOW).unwrap());
    store
        .usage_answered(&id, NOW, NOW, "usage_available")
        .unwrap();
    assert!(store.usage_check_asked(&id).is_none());
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn busy_receipt_commit_does_not_block_the_answer() {
    let (home, store, id) = waiting("reader");
    let db = rusqlite::Connection::open(home.join("usage-answers.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE answers(id TEXT PRIMARY KEY, token TEXT NOT NULL); BEGIN; SELECT * FROM answers").unwrap();
    assert!(store.ask_usage_check(&id, NOW, "retry_now").unwrap());
    store.usage_not_checked(&id, NOW, "busy").unwrap();
    assert!(store.usage_check_asked(&id).is_none());
    drop((store, db));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_usage_answer_must_not_destroy_the_proof_of_removal() {
    let (home, store, id) = waiting("shared-receipts");
    let folder = "a".repeat(64);
    store
        .save_watched_folders([(folder.as_str(), "extra", true)])
        .unwrap();
    let path = home.join("usage-answers.sqlite");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[0] = 0;
    std::fs::write(&path, &bytes).unwrap();
    assert!(store.watched_folders().is_err());
    assert!(store.ask_usage_check(&id, NOW, "retry_now").unwrap());
    assert!(!store.usage_check_done(&id, NOW, NOW).unwrap());
    store
        .usage_answered(&id, NOW, NOW, "usage_available")
        .unwrap();
    assert!(store.usage_check_asked(&id).is_none());
    assert!(store.watched_folders().is_err());
    assert!(std::fs::read(&path).unwrap() == bytes);
    bytes[0] = b'S';
    std::fs::write(path, bytes).unwrap();
    assert_eq!(
        store.watched_folders().unwrap(),
        [(folder, "extra".into(), true)]
    );
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_truncated_sqlite_header_is_not_an_empty_list_of_homes() {
    let (home, store, id) = waiting("truncated-receipts");
    store
        .save_watched_folders([("a".repeat(64).as_str(), "extra", true)])
        .unwrap();
    let path = home.join("usage-answers.sqlite");
    let mut header = std::fs::read(&path).unwrap();
    header.truncate(64);
    std::fs::write(&path, &header).unwrap();
    assert!(store.ask_usage_check(&id, NOW, "retry_now").unwrap());
    store.usage_not_checked(&id, NOW, "busy").unwrap();
    assert!(store.usage_check_asked(&id).is_none());
    assert_eq!(std::fs::read(path).unwrap(), header);
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}
