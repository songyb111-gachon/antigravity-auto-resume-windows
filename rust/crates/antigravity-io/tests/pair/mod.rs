//! Both ends of the relay over one scene, in one process.
#![allow(dead_code)]
use crate::world::*;
use antigravity_io::clock::{Clock, SystemClock};
use antigravity_io::nonce;
use antigravity_io::relay::worker::{Handled, Relay};
use antigravity_io::relay::{Folders, watcher::Watcher};
use app_antigravity::relay::Outcome;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub static GO: AtomicBool = AtomicBool::new(false);

/// A clock whose wall can be put anywhere and whose steady time can run faster.
pub struct Moved {
    pub wall_by: Mutex<f64>,
    pub steady_by: Mutex<Duration>,
    faster: u32,
}
impl Moved {
    pub fn new(faster: u32) -> Self {
        Self {
            wall_by: Mutex::new(0.0),
            steady_by: Mutex::new(Duration::ZERO),
            faster,
        }
    }
}
impl Clock for Moved {
    fn wall(&self) -> f64 {
        SystemClock.wall() + *self.wall_by.lock().unwrap()
    }
    fn steady(&self) -> Duration {
        SystemClock.steady() * self.faster + *self.steady_by.lock().unwrap()
    }
    fn sleep(&self, time: Duration) {
        std::thread::sleep(time);
    }
}

pub struct Pair {
    pub scene: Scene,
    pub folders: Folders,
    pub ground: Yes,
}
impl Pair {
    pub fn new(name: &str) -> Self {
        let scene = Scene::new(name);
        Self {
            folders: scene.folders(),
            ground: Yes::new(&scene.root),
            scene,
        }
    }
    pub fn relay(&self) -> Relay<'_> {
        let relay = Relay::new(&self.folders, &self.ground, &SystemClock, "0.1.4", &GO);
        assert!(relay.beat());
        relay
    }
    /// One send for the marker, answered by `relay` in this thread.
    pub fn send(&self, relay: &Relay<'_>, number: u64) -> (Outcome, Vec<Handled>) {
        // A manually stepped relay has no heartbeat thread. A slow previous
        // child may outlive its beat, even though this same relay is ready.
        let _ = relay.beat();
        let id = nonce().unwrap();
        let one = draft(&self.folders, &self.ground.home_key(), &id, &marker(number));
        let watcher = Watcher::new(&self.folders, &SystemClock);
        let waiting = watcher.publish(one, Some(true), 25.0).unwrap();
        std::thread::scope(|threads| {
            let end = threads.spawn(|| waiting.finish());
            let handled = self.handle_all(relay);
            (end.join().unwrap(), handled)
        })
    }
    pub fn handle_all(&self, relay: &Relay<'_>) -> Vec<Handled> {
        let names = self.scene.names("requests_bound");
        names.iter().map(|name| relay.handle(name)).collect()
    }
}
