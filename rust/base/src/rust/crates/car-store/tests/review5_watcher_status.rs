//! The reference's trailing-newline exception and Rust's exact identifier are pinned together
//! in ScriptDiff.test_sign_in_length. Verify both persistence and reading here, including a
//! heartbeat left by an older writer. The BLOB truth test still follows the reference.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_machine::json::Value;
use car_store::session::Links;
use car_store::watcher::Beat;
use car_store::{Options, Store};

struct NoLinks;

impl Links for NoLinks {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
}

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-review5-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn store(folder: &Path) -> Store {
    Store::open_with(
        folder,
        Options {
            migrate: true,
            check: true,
            clock: Box::new(|| 1_764_000_000.0),
            links: Arc::new(NoLinks),
        },
    )
    .unwrap()
}

fn beat(sign_in: &str) -> Beat {
    Beat {
        pid: 5,
        session_id: "x".into(),
        started_at: Value::Float(1_764_000_000.0),
        ok: true,
        engine_state: "running".into(),
        code_version: "0.6.26".into(),
        usage: None,
        awake_since: Value::Null,
        memory_peak: Value::Null,
        sign_in: Value::from(sign_in),
        booted_at: Value::Null,
        homes: Value::Null,
    }
}

fn field(store: &Store, name: &str) -> Value {
    store
        .watcher_status()
        .unwrap()
        .unwrap()
        .get(name)
        .cloned()
        .unwrap()
}

#[test]
fn only_a_complete_sign_in_is_stored_and_read() {
    let folder = scratch("sign-in");
    let opened = store(&folder);
    opened
        .heartbeat(1_764_000_000.0, &beat("0123456789abcdef\n"))
        .unwrap();
    assert_eq!(field(&opened, "sign_in"), Value::Null);
    let db = rusqlite::Connection::open(folder.join("state.sqlite")).unwrap();
    let stored: Option<String> = db
        .query_row("SELECT sign_in FROM watcher_status", [], |r| r.get(0))
        .unwrap();
    assert_eq!(stored, None);
    db.execute(
        "UPDATE watcher_status SET sign_in=?",
        ["0123456789abcdef\n"],
    )
    .unwrap();
    assert_eq!(field(&opened, "sign_in"), Value::Null);
    opened
        .heartbeat(1_764_000_001.0, &beat("0123456789abcdef"))
        .unwrap();
    assert_eq!(field(&opened, "sign_in"), Value::from("0123456789abcdef"));
    drop((db, opened));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_blob_last_tick_ok_reads_true_as_bool_of_bytes() {
    let folder = scratch("blob");
    let opened = store(&folder);
    opened
        .heartbeat(1_764_000_000.0, &beat("0123456789abcdef"))
        .unwrap();
    let other = rusqlite::Connection::open(folder.join("state.sqlite")).unwrap();
    other
        .execute("UPDATE watcher_status SET last_tick_ok=x'01'", [])
        .unwrap();
    drop(other);
    let read = field(&opened, "last_tick_ok");
    drop(opened);
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(read, Value::Bool(true));
}
