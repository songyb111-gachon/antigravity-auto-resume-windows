//! Each end ended by its process number after each step that leaves something behind. Afterwards another relay runs, the
//! request is dropped once more, and what is said of it is held against the starts.
mod world;
use antigravity_io::clock::{Clock, SystemClock};
use antigravity_io::nonce;
use antigravity_io::relay::{Folders, Step, traces};
use app_antigravity::relay::crash::{Aftermath, aftermath};
use app_antigravity::relay::name::Reservation;
use std::fs;
use std::time::Duration;
use world::*;

struct Crash {
    scene: Scene,
    folders: Folders,
    id: String,
}
impl Crash {
    fn new(step: Step) -> Self {
        let scene = Scene::new(&format!("crash-{step:?}"));
        Self {
            folders: scene.folders(),
            id: nonce().unwrap(),
            scene,
        }
    }
    fn side(&self, role: &str, more: &[String]) -> Own {
        let at =
            |name: &str, file: &str| format!("{name}={}", self.scene.root.join(file).display());
        let mut words = vec![
            role.to_owned(),
            at("root", ""),
            at("stop", "stop"),
            at("out", "out"),
        ];
        words.extend_from_slice(more);
        start(&program("side"), &words)
    }
    fn relay(&self, halt: Option<Step>) -> Own {
        let halt = halt.map(|step| format!("halt={step:?}"));
        let relay = self.side("relay", &halt.into_iter().collect::<Vec<_>>());
        until("a heartbeat", 90, || {
            let status = self.folders.status(|| SystemClock.wall());
            status
                .identity()
                .is_some_and(|own| own.pid == u64::from(relay.id()))
        });
        relay
    }
    fn watcher(&self, halt: Option<Step>, most: u64) -> Own {
        let mut words = vec![format!("id={}", self.id), format!("most={most}")];
        words.extend(halt.map(|step| format!("halt={step:?}")));
        self.side("watch", &words)
    }
    fn end_at_the_step(&self, mut one: Own) {
        until("the step", 90, || self.scene.root.join("halted").exists());
        one.kill().expect("ended by its number");
        one.wait().expect("ended");
    }
    fn stop(&self, mut relay: Own) {
        fs::write(self.scene.root.join("stop"), "").unwrap();
        assert!(relay.wait().unwrap().success());
    }
    fn said(&self) -> String {
        let out = fs::read_to_string(self.scene.root.join("out")).unwrap();
        out.trim().rsplit(' ').next().unwrap().to_owned()
    }
    fn starts(&self) -> usize {
        self.scene.starts(&marker(1)).len()
    }
}

#[test]
fn kill_both_at_the_protocol_barriers_then_restart() {
    for step in [
        Step::Taken,
        Step::Marked,
        Step::Read,
        Step::Removed,
        Step::Attempted,
        Step::Started,
        Step::Unlocked,
        Step::ChildEnded,
        Step::Answered,
    ] {
        let crash = Crash::new(step);
        let mut relay = crash.relay(Some(step));
        let mut watch = crash.side(
            "watch",
            &[
                format!("id={}", crash.id),
                "most=25000".into(),
                "halt=Published".into(),
                "signal=watcher-halt".into(),
            ],
        );
        until("both stopped at their barriers", 90, || {
            crash.scene.root.join("watcher-halt").exists()
                && crash.scene.root.join("halted").exists()
        });
        watch.kill().unwrap();
        relay.kill().unwrap();
        watch.wait().unwrap();
        relay.wait().unwrap();
        let sent = matches!(
            step,
            Step::Started | Step::Unlocked | Step::ChildEnded | Step::Answered
        );
        if sent {
            until("counter", 60, || crash.starts() == 1);
        }
        let next = crash.relay(None);
        let mut again = crash.watcher(None, 2500);
        assert!(again.wait().unwrap().success());
        crash.stop(next);
        assert_eq!(
            crash.starts(),
            usize::from(sent || step == Step::Taken),
            "{step:?}"
        );
        if sent {
            assert!(
                matches!(crash.said().as_str(), "sent" | "unanswered"),
                "{step:?}"
            );
        }
    }
}

