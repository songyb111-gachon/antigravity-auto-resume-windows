//! Drive two independent file and helper publications through the stdio fixture.
use super::sqlite::*;
use super::*;
use car_codex::documented::LiveProbe;
use std::time::{Duration, Instant, SystemTime};

fn insert(home: &Path, g: u32, n: i64) {
    let db = rusqlite::Connection::open(file(home, kind("history").unwrap(), g)).unwrap();
    db.execute(
        "INSERT INTO thread_turns VALUES(?,?,'completed',NULL,?,?,?,NULL)",
        rusqlite::params![ID, turn(n), BASE + 2 * n, BASE + 2 * n + 1, START + n - 1],
    )
    .unwrap();
}

pub(super) fn run() {
    let world = super::super::World::new("nu12");
    let home = world.0.join("home");
    let exe = world.0.join("bin/codex.exe");
    for g in [1, 2] {
        create(&home, g, "completed", None, 1);
    }
    std::fs::write(home.join("mode"), "1").unwrap();
    let rollout = home.join("sessions").join(format!("rollout-{ID}.jsonl"));
    std::fs::OpenOptions::new()
        .write(true)
        .open(&rollout)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(BASE as u64))
        .unwrap();
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            let calls = || {
                std::fs::read_to_string(home.join("calls"))
                    .unwrap_or_default()
                    .lines()
                    .filter(|line| *line == "thread/items/list")
                    .count()
            };
            // The first look has been taken: on a loaded machine that is later than any fixed wait.
            let end = Instant::now() + Duration::from_secs(60);
            while calls() == 0 && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(50));
            }
            std::thread::sleep(Duration::from_secs(2));
            for n in 2..=3 {
                let before = calls();
                insert(&home, 2, n);
                std::fs::write(&rollout, format!("change-{n}")).unwrap();
                let end = Instant::now() + Duration::from_secs(30);
                while calls() == before && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(50));
                }
                std::thread::sleep(Duration::from_millis(750));
                insert(&home, 1, n);
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        LiveProbe.measure_lag(
            Arc::new(Clock::default()),
            home.to_str().unwrap(),
            exe.to_str().unwrap(),
            "test",
            ID,
            SystemTime::now(),
            0,
        )
    });
    assert_eq!(result.reason, None, "{result:?}");
    assert!(result.false_fresh >= 2, "{result:?}");
    for message in result.messages {
        assert!(message.file_start_ms.unwrap() < message.list_start_ms.unwrap());
        assert!(message.file_end_ms.unwrap() < message.list_end_ms.unwrap());
    }
    assert!(!format!("{result:?}").contains(ID));
    assert!(!documented::on());
}
