//! What every repeat check of a window is as a program: what it was asked, each action in a process of its own on a desktop
//! of its own, and the verdict. Not libtest's: a window is never shown by a program that did not understand what it was asked.
//!
//! `CAR_REPEAT_ONLY` names actions, `CAR_REPEAT_JOBS` how many at once (a runner's processors where CI is set, else one),
//! `CAR_REPEAT_TIMES` N and `CAR_REPEAT_SEED` the order.
#![allow(dead_code)]

use std::sync::Mutex;

use crate::meter;
use crate::windows::Found;

/// The arguments, without what `cargo test` hands every test program.
pub fn asked() -> Vec<String> {
    let known = [
        "--nocapture",
        "--test-threads=1",
        "--quiet",
        "-q",
        "--exact",
    ];
    let all = std::env::args().skip(1);
    all.filter(|arg| !known.contains(&arg.as_str())).collect()
}

/// Every action asked for by `one`, which starts it in a process of its own and answers what that ended with.
pub fn every(
    what: &str,
    names: impl Iterator<Item = &'static str>,
    one: impl Fn(&str) -> std::io::Result<i32> + Sync,
) -> i32 {
    let waiting = Mutex::new(names.filter(|name| meter::wanted(name)).collect::<Vec<_>>());
    let failed = Mutex::new(Vec::new());
    let processors = std::thread::available_parallelism().map_or(1, usize::from) as u64;
    let alone = if std::env::var_os("CI").is_some() {
        processors
    } else {
        1
    };
    std::thread::scope(|scope| {
        for _ in 0..meter::asked("CAR_REPEAT_JOBS", alone) {
            scope.spawn(|| {
                loop {
                    let Some(name) = waiting.lock().unwrap().pop() else {
                        return;
                    };
                    let ended = one(name);
                    if !matches!(ended, Ok(0)) {
                        failed.lock().unwrap().push(format!("{name} {ended:?}"));
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    println!("{what}: failed {failed:?}");
    i32::from(!failed.is_empty())
}

/// What was read and what is wrong, said; the program's own answer.
pub fn verdict(found: &Found, more: Vec<String>) -> i32 {
    println!("{}", found.told());
    let wrong = found.kept.iter().chain(&more);
    for line in wrong.clone() {
        println!("    WRONG {}: {line}", found.name);
    }
    i32::from(wrong.count() > 0)
}