/// The remaining watcher barriers. At Written there cannot be a matching
/// take yet. At Ended the marker must survive a crash before cleanup.
#[test]
fn paired_watcher_barriers() {
    for (step, other, wait) in [
        (Step::Written, None, 25_000),
        (Step::Ended, Some(Step::Taken), 6_000),
        (Step::TakenBack, Some(Step::Taken), 6_000),
        (Step::AnswerRead, Some(Step::Answered), 45_000),
    ] {
        let c = Crash::new(step);
        let mut relay = c.relay(other);
        let mut watch = c.side(
            "watch",
            &[
                format!("id={}", c.id),
                format!("most={wait}"),
                format!("halt={step:?}"),
                "signal=watcher-halt".into(),
            ],
        );
        until("paired watcher crash", 90, || {
            c.scene.root.join("watcher-halt").exists()
                && (other.is_none() || c.scene.root.join("halted").exists())
        });
        relay.kill().unwrap();
        watch.kill().unwrap();
        relay.wait().unwrap();
        watch.wait().unwrap();
        let claims = c.scene.at("claims");
        assert_eq!(claims.join(&c.id).is_file(), step != Step::Written);
        let replacement = c.relay(None);
        let expected = usize::from(step == Step::AnswerRead);
        if step != Step::Written {
            let mut again = c.watcher(None, 1200);
            assert!(again.wait().unwrap().success());
            assert_eq!(c.said(), "unanswered");
        }
        c.stop(replacement);
        assert_eq!(c.starts(), expected, "{step:?}");
    }
}

#[test]
fn the_relay_ends_after_each_of_its_steps() {
    for (step, said, starts) in [
        // No marker yet: the watcher makes it, and that proves the end.
        (Step::Taken, "withdrawn", 0),
        (Step::Marked, "unanswered", 0),
        (Step::Read, "unanswered", 0),
        (Step::Removed, "unanswered", 0),
        (Step::Attempted, "unanswered", 0),
        (Step::Started, "unanswered", 1),
        (Step::Unlocked, "unanswered", 1),
        (Step::ChildEnded, "unanswered", 1),
        (Step::Answered, "sent", 1),
    ] {
        let crash = Crash::new(step);
        let first = crash.relay(Some(step));
        let mut watcher = crash.watcher(None, 6000);
        let file = crash
            .scene
            .at("requests_bound")
            .join(format!("{}.json", crash.id));
        let mut copy = None;
        until("the step", 90, || {
            copy = copy.take().or_else(|| fs::read(&file).ok());
            crash.scene.root.join("halted").exists()
        });
        crash.end_at_the_step(first);
        // Another relay runs from now on, as Antigravity starts it again.
        let next = crash.relay(None);
        assert!(watcher.wait().unwrap().success());
        assert_eq!(crash.said(), said, "{step:?}");
        // A backup or a synchronised folder puts the request back.
        if let Some(copy) = copy {
            fs::write(&file, copy).unwrap();
            until("the copy taken", 60, || !file.exists());
        }
        std::thread::sleep(Duration::from_millis(200));
        // It ends what it began before it stops, a second start too.
        crash.stop(next);
        assert_eq!(crash.starts(), starts, "{step:?}");
    }
}

#[test]
fn the_watcher_ends_after_each_of_its_steps() {
    for (step, most, relay_runs, wanted, starts) in [
        // It never had its name, so no relay looks at it.
        (Step::Written, 5000, true, Aftermath::Unclear, 0),
        (Step::Published, 5000, true, Aftermath::Accepted, 1),
        (Step::AnswerRead, 45_000, true, Aftermath::Unclear, 1),
        (Step::TakenBack, 100, false, Aftermath::Unclear, 0),
        (Step::Ended, 100, false, Aftermath::Unclear, 0),
    ] {
        let crash = Crash::new(step);
        let mut relay = crash.relay(None);
        // What the core keeps of the request before it is published.
        let kept = draft(
            &crash.folders,
            &Yes::new(&crash.scene.root).home_key(),
            &crash.id,
            &marker(1),
        );
        let created = SystemClock.wall();
        if !relay_runs {
            // Its heartbeat still counts for a few seconds.
            relay.kill().unwrap();
            relay.wait().unwrap();
        }
        crash.end_at_the_step(crash.watcher(Some(step), most));
        if !relay_runs {
            relay = crash.relay(None);
        }
        let request = kept.publish(Some(true), created, 5.0).unwrap();
        let reservation = Reservation::new(digits(&marker(1)), CLAIMED);
        let look = || traces::read(&crash.folders, &request, reservation.as_ref(), true);
        std::thread::sleep(Duration::from_millis(600));
        if wanted == Aftermath::Accepted {
            // The relay works on, however slow the PC is.
            until("the answer", 60, || aftermath(&look()) == wanted);
        }
        let seen = look();
        assert_eq!(aftermath(&seen), wanted, "{step:?} {seen:?}");
        crash.stop(relay);
        assert_eq!(crash.starts(), starts, "{step:?}");
    }
}
