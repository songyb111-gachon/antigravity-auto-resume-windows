//! Run LocalSource unchanged on the fixture, then on the next generation,
//! a test-only copy of each in-memory table. No access to the live home.
use super::sqlite::*;
use super::*;
use car_codex::{
    LocalSource,
    documented::{After, Need, require},
    paths::DB_KINDS,
    system::PolicyOs,
};
use car_policy::settings::os::Os;
use rusqlite::Connection;
use std::collections::BTreeSet;
use std::sync::atomic::AtomicUsize;

// Count path resolution and link probes on the same good generations, with and without
// a reader. Every LocalSource database open first resolves its path through this Os.
#[derive(Default)]
struct Probes {
    resolved: AtomicUsize,
    links: AtomicUsize,
}
impl Os for Probes {
    fn is_symlink(&self, path: &Path) -> bool {
        self.links.fetch_add(1, Ordering::SeqCst);
        PolicyOs.is_symlink(path)
    }
    fn is_junction(&self, path: &Path) -> bool {
        self.links.fetch_add(1, Ordering::SeqCst);
        PolicyOs.is_junction(path)
    }
    fn normcase(&self, path: &[u16]) -> Vec<u16> {
        PolicyOs.normcase(path)
    }
    fn abspath(&self, path: &[u16]) -> Vec<u16> {
        PolicyOs.abspath(path)
    }
    fn resolve(&self, path: &[u16]) -> std::result::Result<Vec<u16>, &'static str> {
        self.resolved.fetch_add(1, Ordering::SeqCst);
        PolicyOs.resolve(path)
    }
}

#[derive(Default)]
struct Counter(AtomicUsize);
impl Tables for Counter {
    fn tables(&self, _: &'static car_codex::paths::Kind, _: &Scope) -> Result<Connection> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(Error::unavailable())
    }
}

fn source(home: &Path) -> LocalSource {
    LocalSource::new(Arc::new(PolicyOs), home.to_str().unwrap(), None).unwrap()
}

fn reads(s: &LocalSource, n: i64) -> Vec<(&'static str, String)> {
    let since = Value::from(BASE);
    let now = Value::from(BASE + 86400);
    let no = BTreeSet::new();
    let t = turn(n);
    let ordinal = Value::from(START + n - 1);
    let ids = [ID.to_string()];
    let mut got = Vec::new();
    macro_rules! read {
        ($method:ident($($arg:expr),*))=>{
            got.push((stringify!($method),format!("{:?}",s.$method($($arg),*).unwrap())))
        }
    }
    read!(taken(ID, &no, None));
    read!(gone(ID));
    read!(chain(ID, true, None));
    read!(turn_chain(ID));
    read!(turn_places(ID));
    read!(owner(Some(ID), None));
    read!(owner_of(ID));
    read!(rollout_path(ID));
    read!(eligibility(ID, true, None, None, None));
    read!(identity(ID));
    got.push((
        "identities",
        format!("{:?}", s.identities([ID].into_iter())),
    ));
    read!(project_key(ID));
    read!(task_facts(ID, true, true));
    read!(newer_than_engine(ID, &no, &Value::Null));
    read!(written_by(ID, &no));
    got.push(("rescan_evidence", s.rescan_evidence(ID, &t).into()));
    read!(reset_hint(ID, &t));
    read!(failure_snapshot(ID, &t));
    read!(latest(ID));
    read!(latest_failures(&since, &no, true, true));
    read!(passed_over(&since, &since, true, &no, None, None));
    read!(passed_over_remembered(&since, &since, &no));
    read!(watch_skips(&since, &since, &no));
    got.push(("owners_looked_up", s.owners_looked_up().to_string()));
    read!(stalled_turns(&since, &Value::from(60), &now));
    read!(turn_progress(ID, &t));
    read!(turn_item_counts(ID, &t));
    read!(turn_markers(ID, &t, &[MARK.into(), SECOND.into()]));
    read!(marker_presence(ID, MARK));
    read!(marker_presence(ID, SECOND));
    read!(marker_rows(ID, MARK));
    read!(marker_rows(ID, SECOND));
    read!(queued_rows(ID, MARK));
    read!(queued_rows(ID, SECOND));
    read!(queue_row(ID, OUR, MARK));
    read!(foreign_queued(ID, MARK));
    read!(projection(ID));
    let projected = s.projection(ID).unwrap();
    assert_eq!(projected["table"], Value::Bool(false));
    assert_eq!(projected["fresh"], Value::Null);
    got.push((
        "projections",
        format!("{:?}", s.projections(&ids).collect::<Vec<_>>()),
    ));
    read!(activity(&ids, &now, &Value::from(3600), &since));
    read!(activity_with_stat(
        &ids,
        &now,
        &Value::from(3600),
        &since,
        &|_| panic!()
    ));
    // File and directory observations, not reads of the tables: the files
    // in each generation exist but their names and timestamps must differ.
    let written = s.written().unwrap();
    assert!(written.state_written.is_some() && written.history_written.is_some());
    for k in DB_KINDS {
        assert!(s.resolve(k.name).unwrap().starts_with(k.prefix));
    }
    got.push(("cloud_tasks", format!("{:?}", s.cloud_tasks())));
    got.push((
        "history_sample",
        s.history_sample([ID].into_iter()).is_some().to_string(),
    ));
    if n > 0 {
        read!(progress(ID, &ordinal));
        read!(progress_after(ID, &ordinal, Some(&t)));
        read!(later_turns(ID, &ordinal, MARK));
        read!(later_turns_after(ID, &ordinal, Some(&t), MARK));
    }
    assert!(!format!("{got:?}").contains(PRIVATE));
    got
}

