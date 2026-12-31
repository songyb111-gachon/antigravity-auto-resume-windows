use super::*;

#[test]
fn whole_second_is_not_the_earliest_instant_of_completion() {
    let db = Connection::open_in_memory().unwrap();
    let rows = sql::query(&db, "SELECT 1700000000,1700000001", &[]).unwrap();
    assert_eq!(older_than(&rows, 1700000002.5, 1000).unwrap(), Some(false));
}

fn path(home: &std::path::Path) -> std::path::PathBuf {
    home.join("sessions").join(format!("rollout-{ID}.jsonl"))
}

const ID: &str = "90000000-0000-7000-8000-000000000001";
struct Home(std::path::PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn setup() -> (Home, LocalSource, Connection) {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "nu12-witness-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir(&root).unwrap();
    let home = Home(root);
    std::fs::create_dir(home.0.join("sessions")).unwrap();
    std::fs::write(path(&home.0), b"abc").unwrap();
    let state = Connection::open(home.0.join("state_1.sqlite")).unwrap();
    state
        .execute_batch(
            "CREATE TABLE threads(id,rollout_path,source,thread_source,archived,history_mode)",
        )
        .unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
            [ID, path(&home.0).to_str().unwrap()],
        )
        .unwrap();
    let source = LocalSource::new(
        Arc::new(crate::system::PolicyOs),
        home.0.to_str().unwrap(),
        None,
    )
    .unwrap();
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "PRAGMA temp_store=MEMORY;
        CREATE TABLE thread_turns(thread_id,started_at,completed_at,status,rollout_ordinal)",
    )
    .unwrap();
    db.execute(
        "INSERT INTO thread_turns VALUES(?,1700000000,1700000001,'failed',2)",
        [ID],
    )
    .unwrap();
    (home, source, db)
}

#[test]
fn recent_rollout_blocks_a_stable_old_head() {
    let (_home, source, db) = setup();
    let walk = source.observe_rollout(ID).unwrap();
    assert_eq!(
        source
            .documented_fresh(&db, ID, 60000, Some(&walk))
            .unwrap(),
        Some(false)
    );
}

#[test]
fn changes_during_or_after_a_walk_invalidate_the_snapshot() {
    for during in [true, false] {
        let (home, source, db) = setup();
        let change = || std::fs::write(path(&home.0), b"abcd").unwrap();
        let walk = source.observe_rollout(ID).unwrap();
        if during {
            change();
        }
        let proof = Some(walk).filter(|w| w.unchanged(&source, ID));
        if !during {
            change();
        }
        assert_eq!(
            source.documented_fresh(&db, ID, 0, proof.as_ref()).unwrap(),
            None
        );
    }
}

#[test]
fn same_size_rewrite_future_file_and_lost_state_are_unknown() {
    use std::time::{Duration, SystemTime};
    let (home, source, db) = setup();
    let rollout = std::fs::OpenOptions::new()
        .write(true)
        .open(path(&home.0))
        .unwrap();
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1700000000);
    rollout.set_modified(old).unwrap();
    let walk = source.observe_rollout(ID).unwrap();
    rollout.set_modified(old + Duration::from_secs(1)).unwrap();
    let proof = Some(walk).filter(|w| w.unchanged(&source, ID));
    assert_eq!(
        source.documented_fresh(&db, ID, 0, proof.as_ref()).unwrap(),
        None
    );
    rollout
        .set_modified(SystemTime::now() + Duration::from_secs(600))
        .unwrap();
    assert!(source.observe_rollout(ID).is_none());
    rollout.set_modified(old).unwrap();
    let walk = source.observe_rollout(ID).unwrap();
    let state = Connection::open(home.0.join("state_1.sqlite")).unwrap();
    state.execute_batch("DROP TABLE threads").unwrap();
    let proof = Some(walk).filter(|w| w.unchanged(&source, ID));
    assert_eq!(
        source.documented_fresh(&db, ID, 0, proof.as_ref()).unwrap(),
        None
    );
    assert!(source.observe_rollout(ID).is_none());
}

