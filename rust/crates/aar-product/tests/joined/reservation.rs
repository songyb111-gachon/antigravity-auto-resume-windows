//! run_relay.py:163-201 requires an existing store and a matching
//! reservation. Only the watcher can initialize or upgrade this file.
use crate::{
    app::*,
    evening::{Evening, RESET, Rig},
    native::patient,
};
use antigravity_io::relay::worker::Asked;
use antigravity_plugin::{Store, reservation::Native};
use app_antigravity::relay::{document::RecordClaim, worker::Evidence};
use rusqlite::Connection;
use std::{fs, time::Duration};

// Simulate a desktop read that cannot finish until the watcher can write.
// Joining the reader while still holding consent would wait out this timeout.
#[test]
fn slow_read_gives_back_the_writer_before_the_reader_returns() {
    struct Slow(std::path::PathBuf, std::sync::atomic::AtomicBool);
    impl antigravity_io::clock::Clock for Slow {
        fn wall(&self) -> f64 {
            let db = Connection::open(&self.0).unwrap();
            db.busy_timeout(Duration::from_secs(15)).unwrap();
            db.execute_batch("BEGIN IMMEDIATE")
                .expect("writer released during read");
            self.1.store(true, std::sync::atomic::Ordering::SeqCst);
            RESET + 60.
        }
        fn steady(&self) -> Duration {
            Duration::ZERO
        }
        fn sleep(&self, _: Duration) {}
    }
    let e = Evening::new("native-slow");
    let _rig = Rig::open(&e, "config");
    let root = &e.files.scene.root;
    let clock = Slow(root.join("config/state.sqlite"), false.into());
    let store = Native::new(root, Some(&e.files.home()), false, &clock);
    assert!(!store.under_lock(&own(), &mut |_| panic!("late evidence")));
    assert!(clock.1.load(std::sync::atomic::Ordering::SeqCst));
}

fn own() -> Asked {
    Asked {
        conversation: id(1).as_str().into(),
        text: format!("Continue\n{MARK}"),
        model: None,
        created_at: RESET + 60.,
        record_claim: Some(RecordClaim {
            record_id: "c3".repeat(32),
            claimed_at: RESET + 50.,
        }),
    }
}

#[test]
fn missing_or_damaged_state_never_gets_created_or_repaired() {
    let evening = Evening::new("native-damaged");
    let root = &evening.files.scene.root;
    let store = Native::new(
        root,
        Some(&evening.files.home()),
        true,
        evening.clock.as_ref(),
    );
    let path = root.join("config/state.sqlite");
    let refuse = || {
        assert!(!store.under_lock(&own(), &mut |_| panic!("bad state supplied evidence")));
        assert!(store.model(&own()).is_none());
    };
    refuse();
    assert!(!root.join("config").exists());
    drop(Rig::open(&evening, "config"));
    let good = fs::read(&path).unwrap();
    for sql in [
        "PRAGMA user_version=5",
        "PRAGMA user_version=7",
        "PRAGMA application_id=0",
        "ALTER TABLE interruptions RENAME COLUMN blocked_pool TO foreign_column",
        "DELETE FROM settings",
    ] {
        fs::write(&path, &good).unwrap();
        Connection::open(&path).unwrap().execute_batch(sql).unwrap();
        let before = fs::read(&path).unwrap();
        refuse();
        assert!(before == fs::read(&path).unwrap(), "{sql}");
    }
    fs::write(&path, b"broken").unwrap();
    refuse();
    assert_eq!(fs::read(path).unwrap(), b"broken");
}

// source.py:842-881 fingerprints the idle conversation. The standard
// owner cannot give store/plugclaims.py:69-81 the advanced ledger's yes.
#[test]
fn even_a_matching_plug_owner_needs_the_advanced_ledger() {
    let evening = Evening::new("native-record");
    evening.clock.set(RESET + 60.);
    let rig = Rig::open(&evening, "config");
    let root = &evening.files.scene.root;
    let store = Native::new(
        root,
        Some(&evening.files.home()),
        false,
        evening.clock.as_ref(),
    );
    let ask = own();
    let db = Connection::open(root.join("config/state.sqlite")).unwrap();
    db.execute(
        "INSERT INTO sqlite5_one_open_reservation VALUES (?, 'plug', ?, 1)",
        [&ask.conversation, &"c3".repeat(32)],
    )
    .unwrap();
    for expected in [None, Some(false)] {
        let mut called = false;
        patient(|| {
            store.under_lock(&ask, &mut |proof| {
                called = true;
                assert_eq!(
                    proof,
                    Evidence::Record {
                        attempted: None,
                        bound: Some(true),
                        permitted: expected,
                        still_bound: Some(true),
                    }
                );
                assert!(store.model(&ask).is_none());
            })
        });
        assert!(called);
        rig.store.set_enabled(false, RESET + 61.).unwrap();
    }
}

#[test]
fn a_trace_in_an_earlier_message_blocks_the_same_stop() {
    let e = Evening::new("native-trace");
    let mut talk = e.talk.borrow().clone();
    assert!(e.files.desktop().unmarked_stop(&talk.id, MARK).is_some());
    talk.steps[0].content = format!("Go on. {MARK}");
    fs::write(e.files.transcript(&talk.id), []).unwrap();
    e.files.put_lines(&talk, &talk.steps);
    assert!(e.files.desktop().unmarked_stop(&talk.id, MARK).is_none());
}
