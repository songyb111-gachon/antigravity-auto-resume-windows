use super::*;
use std::{os::windows::fs::OpenOptionsExt, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum By {
    Journal,
    State,
    Advanced,
}

pub(super) fn check(by: By, long: bool, root: &Path, e: &Evening, row: &Value) {
    let asked = Asked {
        conversation: row["conversation_id"].as_str().unwrap().into(),
        text: row["text"].as_str().unwrap().into(),
        created_at: row["created_at"].as_f64().unwrap(),
        model: None,
        record_claim: None,
    };
    // The watcher keeps an open handle. Use the same committed claim on a separate file.
    let copy = root.join("probe");
    let config = copy.join("config");
    fs::create_dir_all(&config).unwrap();
    fs::copy(
        root.join("config/state.sqlite"),
        config.join("state.sqlite"),
    )
    .unwrap();
    let store = Native::new(&copy, Some(&e.files.home()), true, e.clock.as_ref());
    let block: Box<dyn Send> = match by {
        By::Journal => {
            let path = config.join("state.sqlite-journal");
            let file = fs::File::options()
                .write(true)
                .create_new(true)
                .share_mode(7)
                .open(&path)
                .unwrap();
            // std::fs::remove_file can unlink immediately with POSIX semantics.
            drop(
                fs::File::options()
                    .read(true)
                    .share_mode(7)
                    .custom_flags(0x0400_0000)
                    .open(&path)
                    .unwrap(),
            );
            // Some Windows versions can still list a delete-pending name.
            assert!(fs::File::open(path).is_err());
            Box::new(file)
        }
        By::State => Box::new(
            fs::File::options()
                .read(true)
                .share_mode(0)
                .open(config.join("state.sqlite"))
                .unwrap(),
        ),
        By::Advanced => {
            fs::create_dir_all(config.join("advanced")).unwrap();
            let db = Connection::open(config.join("advanced/advanced.sqlite")).unwrap();
            db.execute_batch(
                "CREATE TABLE records(thread_id, state);
                BEGIN EXCLUSIVE; INSERT INTO records VALUES ('elsewhere', 'waiting')",
            )
            .unwrap();
            Box::new(db)
        }
    };
    let (short, limit) = if by == By::Advanced {
        (300, 1000)
    } else {
        (200, 3000)
    };
    let (done, wait) = std::sync::mpsc::channel();
    thread::scope(|scope| {
        let release = scope.spawn(move || {
            let delay = Duration::from_millis(if long { 30000 } else { short });
            let still_held = wait.recv_timeout(delay).is_ok();
            drop(block);
            still_held
        });
        let began = Instant::now();
        let mut grants = 0;
        let locked = store.under_lock(&asked, &mut |_| {
            assert!(matches!(store.model(&asked), Some(Model::Ordinary)));
            grants += 1;
        });
        let elapsed = began.elapsed();
        let _ = done.send(());
        let held = release.join().unwrap();
        assert_eq!(
            (locked, grants, held),
            (!long, usize::from(!long), long),
            "{by:?} {elapsed:?}"
        );
        if long {
            // Allow scheduling and SQLite's last sleep, but no second wait budget.
            assert!(
                elapsed >= Duration::from_millis(limit - 100)
                    && elapsed < Duration::from_millis(limit + 1500),
                "{by:?} {elapsed:?}"
            );
        }
    });
}

macro_rules! blocked {
    ($test:ident, $by:ident, $long:literal) => {
        #[test]
        fn $test() {
            start(Scene::Blocked(By::$by, $long));
        }
    };
}

blocked!(journal_removed, Journal, false);
blocked!(state_released, State, false);
blocked!(advanced_released, Advanced, false);
blocked!(journal_timeout, Journal, true);
blocked!(state_timeout, State, true);
blocked!(advanced_timeout, Advanced, true);
