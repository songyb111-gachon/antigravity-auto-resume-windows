//! Seat auditbugs (AUDIT-LEFT row 394, the residual): a hook that reads Codex's own databases lets the runtime's Gil go
//! while SQLite waits for Codex's lock, as CPython runs `sqlite3_step` - its busy wait included - with the GIL released.
//! Seat advgil let it go around the advanced state's busy wait and car-adv's pipe, child and network waits; a read of
//! Codex's `state_N.sqlite` (the sessions hook, the turns, lineage and conversation reads) still waited SQLite's whole
//! busy time (car-codex `sql::connect`, 3 s) holding the Gil, so every other capability's hook waited behind it.
//!
//! The proof is ordered, not timed: thread one holds the Gil and reads a database another connection holds an exclusive
//! lock on; thread two can lift that lock only from inside the Gil. Where the read's busy wait lets the Gil go, thread two
//! gets in, lifts the lock, and the read succeeds; where it holds the Gil, thread two waits until the read has given up
//! (SQLite's own busy time), and the read fails.

use std::sync::{Arc, mpsc};

use car_adv_machine::Gil;

fn codex_home(name: &str) -> std::path::PathBuf {
    let home =
        std::env::temp_dir().join(format!("car-v0627-auditbugs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a scratch Codex home");
    home
}

#[test]
fn a_read_of_codexs_database_lets_the_gil_go_while_codex_holds_its_lock() {
    let home = codex_home("codex-reads");
    let database = home.join("state_5.sqlite");
    let writer = rusqlite::Connection::open(&database).expect("the database");
    writer
        .execute_batch("CREATE TABLE t (n INTEGER); INSERT INTO t VALUES (1), (2);")
        .expect("its table");
    // Codex in the middle of a write: no reader gets a shared lock until it ends.
    writer.execute_batch("BEGIN EXCLUSIVE").expect("the lock");

    let gil = Arc::new(Gil::default());
    let (inside, entered) = mpsc::channel::<()>();
    let reader = {
        let (gil, home) = (gil.clone(), home.to_string_lossy().into_owned());
        std::thread::spawn(move || {
            gil.enter(|| {
                inside.send(()).unwrap();
                let connection = car_adv_codex::codex::turns::connect(
                    &car_codex::system::PolicyOs,
                    &home,
                    "state",
                    &[],
                )
                .map_err(|_| "no connection".to_owned())?;
                connection
                    .query_row("SELECT count(*) FROM t", [], |row| row.get::<_, i64>(0))
                    .map_err(|error| error.to_string())
            })
        })
    };
    entered.recv().unwrap();
    // Codex ends its write - from inside the Gil, which it can reach only while the read lets the Gil go.
    let lifted = {
        let gil = gil.clone();
        std::thread::spawn(move || gil.enter(|| writer.execute_batch("ROLLBACK").is_ok()))
    };
    assert!(lifted.join().unwrap(), "the lock was lifted");
    assert_eq!(
        reader.join().unwrap(),
        Ok(2),
        "the read waited SQLite's busy time holding the Gil, so the lock could not be lifted before it gave up"
    );
    let _ = std::fs::remove_dir_all(&home);
}
