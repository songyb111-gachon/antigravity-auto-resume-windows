//! These checks run in fixr5_helper, whose executable can also serve as a scratch stdio engine.
use car_codex::documented::{self, Reader, Scope, Tables};
use car_codex::{Error, Result, pairing, paths::kind};
use car_machine::{json::Value, pyval};
#[cfg(feature = "soak-probe")]
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
#[cfg(feature = "soak-probe")]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

const ID: &str = super::THREAD;
mod script;
pub(super) use script::server;
use script::{Clock, PRIVATE, file};
mod compare;
mod lag_case;
mod probe;
mod sqlite;
#[cfg(feature = "soak-probe")]
mod watch_case;

pub(super) fn run() {
    // The live comparison never needs the switch.
    documented::set_on(false);
    lag_case::run();
    probe::run();
    let world = super::World::new("nu12");
    let home = world.0.join("home");
    let engine = world.0.join("bin/codex.exe");
    let clock = Arc::new(Clock::default());
    let now = |t| clock.0.store(t, Ordering::SeqCst);
    let mode = |s| std::fs::write(home.join("mode"), s).unwrap();
    let count = |s: &str| {
        std::fs::read_to_string(home.join("calls"))
            .unwrap_or_default()
            .lines()
            .filter(|v| *v == s)
            .count()
    };
    let reader = Reader::new(
        clock.clone(),
        home.to_str().unwrap(),
        engine.to_str().unwrap(),
        "test",
    );
    let scope = Scope {
        threads: vec![ID.into()],
        after: None,
        newest: None,
    };
    let read = || reader.tables(kind("queue").unwrap(), &scope);
    documented::set_on(false);
    assert!(read().is_err());
    assert_eq!(count("start"), 0);
    documented::set_on(true);
    #[cfg(feature = "soak-probe")]
    watch_case::run();
    let other = Scope {
        threads: vec!["90000000-0000-7000-8000-000000000002".into()],
        ..Scope::default()
    };
    assert!(reader.tables(kind("state").unwrap(), &scope).is_err());
    assert_eq!(count("start"), 0);
    mode("ask");
    read().unwrap();
    assert_eq!(count("refused"), 1);
    assert_eq!(pairing::own_pids().len(), 1);
    now(59);
    read().unwrap();
    assert_eq!(count("start"), 1);
    now(119);
    read().unwrap();
    assert_eq!(count("end"), 1, "helper still open at idle deadline");
    assert_eq!(count("start"), 2);
    let sent = count("thread/queue/list");
    mode("refuse");
    for t in [120, 121, 122, 181, 182, 301, 302] {
        now(t);
        let error = read().unwrap_err();
        assert_eq!(error, Error::unavailable());
        assert!(!format!("{error:?} {error}").contains(PRIVATE));
        assert_eq!(
            count("thread/queue/list") - sent,
            match t {
                120 => 1,
                121 => 2,
                122 | 181 => 3,
                182 | 301 => 4,
                _ => 5,
            }
        );
        if t <= 122 {
            assert_eq!(count("start"), 2);
        }
    }
    mode("ok");
    reader.tables(kind("queue").unwrap(), &other).unwrap();
    now(541);
    assert!(read().is_err());
    assert_eq!(count("thread/queue/list") - sent, 6);
    now(542);
    mode("ok");
    read().unwrap();
    drop(reader);
    assert_eq!(count("start"), count("end"));
    assert!(pairing::own_pids().is_empty());
    let fresh = || {
        Reader::new(
            clock.clone(),
            home.to_str().unwrap(),
            engine.to_str().unwrap(),
            "test",
        )
    };
    let timer = fresh();
    mode("late");
    let sent = count("thread/queue/list");
    let started = std::time::Instant::now();
    let late = timer.tables(kind("queue").unwrap(), &scope);
    assert!(late.is_err());
    let took = started.elapsed();
    assert!((19..=21).contains(&took.as_secs()), "{took:?}");
    assert_eq!(count("thread/queue/list") - sent, 2);
    mode("large");
    timer.tables(kind("queue").unwrap(), &scope).unwrap();
    drop(timer);
    let bad = fresh();
    mode("home");
    for _ in 0..3 {
        assert!(bad.tables(kind("queue").unwrap(), &scope).is_err());
    }
    let starts = count("start");
    mode("ok");
    assert!(bad.tables(kind("queue").unwrap(), &other).is_err());
    assert_eq!(starts, count("start"));
    now(602);
    bad.tables(kind("queue").unwrap(), &other).unwrap();
    drop(bad);
    for fault in ["home", "os", "dies", "cut", "oversize", "malformed"] {
        mode(fault);
        let reader = fresh();
        let before = count("thread/queue/list");
        let result = reader.tables(kind("queue").unwrap(), &scope);
        assert_eq!(result.unwrap_err(), Error::unavailable(), "{fault}");
        let asked = match fault {
            "home" | "os" => 0,
            "dies" => 2,
            _ => 1,
        };
        assert_eq!(count("thread/queue/list") - before, asked, "{fault}");
        assert_eq!(
            pairing::own_pids().len(),
            usize::from(fault == "malformed"),
            "{fault}"
        );
        drop(reader);
        assert!(pairing::own_pids().is_empty());
    }
    assert!(!format!("{:?}", car_codex::appserver::SAID.lock().unwrap()).contains(PRIVATE));
    // Advance only the waiting worker's clock. Nobody ever calls tables again.
    clock.1.store(true, Ordering::SeqCst);
    mode("ok");
    let idle = fresh();
    idle.tables(kind("queue").unwrap(), &scope).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !pairing::own_pids().is_empty() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        pairing::own_pids().is_empty(),
        "no further read should be necessary to close"
    );
    drop(idle);
    drop(world);
    compare::cases();
    documented::set_on(false);
}
