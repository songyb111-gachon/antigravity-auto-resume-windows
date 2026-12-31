//! A missing generation and a failed open both say UNAVAILABLE in the report.
use super::*;
use crate::system::Platform;
use rusqlite::Connection;
struct Home(std::path::PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
impl Home {
    fn new(populated: bool) -> Self {
        let home = Self(crate::schema::mkdtemp("car-read-check-").unwrap());
        let state = Connection::open(home.0.join("state_1.sqlite")).unwrap();
        state
            .execute_batch(
                "CREATE TABLE threads(id,rollout_path,source,thread_source,archived,history_mode)",
            )
            .unwrap();
        if populated {
            state
                .execute_batch("INSERT INTO threads(id) VALUES(1)")
                .unwrap();
        }
        home
    }
    fn checks(&self) -> Map {
        let (mut checks, absent) = inspect(self.0.to_str().unwrap(), |path| {
            Platform::new().resolve(path)
        });
        add(&mut checks, absent, true, || [PASS; 2]);
        checks
    }
}
#[test]
fn missing_in_populated_home() {
    let home = Home::new(true);
    let checks = home.checks();
    for kind in ["history", "queue"] {
        assert_eq!(
            checks[format!("{kind}_schema").as_str()],
            Value::from(UNAVAILABLE)
        );
        assert_eq!(
            checks.get(format!("documented_{kind}_read").as_str()),
            Some(&Value::from(PASS))
        );
    }
}
#[test]
fn empty_home_does_not_switch() {
    let checks = Home::new(false).checks();
    assert_eq!(checks["history_schema"], Value::from(NOT_APPLICABLE));
    assert_eq!(checks["queue_schema"], Value::from(UNAVAILABLE));
    assert!(!checks.contains_key("documented_history_read"));
    assert!(!checks.contains_key("documented_queue_read"));
}
#[test]
fn busy_and_damaged_files_do_not_switch() {
    let home = Home::new(true);
    let queue = Connection::open(home.0.join("queue_1.sqlite")).unwrap();
    queue
        .execute_batch("CREATE TABLE queued_items(id,thread_id,payload_json); BEGIN EXCLUSIVE")
        .unwrap();
    std::fs::write(home.0.join("thread_history_1.sqlite"), b"broken").unwrap();
    let checks = home.checks();
    for kind in ["queue", "history"] {
        assert_eq!(
            checks[format!("{kind}_schema").as_str()],
            Value::from(UNAVAILABLE)
        );
        assert!(!checks.contains_key(format!("documented_{kind}_read").as_str()));
    }
}

#[test]
fn ordinary_and_disabled_checks_open_each_existing_file_once() {
    let home = Home::new(true);
    for spec in &crate::paths::DB_KINDS[1..] {
        let file = home.0.join(format!("{}1.sqlite", spec.prefix));
        let db = Connection::open(file).unwrap();
        for (table, columns) in spec.tables {
            db.execute_batch(&format!("CREATE TABLE {table}({})", columns.join(",")))
                .unwrap();
        }
    }
    for enabled in [false, true] {
        let mut opens = 0;
        let (mut checks, absent) = inspect(home.0.to_str().unwrap(), |path| {
            opens += 1;
            Some(path.into())
        });
        assert_eq!(opens, 3);
        for (db, _) in READ_CHECKS {
            assert_eq!(checks[db], Value::from(PASS));
        }
        let before = checks.clone();
        add(&mut checks, absent, enabled, || panic!("schema requested"));
        assert_eq!(checks, before);
    }
}

#[test]
fn unreadable_or_newer_empty_state_does_not_authorize_absence() {
    let home = Home::new(true);
    let db = Connection::open(home.0.join("state_2.sqlite")).unwrap();
    for sql in [
        "CREATE TABLE threads(id)",
        "DROP TABLE threads; CREATE TABLE threads(id,rollout_path,source,thread_source,archived,history_mode)",
    ] {
        db.execute_batch(sql).unwrap();
        let checks = home.checks();
        for (_, key) in READ_CHECKS {
            assert!(!checks.contains_key(key));
        }
    }
}
