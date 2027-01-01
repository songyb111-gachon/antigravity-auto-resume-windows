//! Both ends at once, each a process of its own, over many requests that are withdrawn just when they are taken. Every start
//! of the child is counted: never two for one request, never one for a request that was called not started.
mod world;
use antigravity_io::clock::{Clock, SystemClock};
use antigravity_io::relay::Folders;
use app_antigravity::relay::{Meaning, Outcome};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use world::*;

struct Sides {
    scene: Scene,
    folders: Folders,
    running: Vec<Own>,
}
impl Sides {
    fn new(name: &str) -> Self {
        let scene = Scene::new(name);
        Self {
            folders: scene.folders(),
            scene,
            running: Vec::new(),
        }
    }
    fn word(&self, name: &str, file: &str) -> String {
        format!("{name}={}", self.scene.root.join(file).display())
    }
    fn relay(&mut self) {
        let words = [
            "relay".to_owned(),
            self.word("root", ""),
            self.word("stop", "stop"),
        ];
        self.up(start(&program("side"), &words));
    }
    fn python(&self, role: &str, words: &[String]) -> Own {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/python/side.py");
        let mut all: Vec<String> = ["-I", "-B"].map(str::to_owned).to_vec();
        all.push(script.display().to_string());
        all.push(reference().display().to_string());
        all.push(role.to_owned());
        all.push(self.scene.root.display().to_string());
        all.extend_from_slice(words);
        start(&include!("../../python.in"), &all)
    }
    fn python_relay(&mut self) {
        let words = [
            program("counter").display().to_string(),
            self.scene.root.join("stop").display().to_string(),
        ];
        let relay = self.python("relay", &words);
        self.up(relay);
    }
    /// Until the new process's heartbeat is there.
    fn up(&mut self, child: Own) {
        let pid = u64::from(child.id());
        self.running.push(child);
        until("a heartbeat", 90, || {
            let status = self.folders.status(|| SystemClock.wall());
            status.identity().is_some_and(|own| own.pid == pid)
        });
    }
    fn watch(&self, first: u64, count: u64, most: u64) -> Own {
        let words = [
            "watch".to_owned(),
            self.word("root", ""),
            self.word("out", "out"),
            format!("first={first}"),
            format!("count={count}"),
            format!("most={most}"),
            "threads=4".to_owned(),
        ];
        start(&program("side"), &words)
    }
    fn full(&self, out: &str, count: usize, threads: u32) -> Own {
        start(
            &program("side"),
            &[
                "watch".to_owned(),
                self.word("root", ""),
                self.word("out", out),
                "most=25000".to_owned(),
                "full=1".to_owned(),
                format!("count={count}"),
                format!("threads={threads}"),
            ],
        )
    }
    fn python_watch(&self, first: u64, count: u64, most: u64) -> Own {
        let out = self.scene.root.join("out").display().to_string();
        self.python(
            "watch",
            &[out, first.to_string(), count.to_string(), most.to_string()],
        )
    }
    /// Wait for the watcher, end the relays, and hold every end against the starts. How often each end was seen.
    fn settle(mut self, mut watcher: Own, count: usize) -> BTreeMap<String, usize> {
        assert!(watcher.wait().expect("the watcher").success());
        // What was withdrawn last must have had its chance to be sent all the same.
        std::thread::sleep(Duration::from_millis(500));
        fs::write(self.scene.root.join("stop"), "").expect("stop");
        for relay in &mut self.running {
            assert!(relay.wait().expect("a relay").success());
        }
        let out = fs::read_to_string(self.scene.root.join("out")).expect("out");
        let mut ends = BTreeMap::new();
        for line in out.lines() {
            let mut words = line.split(' ');
            let (_, mark, end) = (words.next(), words.next().unwrap(), words.next().unwrap());
            let starts = self.scene.starts(mark);
            let meaning = match end {
                "withdrawn" => Meaning::NotStarted,
                other => Outcome::from_receipt(other).expect("an end").meaning(),
            };
            assert!(starts.len() <= 1, "{line}: started {} times", starts.len());
            match meaning {
                Meaning::NotStarted => assert!(starts.is_empty(), "{line}, and it was started"),
                Meaning::Accepted => assert_eq!(starts.len(), 1, "{line}, and it was not"),
                Meaning::Unclear => {}
            }
            for given in starts {
                assert_eq!(given, format!("{CONVERSATION}\n{}", text(mark)));
            }
            *ends.entry(end.to_owned()).or_insert(0) += 1;
        }
        assert_eq!(ends.values().sum::<usize>(), count);
        println!("{ends:?}");
        ends
    }
}

/// The published program's folder, read-only: this checkout unless a test run names another.
fn reference() -> PathBuf {
    std::env::var_os("ANTIGRAVITY_REFERENCE").map_or_else(
        || PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../..")),
        PathBuf::from,
    )
}
fn both(ends: &BTreeMap<String, usize>, least: usize) {
    for end in ["sent", "withdrawn"] {
        assert!(
            ends.get(end).copied().unwrap_or(0) >= least,
            "{end}: {ends:?}"
        );
    }
}

/// Preserve the original churn workload. Delivery is tested separately without intentional withdrawals.
const AMONG_TWO: usize = 160;

#[test]
fn two_rust_relays_with_full_waits_deliver_every_request() {
    let mut sides = Sides::new("update-two");
    sides.relay();
    sides.relay();
    let watcher = sides.full("out", 16, 2);
    let ends = sides.settle(watcher, 16);
    assert_eq!(ends.get("sent"), Some(&16));
}

