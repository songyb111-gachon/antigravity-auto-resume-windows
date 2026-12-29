//! Reproductions from the independent review. All clocks and stores belong to the test.
mod pair;
mod world;

use antigravity_io::clock::{Clock, SystemClock};
use antigravity_io::relay::Step;
use antigravity_io::relay::child::Launcher;
use antigravity_io::relay::watcher::Watcher;
use antigravity_io::relay::worker::{Asked, Ground, Handled, Relay, Standing};
use app_antigravity::relay::worker::Evidence;
use app_antigravity::relay::{Outcome, Refusal};
use pair::*;
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use world::*;

fn put<'a>(
    pair: &'a Pair,
    clock: &'a dyn Clock,
    number: u64,
) -> (String, antigravity_io::relay::watcher::Waiting<'a>) {
    let id = antigravity_io::nonce().unwrap();
    let one = draft(&pair.folders, &pair.ground.home_key(), &id, &marker(number));
    let waiting = Watcher::new(&pair.folders, clock)
        .publish(one, Some(true), 25.0)
        .unwrap();
    (format!("{id}.json"), waiting)
}

#[test]
fn update_non_owner_always_polls_first() {
    let p = Pair::new("upgrade");
    let old = p.relay();
    std::thread::sleep(Duration::from_millis(21));
    let new = p.relay();
    let mut sent = 0;
    let mut refused = 0;
    for number in 1..=12 {
        let (name, waiting) = put(&p, &SystemClock, number);
        let first = old.handle(&name);
        new.handle(&name);
        let outcome = waiting.finish();
        let starts = p.scene.starts(&marker(number));
        assert_eq!(starts.len(), usize::from(outcome == Outcome::Sent));
        sent += starts.len();
        refused += usize::from(first != Handled::NotTaken);
        assert!(new.beat());
    }
    println!("update: {sent}/12 sent, {refused} taken by non-owner");
    assert_eq!((sent, refused), (12, 0));
}

#[test]
fn never_drop_a_requested_model_and_send_to_default() {
    let p = Pair::new("model");
    let relay = p.relay();
    let (name, waiting) = put(&p, &SystemClock, 1);
    let path = p.scene.at("requests_bound").join(&name);
    let mut doc = waiting.request().document();
    doc["model"] = serde_json::json!("-bad");
    fs::write(path, doc.to_string()).unwrap();
    relay.handle(&name);
    let end = waiting.finish();
    assert!(matches!(end, Outcome::Refused(_)), "{end:?}");
    assert!(p.scene.starts(&marker(1)).is_empty());
    assert_eq!(p.send(&relay, 2).0, Outcome::Sent);
}

#[test]
fn forward_then_back_does_not_reopen_an_attempt() {
    let p = Pair::new("forward");
    let clock = Moved::new(1);
    let relay = Relay::new(&p.folders, &p.ground, &clock, "test", &GO);
    assert!(relay.beat());
    assert_eq!(p.send(&relay, 1).0, Outcome::Sent);
    *clock.wall_by.lock().unwrap() = 90_000.0;
    relay.clean_up();
    *clock.wall_by.lock().unwrap() = 0.0;
    assert!(relay.beat());
    let again = p.send(&relay, 1).0;
    assert_eq!(p.scene.starts(&marker(1)).len(), 1, "{again:?}");
    assert_eq!(again, Outcome::Unanswered);
    assert_eq!(p.send(&relay, 2).0, Outcome::Sent);
}

#[test]
fn a_lost_result_is_not_a_withdrawal_after_a_clock_excursion() {
    let p = Pair::new("lost");
    let clock = Moved::new(1);
    let relay = Relay::new(&p.folders, &p.ground, &clock, "test", &GO);
    assert!(relay.beat());
    let (name, waiting) = put(&p, &clock, 1);
    fs::create_dir(p.scene.at("results").join(&name)).unwrap();
    assert!(matches!(
        relay.handle(&name),
        Handled::Done {
            outcome: Outcome::Sent,
            answered: false
        }
    ));
    *clock.wall_by.lock().unwrap() = 9000.0;
    relay.clean_up();
    *clock.wall_by.lock().unwrap() = 0.0;
    *clock.steady_by.lock().unwrap() = Duration::from_secs(26);
    assert_eq!(p.scene.starts(&marker(1)).len(), 1);
    assert_eq!(waiting.finish(), Outcome::Unanswered);
}

