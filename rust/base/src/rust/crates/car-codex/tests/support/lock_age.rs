//! Same main, new server, old lock directory. Only synthetic FILETIMEs and scratch files.
use super::{Backend, Stand, THREAD, main_path, row};
use std::{fs, os::windows::fs::MetadataExt, path::Path, sync::Arc};

pub fn check(home: &Path, engine: &str) {
    let home = home.join("restart");
    fs::create_dir(&home).unwrap();
    let folder = home.join("thread-writer-locks");
    let sessions = home.join("sessions");
    fs::create_dir(&sessions).unwrap();
    let db = rusqlite::Connection::open(home.join("state_5.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,source TEXT,thread_source TEXT,archived INTEGER,history_mode TEXT)").unwrap();
    let add = |id: &str, source: &str| {
        let path = sessions.join(format!("rollout-{id}.jsonl"));
        fs::write(&path, []).unwrap();
        db.execute(
            "INSERT INTO threads VALUES(?,?,?,'user',0,'paginated')",
            (id, path.to_str().unwrap(), source),
        )
        .unwrap();
        path
    };
    let here = add(THREAD, "vscode");
    let other_id = "0a1b2c3d-0001-7000-8000-000000000002";
    let other = add(other_id, "vscode");
    let cli = add("0a1b2c3d-0001-7000-8000-000000000003", "cli");
    let old = std::time::SystemTime::now();
    let fresh = old + std::time::Duration::from_secs(3600);
    let touch = |path: &Path, time| {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap()
    };
    touch(&cli, fresh);
    let started = fs::metadata(&cli).unwrap().last_write_time() as i64;
    let mut stand = Stand::new(
        vec![
            row(10, 1, &main_path("26.1215.5372.0"), 100, true),
            row(21, 10, engine, 120, false),
            row(20, 10, engine, started, false),
        ],
        &[20],
    );
    stand.signed_engines.push(engine.into());
    let stand = Arc::new(stand);
    let look = || {
        let mut backend = Backend::new(stand.clone(), &home.to_string_lossy(), engine, true, "1");
        let app = backend.recovery_identity(None).unwrap();
        backend.loaded(THREAD, &app).unwrap()
    };
    assert_eq!(look(), "unknown", "missing directory, CLI only");
    touch(&here, fresh);
    assert_eq!(look(), "unknown", "missing directory, desktop write");
    touch(&here, old);
    fs::create_dir(&folder).unwrap();
    assert_eq!(look(), "notLoaded", "restart, no open conversation");
    let mut same = Backend::new(stand.clone(), &home.to_string_lossy(), engine, true, "1");
    let app = same.recovery_identity(None).unwrap();
    assert_eq!(same.loaded(THREAD, &app).unwrap(), "notLoaded");
    assert_eq!(same.loaded(THREAD, &app).unwrap(), "notLoaded");
    touch(&other, fresh);
    let recheck = same.loaded(THREAD, &app).unwrap();
    touch(&other, old);
    db.execute_batch("ALTER TABLE threads RENAME TO unavailable")
        .unwrap();
    let unreadable = look();
    db.execute_batch("ALTER TABLE unavailable RENAME TO threads")
        .unwrap();
    assert_eq!(
        (recheck, unreadable),
        ("unknown", "unknown"),
        "new unlocked write, failed history lookup"
    );
    let kept = folder.join(format!("{other_id}.lock"));
    fs::write(&kept, []).unwrap();
    assert_eq!(look(), "notLoaded", "old leftover");
    touch(&other, fresh);
    assert_eq!(look(), "notLoaded", "kept lock");
    touch(&here, fresh);
    for owners in [
        vec![],
        vec![(21, 120)],
        vec![(20, started - 1)],
        vec![(20, started)],
    ] {
        stand.set_lock(&kept.to_string_lossy(), owners);
        assert_eq!(look(), "unknown", "this desktop wrote without a lock");
    }
    touch(&here, old);
    let next = add("0a1b2c3d-0001-7000-8000-000000000004", "vscode");
    touch(&next, fresh);
    assert_eq!(look(), "unknown", "another desktop conversation wrote");
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .access_mode(0x100)
        .custom_flags(0x02000000)
        .open(&folder)
        .unwrap()
        .set_modified(fresh)
        .unwrap();
    assert_eq!(look(), "notLoaded", "folder touched");
}