#[test]
fn only_a_followed_in_progress_turn_can_be_treated_as_cut_off() {
    let db = Connection::open_in_memory().unwrap();
    let check = |rows: &str| {
        let rows=sql::query(&db,&format!("SELECT column1 AS started_at,column2 AS completed_at,column3 AS status FROM (VALUES {rows})"),&[]).unwrap();
        older_than(&rows, 1700000010.0, 1000).unwrap()
    };
    assert_eq!(
        check("(1700000000,NULL,'inProgress'),(1700000003,1700000004,'failed')"),
        Some(true)
    );
    assert_eq!(
        check("(1700000000,NULL,'inProgress'),(1700000003,1700000009,'completed')"),
        Some(false)
    );
    assert_eq!(
        check("(1700000000,NULL,'inProgress'),(1700000003,NULL,'inProgress')"),
        None
    );
    assert_eq!(
        check("(1700000000,NULL,'failed'),(1700000003,1700000004,'failed')"),
        None
    );
    assert_eq!(
        check("(1700000003,NULL,'inProgress'),(1700000003,1700000004,'failed')"),
        None
    );
    assert_eq!(
        check("(1700000005,NULL,'inProgress'),(1700000003,1700000004,'failed')"),
        None
    );
    assert_eq!(
        check(
            "(1700000000,1700000009,'completed'),(1700000001,NULL,'inProgress'),(1700000003,1700000004,'failed')"
        ),
        Some(false)
    );
}

fn monotonic(source: &mut LocalSource) -> impl Fn(u64) + use<> {
    use std::sync::atomic::{AtomicU64, Ordering};
    let now = Arc::new(AtomicU64::new(100));
    let value = now.clone();
    source.clock = Some(Arc::new(move || value.load(Ordering::SeqCst) as f64));
    move |n| now.store(n, Ordering::SeqCst)
}

fn write_old(home: &Home, n: usize) {
    use std::time::{Duration, SystemTime};
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(path(&home.0))
        .unwrap();
    file.set_len(n as u64).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1700000001))
        .unwrap();
}

#[test]
fn a_changed_length_with_a_preserved_date_needs_a_new_interval() {
    let (home, mut source, db) = setup();
    let now = monotonic(&mut source);
    write_old(&home, 4);
    let fresh = || {
        source
            .documented_fresh(&db, ID, 5000, source.observe_rollout(ID).as_ref())
            .unwrap()
    };
    let _ = fresh();
    now(106);
    assert_eq!(fresh(), Some(true));
    write_old(&home, 8);
    assert_eq!(fresh(), Some(false));
    now(112);
    assert_eq!(fresh(), Some(true));
}

#[test]
fn waiting_during_the_walk_does_not_mature_a_first_observation() {
    let (home, mut source, db) = setup();
    let now = monotonic(&mut source);
    write_old(&home, 4);
    let early = source.observe_rollout(ID);
    now(110);
    assert_eq!(
        source
            .documented_fresh(&db, ID, 5000, early.as_ref())
            .unwrap(),
        Some(false)
    );
    assert_eq!(
        source
            .documented_fresh(&db, ID, 5000, source.observe_rollout(ID).as_ref())
            .unwrap(),
        Some(true)
    );
}

#[test]
fn ongoing_writes_and_a_reversed_clock_restart_the_wait() {
    let (home, mut source, db) = setup();
    let now = monotonic(&mut source);
    let fresh = || {
        source
            .documented_fresh(&db, ID, 5000, source.observe_rollout(ID).as_ref())
            .unwrap()
    };
    for t in 100..115 {
        now(t);
        write_old(&home, t as usize);
        assert_eq!(fresh(), Some(false));
    }
    now(120);
    assert_eq!(fresh(), Some(true));
    now(105);
    assert_ne!(fresh(), Some(true));
    now(111);
    assert_eq!(fresh(), Some(true));
}

#[test]
fn wall_steps_cannot_establish_monotonic_age() {
    use std::time::{Duration, SystemTime};
    let (home, mut source, db) = setup();
    let now = monotonic(&mut source);
    write_old(&home, 4);
    let wall = SystemTime::UNIX_EPOCH + Duration::from_secs(1700000100);
    let _ = source.observe_at(ID, wall);
    now(101);
    let jump = source.observe_at(ID, wall + Duration::from_secs(3600));
    assert_ne!(
        source
            .documented_fresh(&db, ID, 5000, jump.as_ref())
            .unwrap(),
        Some(true)
    );
    now(120);
    let back = source.observe_at(ID, wall);
    assert_ne!(
        source
            .documented_fresh(&db, ID, 5000, back.as_ref())
            .unwrap(),
        Some(true)
    );
}
