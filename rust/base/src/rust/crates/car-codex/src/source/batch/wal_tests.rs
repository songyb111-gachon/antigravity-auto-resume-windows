//! Real writer, fresh scalar reader and a reader suspended between two observations.
use super::*;
use std::path::PathBuf;

const A: &str = "0a1b2c3d-0001-7000-8000-00000000000a";
const B: &str = "0a1b2c3d-0001-7000-8000-00000000000b";
const UPDATE: &str = "UPDATE thread_history_projection_state SET next_rollout_byte_offset=-1";
const OFFSETS: &str = "SELECT p.next_rollout_byte_offset,w.pos
    FROM wanted w JOIN thread_history_projection_state p ON p.thread_id=w.key";

struct Home(PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn setup(tag: &str) -> (Home, LocalSource, PathBuf, Connection) {
    let home = Home(std::env::temp_dir().join(format!("car-wal-{}-{tag}", std::process::id())));
    std::fs::create_dir(&home.0).unwrap();
    std::fs::create_dir(home.0.join("sessions")).unwrap();
    let state = Connection::open(home.0.join("state_5.sqlite")).unwrap();
    state.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path,source,thread_source,archived,history_mode)").unwrap();
    let path = home.0.join("thread_history_1.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
        CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id);
        CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json);
        CREATE TABLE thread_history_projection_state(thread_id TEXT PRIMARY KEY,next_rollout_byte_offset);
        CREATE TABLE filler(x)").unwrap();
    for id in [A, B] {
        let file = home.0.join("sessions").join(format!("rollout-{id}.jsonl"));
        std::fs::write(&file, b"{}\n").unwrap();
        state
            .execute(
                "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
                (id, file.to_str().unwrap()),
            )
            .unwrap();
        db.execute(
            "INSERT INTO thread_history_projection_state VALUES(?,3)",
            [id],
        )
        .unwrap();
    }
    let source = LocalSource::new(
        Arc::new(crate::system::PolicyOs),
        home.0.to_str().unwrap(),
        None,
    )
    .unwrap();
    (home, source, path, db)
}