struct Slow<'a> {
    yes: &'a Yes,
    clock: &'a Moved,
    late: AtomicBool,
    corrected: bool,
}
impl Ground for Slow<'_> {
    fn launcher(&self) -> Option<Launcher> {
        self.yes.launcher()
    }
    fn model_permitted(&self, a: &Asked) -> Option<bool> {
        self.yes.model_permitted(a)
    }
    fn standing(&self, a: &Asked) -> Standing {
        self.yes.standing(a)
    }
    fn app_alive(&self) -> Option<bool> {
        Some(true)
    }
    fn plugin_enabled(&self) -> Option<bool> {
        if self.late.swap(false, Ordering::SeqCst) {
            if !self.corrected {
                *self.clock.wall_by.lock().unwrap() = 40.0;
            }
            *self.clock.steady_by.lock().unwrap() = Duration::from_secs(40);
        }
        Some(true)
    }
    fn under_lock(&self, a: &Asked, go: &mut dyn FnMut(Evidence<'_>)) -> bool {
        self.yes.under_lock(a, go)
    }
}

#[test]
fn sleep_in_last_host_read_expires_the_request() {
    suspend(false);
}

#[test]
fn suspend_with_a_corrected_wall_clock_also_expires() {
    suspend(true);
}

fn suspend(corrected: bool) {
    let p = Pair::new("sleep");
    let clock = Moved::new(1);
    let host = Slow {
        yes: &p.ground,
        clock: &clock,
        late: AtomicBool::new(true),
        corrected,
    };
    let relay = Relay::new(&p.folders, &host, &clock, "test", &GO);
    assert!(relay.beat());
    let (name, waiting) = put(&p, &clock, 1);
    relay.handle(&name);
    assert_eq!(waiting.finish(), Outcome::Expired);
    assert!(p.scene.starts(&marker(1)).is_empty());
    *clock.wall_by.lock().unwrap() = 0.0;
    assert!(relay.beat());
    assert_eq!(p.send(&relay, 2).0, Outcome::Sent);
}

#[test]
fn a_one_second_hold_on_each_staging_file_passes() {
    let p = Pair::new("scanner-new");
    let relay = p.relay();
    let id = antigravity_io::nonce().unwrap();
    let one = draft(&p.folders, &p.ground.home_key(), &id, &marker(1));
    let hold = |step| {
        if step == Step::Written {
            let path = p
                .scene
                .at("requests_bound")
                .join(p.scene.names("requests_bound").pop().unwrap());
            let file = OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(path)
                .unwrap();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1000));
                drop(file);
            });
        }
    };
    let watcher = Watcher::new(&p.folders, &SystemClock).telling(&hold);
    let waiting = watcher.publish(one, Some(true), 25.0).unwrap();
    relay.look();
    assert_eq!(waiting.finish(), Outcome::Sent);
}

#[test]
fn scanner_holds_the_pending_taken_and_answer_files_in_turn() {
    let p = Pair::new("hold-chain");
    let (release, held) = std::sync::mpsc::channel();
    let hold = |path: std::path::PathBuf| {
        let file = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .unwrap();
        let done = release.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(1));
            drop(file);
            done.send(()).unwrap();
        });
    };
    let hook = |step| {
        let folder = match step {
            Step::Taken => "claims",
            Step::Answered => "results",
            _ => return,
        };
        let name = p.scene.names(folder).pop().unwrap();
        hold(p.scene.at(folder).join(name));
    };
    let relay = p.relay().telling(&hook);
    let (name, waiting) = put(&p, &SystemClock, 1);
    hold(p.scene.at("requests_bound").join(&name));
    assert_eq!(relay.handle(&name), Handled::NotTaken);
    held.recv_timeout(Duration::from_secs(10)).unwrap();
    let end = relay.handle(&name);
    assert!(
        matches!(
            end,
            Handled::Done {
                outcome: Outcome::Sent,
                answered: true
            }
        ),
        "{end:?}"
    );
    assert_eq!(waiting.finish(), Outcome::Sent);
    held.recv_timeout(Duration::from_secs(10)).unwrap();
    held.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(p.scene.starts(&marker(1)).len(), 1);
}