#[test]
fn two_watchers_same_reservations_have_one_start_each() {
    let mut sides = Sides::new("two-watch");
    sides.relay();
    sides.relay();
    let mut a = sides.full("out", 8, 1);
    let mut b = sides.full("second", 8, 1);
    for proc in [&mut a, &mut b] {
        assert!(proc.wait().unwrap().success());
    }
    let mut ends = BTreeMap::<String, Vec<String>>::new();
    for file in ["out", "second"] {
        for line in fs::read_to_string(sides.scene.root.join(file))
            .unwrap()
            .lines()
        {
            let words: Vec<_> = line.split(' ').collect();
            ends.entry(words[1].to_owned())
                .or_default()
                .push(words[2].to_owned());
        }
    }
    fs::write(sides.scene.root.join("stop"), "").unwrap();
    for relay in &mut sides.running {
        assert!(relay.wait().unwrap().success());
    }
    assert_eq!(ends.len(), 8);
    for (mark, mut outcomes) in ends {
        outcomes.sort();
        assert_eq!(outcomes, ["sent", "unanswered"]);
        assert_eq!(sides.scene.starts(&mark).len(), 1);
    }
}

#[test]
#[ignore = "needs the test harness over the published Python sources"]
fn python_owner_with_an_older_rust_relay() {
    let mut sides = Sides::new("python-owner");
    sides.relay();
    sides.python_relay();
    let watcher = sides.full("out", 16, 2);
    let ends = sides.settle(watcher, 16);
    assert_eq!(ends.get("sent"), Some(&16));
}

#[test]
#[ignore = "measures the unpatched Python predecessor, whose behavior Rust cannot change"]
fn python_predecessor_with_a_rust_owner() {
    let mut sides = Sides::new("python-old");
    sides.python_relay();
    sides.relay();
    let watcher = sides.full("out", 16, 2);
    let ends = sides.settle(watcher, 16);
    assert_eq!(ends.get("sent"), Some(&16));
}

#[test]
fn many_rounds_of_both_sides_at_once() {
    let mut sides = Sides::new("rounds");
    sides.relay();
    let watcher = sides.watch(1, 160, 25_000);
    both(&sides.settle(watcher, 160), 20);
}

#[test]
fn two_relays_and_copies_of_the_requests_at_once() {
    let mut sides = Sides::new("copies");
    sides.relay();
    sides.relay();
    let mut watcher = sides.watch(1, AMONG_TWO as u64, 25_000);
    let requests = sides.scene.at("requests_bound");
    let over = AtomicBool::new(false);
    let copies = std::thread::scope(|threads| {
        // Whatever stands in the drop is put there again a moment later, while the first is in the relay's hands or after.
        let copier = threads.spawn(|| {
            let mut seen = BTreeMap::new();
            let mut dropped = 0;
            while !over.load(Ordering::SeqCst) {
                for name in sides.scene.names("requests_bound") {
                    if let Ok(raw) = fs::read(requests.join(&name))
                        && name.ends_with(".json")
                    {
                        seen.entry(name).or_insert((raw, 0));
                    }
                }
                for (name, (raw, times)) in &mut seen {
                    *times += 1;
                    let path = requests.join(name);
                    if matches!(*times, 3 | 40) && !path.exists() && fs::write(&path, raw).is_ok() {
                        dropped += 1;
                    }
                }
                std::thread::sleep(Duration::from_millis(3));
            }
            dropped
        });
        watcher.wait().expect("the watcher");
        over.store(true, Ordering::SeqCst);
        copier.join().expect("the copier")
    });
    assert!(copies > 40, "{copies} copies");
    let ends = sides.settle(watcher, AMONG_TWO);
    assert_eq!(ends.get("refused:relay_changed"), None, "{ends:?}");
    both(&ends, 20);
}

#[test]
#[ignore = "needs Python and the published program (ANTIGRAVITY_REFERENCE)"]
fn the_published_watcher_beside_this_relay() {
    let mut sides = Sides::new("python-watch");
    sides.relay();
    let watcher = sides.python_watch(1, 160, 25_000);
    both(&sides.settle(watcher, 160), 20);
}

#[test]
#[ignore = "needs Python and the published program (ANTIGRAVITY_REFERENCE)"]
fn this_watcher_beside_the_published_relay() {
    let mut sides = Sides::new("python-relay");
    sides.python_relay();
    let watcher = sides.watch(1, 160, 25_000);
    legacy_ends(&sides.settle(watcher, 160));
}

fn legacy_ends(ends: &BTreeMap<String, usize>) {
    assert_eq!(ends.get("withdrawn"), None);
    for word in ["sent", "unanswered"] {
        assert!(
            ends.get(word).copied().unwrap_or_default() >= 20,
            "{ends:?}"
        );
    }
}

#[test]
#[ignore = "needs Python and the published program (ANTIGRAVITY_REFERENCE)"]
fn this_watcher_beside_both_relays() {
    let mut sides = Sides::new("python-both");
    sides.relay();
    sides.python_relay();
    let watcher = sides.watch(1, AMONG_TWO as u64, 25_000);
    let ends = sides.settle(watcher, AMONG_TWO);
    assert_eq!(ends.get("refused:relay_changed"), None, "{ends:?}");
    legacy_ends(&ends);
}