fn checkpoint(db: &Connection, mode: &str) {
    let (busy, frames, done): (i64, i64, i64) = db
        .query_row(&format!("PRAGMA wal_checkpoint({mode})"), [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    assert_eq!(busy, 0);
    assert_eq!(frames, done);
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Change {
    Insert,
    Update,
    Delete,
    Spill,
    Passive,
    Truncate,
    Restart,
    Vacuum,
    Replace,
    Rollback,
    BackToWal,
    Exclusive,
    Close,
}

fn compare(change: Change) {
    use Change::*;
    let (_home, source, path, db) = setup(&format!("{change:?}"));
    if change == Insert {
        db.execute(
            "DELETE FROM thread_history_projection_state WHERE thread_id=?",
            [B],
        )
        .unwrap();
    }
    let ids = [A.to_owned(), B.to_owned()];
    let mut proof = Rows::default();
    proof
        .get(&mut ReadBatch::new(&source), "history", &ids, OFFSETS)
        .unwrap();
    assert!(proof.rows.contains_key(B), "{change:?} did not prefetch");
    let mut observations = source.projections(&ids);
    let first = observations.next().unwrap().unwrap();
    assert_eq!(first, source.projection(A).unwrap());
    assert_eq!(first.get("fresh"), Some(&Value::Bool(true)));

    let mut writer = Some(db);
    let db = writer.as_ref().unwrap();
    let wal = path.with_extension("sqlite-wal");
    let shm = path.with_extension("sqlite-shm");
    match change {
        Insert => {
            db.execute(
                "INSERT INTO thread_history_projection_state VALUES(?,3)",
                [B],
            )
            .unwrap();
        }
        Update => db.execute_batch(UPDATE).unwrap(),
        Delete => {
            db.execute(
                "DELETE FROM thread_history_projection_state WHERE thread_id=?",
                [B],
            )
            .unwrap();
        }
        Spill => {
            let before = wal.metadata().unwrap().len();
            db.execute_batch("PRAGMA cache_size=4; BEGIN IMMEDIATE")
                .unwrap();
            db.execute_batch(UPDATE).unwrap();
            db.execute_batch(
                "WITH RECURSIVE x(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM x WHERE i<100)
                             INSERT INTO filler SELECT randomblob(3000) FROM x",
            )
            .unwrap();
            assert!(wal.metadata().unwrap().len() > before);
        }
        Passive => checkpoint(db, "PASSIVE"),
        Truncate => {
            checkpoint(db, "TRUNCATE");
            assert_eq!(wal.metadata().unwrap().len(), 0);
        }
        Restart => {
            let old = std::fs::read(&wal).unwrap();
            checkpoint(db, "PASSIVE");
            db.execute_batch(UPDATE).unwrap();
            let new = std::fs::read(&wal).unwrap();
            assert_ne!(old[16..24], new[16..24]);
        }
        Vacuum => db.execute_batch("VACUUM").unwrap(),
        Replace => {
            checkpoint(db, "TRUNCATE");
            let next = path.with_extension("next");
            std::fs::copy(&path, &next).unwrap();
            drop(writer.take());
            car_platform::files::replace(&next, &path).unwrap();
            let db = Connection::open(&path).unwrap();
            db.execute_batch(UPDATE).unwrap();
            writer = Some(db);
        }
        Rollback | BackToWal => {
            db.execute_batch("PRAGMA journal_mode=DELETE").unwrap();
            assert!(!wal.exists() && !shm.exists());
            if change == BackToWal {
                db.execute_batch("PRAGMA journal_mode=WAL").unwrap();
            }
            db.execute_batch(UPDATE).unwrap();
            assert_eq!(wal.exists(), change == BackToWal);
        }
        Exclusive | Close => {
            drop(writer.take());
            assert!(!wal.exists() && !shm.exists());
            if change == Exclusive {
                let db = Connection::open(&path).unwrap();
                db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE")
                    .unwrap();
                db.execute_batch(UPDATE).unwrap();
                db.execute_batch("COMMIT").unwrap();
                writer = Some(db);
            }
            assert!(Stamp::read(&source, "history").is_none());
        }
    }
    assert_eq!(
        proof.current(&source, "history"),
        matches!(change, Passive | Spill),
        "{change:?}"
    );
    let second = observations.next().unwrap().unwrap();
    assert_eq!(second, source.projection(B).unwrap(), "{change:?}");
    let fresh = match change {
        Update | Restart | Replace | Rollback | BackToWal => Value::Bool(false),
        Delete | Exclusive => Value::Null,
        _ => Value::Bool(true),
    };
    assert_eq!(second.get("fresh"), Some(&fresh), "{change:?}");
    assert!(observations.next().is_none());
    drop(writer);
}

#[test]
fn the_next_item_sees_each_commit_but_no_uncommitted_spill() {
    for case in [
        Change::Insert,
        Change::Update,
        Change::Delete,
        Change::Spill,
    ] {
        compare(case);
    }
}

#[test]
fn checkpoints_restarts_and_vacuum_agree_with_the_scalar_reader() {
    for case in [
        Change::Passive,
        Change::Truncate,
        Change::Restart,
        Change::Vacuum,
    ] {
        compare(case);
    }
}

#[test]
fn a_replacement_or_a_change_of_journal_mode_loses_the_old_rows() {
    for case in [Change::Replace, Change::Rollback, Change::BackToWal] {
        compare(case);
    }
}

#[test]
fn the_last_close_and_exclusive_mode_leave_no_usable_index() {
    for case in [Change::Close, Change::Exclusive] {
        compare(case);
    }
}

fn saved_index(db: Connection, shm: &Path) -> Vec<u8> {
    // Save the index while no writer is changing it. Only modify copies after closing SQLite.
    checkpoint(&db, "TRUNCATE");
    let (_, copies) = car_platform::files::mapped_header(shm).unwrap();
    let bytes: Vec<_> = copies
        .into_iter()
        .flatten()
        .flat_map(u32::to_ne_bytes)
        .collect();
    drop(db);
    bytes
}

#[test]
fn refuse_missing_torn_or_ambiguous_files_before_prefetch() {
    let (_home, source, path, db) = setup("refuse");
    let stamp = || Stamp::read(&source, "history");
    let shm = path.with_extension("sqlite-shm");
    let wal = path.with_extension("sqlite-wal");
    let journal = path.with_extension("sqlite-journal");
    assert!(stamp().is_some());
    let bytes = saved_index(db, &shm);
    std::fs::write(&wal, []).unwrap();
    assert!(stamp().is_none());
    std::fs::write(&shm, &bytes[..95]).unwrap();
    assert!(stamp().is_none());
    for offsets in [&[48][..], &[12, 60], &[0, 48], &[40, 88]] {
        let mut bad = bytes.clone();
        for &at in offsets {
            bad[at] ^= 1;
        }
        std::fs::write(&shm, bad).unwrap();
        assert!(stamp().is_none(), "{offsets:?}");
    }
    std::fs::write(&shm, bytes).unwrap();
    assert!(stamp().is_some());
    std::fs::write(&journal, []).unwrap();
    assert!(stamp().is_none());
    std::fs::remove_file(journal).unwrap();
    std::fs::remove_file(&wal).unwrap();
    assert!(stamp().is_none());
    std::fs::write(wal, []).unwrap();
    let mut data = std::fs::read(&path).unwrap();
    for pair in [[1, 2], [2, 1], [3, 3]] {
        data[18..20].copy_from_slice(&pair);
        std::fs::write(&path, &data).unwrap();
        assert!(stamp().is_none());
    }
}

#[test]
fn a_second_name_for_any_of_the_three_files_prevents_reuse() {
    let (_home, source, path, db) = setup("linked");
    let shm = path.with_extension("sqlite-shm");
    let wal = path.with_extension("sqlite-wal");
    let stamp = || Stamp::read(&source, "history");
    assert!(stamp().is_some());
    std::fs::write(&shm, saved_index(db, &shm)).unwrap();
    std::fs::write(&wal, []).unwrap();
    assert!(stamp().is_some());
    let alias = path.with_extension("alias");
    for linked in [&shm, &wal, &path] {
        std::fs::hard_link(linked, &alias).unwrap();
        assert!(stamp().is_none());
        std::fs::remove_file(&alias).unwrap();
    }
}

#[test]
fn one_listing_picks_the_same_two_generations_as_independent_reads() {
    let (home, source, _, _db) = setup("pair");
    for name in [
        "state_0005.sqlite",
        "state_10.sqlite",
        "thread_history_002.sqlite",
        "thread_history_00002.sqlite",
        "thread_history_\u{0661}0.sqlite",
        "state_999999999999999999999999.sqlite",
    ] {
        std::fs::write(home.0.join(name), []).unwrap();
        assert_eq!(
            newest_pair(&source).unwrap(),
            ["history", "state"].map(|kind| source.discover(kind).unwrap().unwrap())
        );
    }
}
