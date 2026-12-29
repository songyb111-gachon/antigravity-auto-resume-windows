//! Test support: one side of the relay's protocol as a process of its own, which can be ended after any step.
//! `side relay root=.. stop=.. [halt=Step] [code=0] [wait=0]`, `side watch root=.. out=.. first=1 count=100 threads=8 most=300
//! [halt=Step] [id=..]`.
#[path = "../../tests/world/mod.rs"]
mod world;
use antigravity_io::clock::SystemClock;
use antigravity_io::nonce;
use antigravity_io::relay::{Folders, Step, watcher::Watcher, worker::Relay};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use world::{Yes, a_wait, draft, marker};

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let said: HashMap<&str, &str> = words
        .iter()
        .filter_map(|word| word.split_once('='))
        .collect();
    let root = PathBuf::from(said["root"]);
    let number = |name: &str, otherwise: u64| {
        said.get(name)
            .map_or(otherwise, |word| word.parse().expect("a number"))
    };
    let folders = Folders::open(&root.join("relay")).expect("folders");
    let halt = said.get("halt").copied();
    let halted = root.join(said.get("signal").copied().unwrap_or("halted"));
    let full = said.contains_key("full");
    // Stand still for ever after the step: the test then ends this process by its number.
    let told = move |step: Step| {
        if halt == Some(format!("{step:?}").as_str()) {
            fs::write(&halted, format!("{step:?}")).expect("halted");
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }
    };
    let mut ground = Yes::new(&root);
    ground.child_code = number("code", 0) as i64;
    ground.child_wait_ms = number("wait", 0);
    if words.first().is_some_and(|role| role == "relay") {
        let stop = AtomicBool::new(false);
        let relay = Relay::new(&folders, &ground, &SystemClock, "0.1.4", &stop).telling(&told);
        let ends = PathBuf::from(said["stop"]);
        std::thread::scope(|threads| {
            threads.spawn(|| {
                while !ends.exists() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                stop.store(true, Ordering::SeqCst);
            });
            relay.serve();
        });
        return;
    }
    let (first, count, most) = (number("first", 1), number("count", 1), number("most", 300));
    let out = Mutex::new(fs::File::create(said["out"]).expect("out"));
    let next = AtomicU64::new(first);
    let key = ground.home_key();
    std::thread::scope(|threads| {
        for _ in 0..number("threads", 1) {
            threads.spawn(|| {
                loop {
                    let one = next.fetch_add(1, Ordering::SeqCst);
                    if one >= first + count {
                        return;
                    }
                    let id = said
                        .get("id")
                        .map_or_else(|| nonce().expect("an id"), |id| (*id).to_owned());
                    let mark = marker(one);
                    let wait = if count == 1 || full {
                        most as f64 / 1000.0
                    } else {
                        a_wait(one, most)
                    };
                    let watcher = Watcher::new(&folders, &SystemClock).telling(&told);
                    let end = match watcher.publish(
                        draft(&folders, &key, &id, &mark),
                        Some(true),
                        wait,
                    ) {
                        Ok(waiting) => waiting.finish(),
                        Err(end) => end,
                    };
                    writeln!(out.lock().expect("out"), "{id} {mark} {}", end.text()).expect("out");
                }
            });
        }
    });
}