fn compare(home: &Path, reader: &Reader, g: u32, status: &str, tag: Option<&str>, n: i64) {
    create(home, g, status, tag, n);
    std::fs::write(home.join("mode"), g.to_string()).unwrap();
    let count = Arc::new(Counter::default());
    let probes = Arc::new(Probes::default());
    let original = LocalSource::new(probes.clone(), home.to_str().unwrap(), None)
        .unwrap()
        .with_documented(Some(count.clone()));
    let expected = reads(&original, n);
    assert_eq!(count.0.load(Ordering::SeqCst), 0);
    if g == 1 {
        let control = Arc::new(Probes::default());
        let plain = LocalSource::new(control.clone(), home.to_str().unwrap(), None).unwrap();
        assert_eq!(expected, reads(&plain, n));
        assert!(control.resolved.load(Ordering::Relaxed) > 0);
        assert_eq!(
            probes.resolved.load(Ordering::Relaxed),
            control.resolved.load(Ordering::Relaxed)
        );
        assert_eq!(
            probes.links.load(Ordering::Relaxed),
            control.links.load(Ordering::Relaxed)
        );
        assert!(!home.join("calls").exists());
    }
    let t = turn(n);
    let observation = original.turn_observation(ID, &t, MARK);
    let after = (n > 0).then(|| After {
        turn_id: t.clone(),
        ordinal: START + n - 1,
    });
    let mut scope = Scope {
        threads: vec![ID.into()],
        after: None,
        newest: None,
    };
    let first = turn(1);
    let later = original
        .later_turns_after(ID, &Value::from(START), Some(&first), MARK)
        .unwrap();
    let progress = original
        .progress_after(ID, &Value::from(START), Some(&first))
        .unwrap();
    for spec in DB_KINDS.iter().filter(|spec| spec.name != "state") {
        scope.after = if spec.name == "history" {
            after.clone()
        } else {
            None
        };
        let db = reader.tables(spec, &scope).unwrap();
        for (table, columns) in spec.tables {
            let all = car_codex::sql::columns(&db, table).unwrap();
            assert_eq!(all, *columns);
            for row in car_codex::sql::query(&db, &format!("SELECT * FROM {table}"), &[]).unwrap() {
                assert!(!format!("{row:?}").contains(PRIVATE));
            }
        }
        assert!(!format!("{db:?}").contains(PRIVATE));
        if spec.name == "queue" {
            assert!(require(&db, Need::QueueId(OUR)).is_ok());
            assert!(require(&db, Need::QueueId(FOREIGN)).is_err());
            assert!(require(&db, Need::QueueFingerprint).is_err());
            assert!(original.queued_fingerprints(ID, MARK).unwrap()[0].contains_key("words_hash"));
            assert_eq!(
                db.query_row(
                    "SELECT count(*) FROM queued_items WHERE id IS NULL AND payload_json='{}'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                1
            );
        }
        if spec.name == "history" && n > 0 {
            assert!(require(&db, Need::After(after.as_ref().unwrap())).is_ok());
            assert_eq!(
                db.query_row("SELECT count(*) FROM thread_turns", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                1
            );
            if n == 1 {
                assert!(require(&db, Need::StoredOrdinals).is_ok());
            }
        }
        copy(&db, &file(home, spec, g + 1));
    }
    let reduced = source(home);
    let actual = reads(&reduced, n);
    for (left, right) in expected.iter().zip(&actual) {
        assert_eq!(left, right, "{status} {tag:?} {n}");
    }
    assert_eq!(expected.len(), actual.len());
    if n > 0 {
        // Item order is deliberately not a required column.
        assert!(observation.is_ok());
        assert!(reduced.turn_observation(ID, &t, MARK).is_err());
    } else {
        assert_eq!(observation, reduced.turn_observation(ID, &t, MARK));
    }
    if n > 1 {
        // A second, nonempty suffix. Compare the SQL answers for order and
        // identity even though a made position differs in storage class.
        scope.after = Some(After {
            turn_id: first.clone(),
            ordinal: START,
        });
        let history = kind("history").unwrap();
        let db = reader.tables(history, &scope).unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM thread_turns", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            n
        );
        assert!(require(&db, Need::StoredOrdinals).is_err());
        copy(&db, &file(home, history, g + 2));
        let got = reduced
            .later_turns_after(ID, &Value::from(START), Some(&first), MARK)
            .unwrap();
        assert_eq!(later.len(), (n - 1) as usize);
        assert_eq!(got.len(), later.len());
        for (file, row) in later.into_iter().zip(got) {
            assert!(matches!(row["ordinal"], Value::Float(_)));
            assert!(pyval::eq(&Value::Object(file), &Value::Object(row)));
        }
        assert_eq!(
            reduced
                .progress_after(ID, &Value::from(START), Some(&first))
                .unwrap(),
            progress
        );
    }
}

fn copy(db: &Connection, path: &Path) {
    assert_eq!(
        db.query_row("PRAGMA query_only", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    db.execute_batch("PRAGMA query_only=OFF").unwrap();
    db.execute("VACUUM INTO ?", [path.to_str().unwrap()])
        .unwrap();
}

pub(super) fn cases() {
    let world = super::super::World::new("nu12");
    let home = world.0.join("home");
    let exe = world.0.join("bin/codex.exe");
    let reader = Reader::new(
        Arc::new(Clock::default()),
        home.to_str().unwrap(),
        exe.to_str().unwrap(),
        "test",
    );
    let mut g = 1;
    for (status, n) in [
        ("completed", 0),
        ("completed", 1),
        ("interrupted", 1),
        ("inProgress", 1),
        ("hook", 1),
        ("hook", 2),
        ("inProgress", 2),
        ("completed", 300),
    ] {
        compare(&home, &reader, g, status, None, n);
        g += 3;
    }
    for (code, _) in car_policy::classify::failures::CODES {
        compare(
            &home,
            &reader,
            g,
            "failed",
            Some(&format!(r#""{code}""#)),
            1,
        );
        g += 3;
    }
    compare(
        &home,
        &reader,
        g,
        "failed",
        Some(r#"{"httpConnectionFailed":{"httpStatusCode":403,"retryAfterSeconds":42}}"#),
        1,
    );
    // A full walk could not fit the page cap. Neither scoped question
    // touches the old turn with a marker quoted in an agent message.
    g += 3;
    create(&home, g, "completed", None, 701);
    std::fs::write(home.join("mode"), g.to_string()).unwrap();
    let spec = kind("history").unwrap();
    Connection::open(file(&home, spec, g))
        .unwrap()
        .execute(
            "UPDATE thread_items SET item_type='agentMessage',item_json=? WHERE turn_id=?",
            [
                format!(r#"{{"id":"bad","type":"agentMessage","text":"{MARK}"}}"#),
                turn(1),
            ],
        )
        .unwrap();
    let calls = || {
        std::fs::read_to_string(home.join("calls"))
            .unwrap()
            .lines()
            .filter(|s| s.ends_with("/list"))
            .count()
    };
    for (after, newest, rows, budget) in [
        (
            Some(After {
                turn_id: turn(700),
                ordinal: START + 699,
            }),
            None,
            2,
            7,
        ),
        (None, Some(1), 1, 6),
    ] {
        let before = calls();
        let db = reader
            .tables(
                spec,
                &Scope {
                    threads: vec![ID.into()],
                    after,
                    newest,
                },
            )
            .unwrap();
        assert_eq!(calls() - before, budget);
        assert_eq!(
            db.query_row("SELECT count(*) FROM thread_turns", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            rows
        );
    }
    drop(reader);
    assert!(pairing::own_pids().is_empty());
    println!("SQLite and documented reads agree for all mapped questions");
}
