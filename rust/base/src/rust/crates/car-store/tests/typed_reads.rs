use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use car_machine::domain::newtypes::{HomeKey, InterruptionId, ThreadId};
use car_machine::domain::states::RecordState;
use car_machine::json::{Map, Str, Value};
use car_machine::lax::Fault;
use car_store::records::Register;
use car_store::session::Links;
use car_store::{Error, Kind, Store};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const OTHER: &str = "0a1b2c3d-0001-7000-8000-000000000002";
const NOW: f64 = 1_700_000_100.0;

struct NoLinks;
impl Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("car-v0629-r3-{name}-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn detection(id: &str, thread: &str, ordinal: i64) -> Map {
    let mut row = Map::new();
    for (name, value) in [
        ("thread_id", Value::from(thread)),
        (
            "turn_id",
            Value::from(format!("0a1b2c3d-0002-7000-8000-{ordinal:012}")),
        ),
        ("completed_at", Value::Float(110.0)),
        ("started_at", Value::Float(105.0)),
        ("ordinal", Value::from(ordinal)),
        ("interruption_id", Value::from(id)),
        ("reset_at", Value::Null),
        ("limit_type", Value::lit("x")),
        ("uncertain", Value::Bool(false)),
        ("category", Value::lit("server_5xx")),
    ] {
        row.insert(Str::lit(name), value);
    }
    row
}

#[test]
fn typed_reads_equal_scalar_reads_and_release_the_snapshot() {
    let home = Scratch::new("typed-reads");
    let store = Store::open(&home.0, Arc::new(NoLinks)).unwrap();
    let first = "a".repeat(64);
    let second = "b".repeat(64);
    store.set_enabled(true, NOW).unwrap();
    for (id, thread, ordinal) in [(&second, OTHER, 2), (&first, THREAD, 1)] {
        assert!(
            store
                .register(
                    &detection(id, thread, ordinal),
                    NOW,
                    &Register::new(RecordState::WaitingReset)
                )
                .unwrap()
        );
    }
    let ids = [
        InterruptionId::new(Str::new(&second)),
        InterruptionId::lit("missing"),
        InterruptionId::new(Str::new(&first)),
        InterruptionId::new(Str::new(&second)),
    ];
    let threads = [
        ThreadId::lit(OTHER),
        ThreadId::lit(THREAD),
        ThreadId::lit(OTHER),
    ];
    let before = store.read_facts(&ids, &threads).unwrap();
    for (id, row) in ids.iter().zip(before.records) {
        assert_eq!(
            row.map(|record| record.into_row()),
            store.get(id.as_text().as_str().unwrap()).unwrap()
        );
    }
    assert_eq!(before.thread_enabled, vec![true, true, true]);
    let expected = store
        .records_in(&["waiting_reset".to_owned()], Some(""))
        .unwrap();
    let typed = store
        .records_with(&[RecordState::WaitingReset], Some(&HomeKey::lit("")))
        .unwrap();
    assert_eq!(
        typed
            .into_iter()
            .map(|row| row.into_row())
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(
        store.settings_facts().unwrap().into_row(),
        store.settings().unwrap()
    );

    let writer = Store::open(&home.0, Arc::new(NoLinks)).unwrap();
    writer
        .set_thread_enabled(OTHER, false, "gui", Some(NOW))
        .unwrap();
    writer.set_enabled(false, NOW + 1.0).unwrap();
    assert_eq!(
        store.read_facts(&ids, &threads).unwrap().thread_enabled,
        vec![false, true, false]
    );
    assert!(!store.settings_facts().unwrap().enabled);

    let raw = rusqlite::Connection::open(home.0.join("state.sqlite")).unwrap();
    raw.execute_batch("ALTER TABLE interruptions ADD COLUMN extra TEXT")
        .unwrap();
    for error in [
        store.record(&ids[0]).unwrap_err(),
        store
            .records_with(&[RecordState::WaitingReset], None)
            .unwrap_err(),
        store.read_facts(&ids, &threads).unwrap_err(),
    ] {
        assert_eq!(error.kind(), Some(Kind::RecordSchemaMismatch));
        assert_eq!(error.message(), "Invalid record schema");
    }
}

#[test]
fn exact_usage_request_reads_follow_each_file_change() {
    let home = Scratch::new("keyed-usage");
    let store = Store::open(&home.0, Arc::new(NoLinks)).unwrap();
    let id = "a".repeat(64);
    let asked = || store.usage_check_asked(&id);
    assert_eq!(asked(), None);
    assert!(store.ask_usage_check(&id, NOW, "retry").unwrap());
    assert_eq!(asked(), Some(NOW));
    let file = home.0.join("usage-checks").join(&id);
    std::fs::write(&file, "1_700_000_148.5\x1crescan").unwrap();
    assert_eq!(asked(), Some(1_700_000_148.5));
    assert_eq!(
        store.usage_checks_asked(NOW).unwrap().get(id.as_str()),
        Some(&Value::Float(1_700_000_148.5))
    );
    std::fs::write(&file, "1__7").unwrap();
    assert_eq!(asked(), Some(0.0));
    assert!(store.usage_check_taken(&id).is_some());
    assert_eq!(asked(), None);
    std::fs::create_dir(&file).unwrap();
    assert_eq!(asked(), Some(0.0));
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(home.0.join("usage-checks").join(id.to_uppercase()), "12").unwrap();
    assert_eq!(asked(), None);
    assert!(store.usage_checks_asked(NOW).unwrap().is_empty());
}

#[test]
fn keyed_usage_requests_respect_folder_and_entry_link_refusals() {
    struct LinkFlags(AtomicU8);
    impl Links for LinkFlags {
        fn is_symlink(&self, path: &Path) -> bool {
            match self.0.load(Ordering::Relaxed) {
                1 => path.file_name().is_some_and(|name| name == "usage-checks"),
                2 => path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.len() == 64 && name.bytes().all(|byte| byte == b'a')),
                _ => false,
            }
        }
    }
    let home = Scratch::new("keyed-usage-links");
    let links = Arc::new(LinkFlags(AtomicU8::new(0)));
    let store = Store::open(&home.0, links.clone()).unwrap();
    let id = "a".repeat(64);
    assert!(store.ask_usage_check(&id, NOW, "retry").unwrap());
    assert_eq!(store.usage_check_asked(&id), Some(NOW));
    for flag in [1, 2] {
        links.0.store(flag, Ordering::Relaxed);
        assert_eq!(store.usage_check_asked(&id), None);
        assert!(store.usage_checks_asked(NOW).unwrap().is_empty());
    }
    links.0.store(0, Ordering::Relaxed);
    assert_eq!(store.usage_check_asked(&id), Some(NOW));
}

#[test]
fn typed_faults_preserve_public_classes_and_messages() {
    for class in [
        "StoreError",
        "UpgradePending",
        "StateFromNewerVersion",
        "RecordSchemaMismatch",
        "ValueError",
    ] {
        let fault = Fault::of(class, "kept message");
        let error = Error::from(fault.clone());
        assert_eq!(error.fault(), Some(fault));
        assert_eq!(error.class(), class);
        assert_eq!(error.message(), "kept message");
    }
}