#[test]
fn a_refused_drop_is_not_a_consent_decision() {
    let p = Pair::new("refused");
    let relay = p.relay();
    let id = antigravity_io::nonce().unwrap();
    let one = draft(&p.folders, &p.ground.home_key(), &id, &marker(1));
    let drop = p.scene.at("requests_bound");
    fs::rename(&drop, p.scene.at("old")).unwrap();
    fs::write(&drop, "").unwrap();
    let end = Watcher::new(&p.folders, &SystemClock)
        .publish(one, Some(true), 25.0)
        .err();
    assert_eq!(end, Some(Outcome::Refused(Refusal::DropFolder)));
    assert!(p.scene.starts(&marker(1)).is_empty());
    fs::rename(drop, p.scene.at("blocked")).unwrap();
    fs::rename(p.scene.at("old"), p.scene.at("requests_bound")).unwrap();
    assert_eq!(p.send(&relay, 2).0, Outcome::Sent);
}

#[test]
fn marker_precedes_cleanup_and_an_unknown_claim_keeps_the_drop() {
    let p = Pair::new("order");
    let _relay = p.relay();
    for n in 1..=2 {
        let id = antigravity_io::nonce().unwrap();
        let path = p.scene.at("requests_bound").join(format!("{id}.json"));
        let marker_path = p.scene.at("claims").join(&id);
        let one = draft(&p.folders, &p.ground.home_key(), &id, &marker(n));
        let seen = AtomicBool::new(false);
        let observe = |step| {
            if step == Step::Ended {
                assert!(path.exists());
                assert_eq!(marker_path.is_file(), n == 1);
                seen.store(true, Ordering::SeqCst);
            }
        };
        let watcher = Watcher::new(&p.folders, &SystemClock).telling(&observe);
        let waiting = watcher.publish(one, Some(true), 0.1).unwrap();
        if n == 2 {
            fs::create_dir(&marker_path).unwrap();
        }
        let answer = waiting.finish();
        assert!(seen.load(Ordering::SeqCst));
        assert_eq!(
            answer,
            if n == 1 {
                Outcome::Withdrawn
            } else {
                Outcome::Unanswered
            }
        );
        assert_eq!(path.exists(), n == 2);
    }
}

#[test]
fn upgrade_honours_the_python_marker_at_a_decimal_tie() {
    use app_antigravity::relay::document::RecordClaim;
    use app_antigravity::relay::watcher::{Draft, DraftFacts};
    let p = Pair::new("tie");
    let relay = p.relay();
    let record = "ab".repeat(32);
    let mark = format!("[antigravity-auto-resume:{}]", &record[..16]);
    // Python repr(1767225000 + 1/256) ends in 62. The shortest
    // Rust Display spelling ends in 63. Both round-trip to this time.
    let at = 1_767_225_000.0 + 1.0 / 256.0;
    fs::write(
        p.scene
            .at("claims")
            .join("255f34376f385fdf0ae130b2348aa0c9"),
        "",
    )
    .unwrap();
    let send = |claimed_at| {
        let draft = Draft::new(DraftFacts {
            id: &antigravity_io::nonce().unwrap(),
            conversation: CONVERSATION,
            text: &text(&mark),
            relay: Some(relay.identity()),
            home_key: Some(&p.ground.home_key()),
            record_claim: Some(RecordClaim {
                record_id: record.clone(),
                claimed_at,
            }),
        })
        .unwrap();
        let waiting = Watcher::new(&p.folders, &SystemClock)
            .publish(draft, Some(true), 25.0)
            .unwrap();
        relay.look();
        waiting.finish()
    };
    let end = send(at);
    println!(
        "Python marker 255f34376f385fdf0ae130b2348aa0c9, Rust {:?}, outcome {end:?}, starts {}",
        app_antigravity::relay::name::attempt_file(&record, at),
        p.scene.starts(&mark).len()
    );
    assert_eq!(end, Outcome::Unanswered);
    assert!(p.scene.starts(&mark).is_empty());
    assert_eq!(send(at + 1.0), Outcome::Sent);
}
