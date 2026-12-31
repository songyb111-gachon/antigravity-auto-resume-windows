//! On a readable home the watcher gets the same answers with the same database opens.
#[path = "repeat/meter.rs"]
mod meter;
#[path = "repeat/world.rs"]
mod world;

use car_codex::documented::{self, Scope, Tables};
use car_codex::source::LocalSource;
use car_codex::system::PolicyOs;
use car_engine::Source;
use car_machine::json::Value;
use car_policy::plug::Guarded;
use car_policy::settings::os::Os;
use car_scheduler::Source as _;
use car_watcher::join::codex::CodexSource;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
struct Reads {
    paths: AtomicUsize,
    databases: AtomicUsize,
    documented: AtomicUsize,
}

impl Tables for Reads {
    fn tables(
        &self,
        _: &'static car_codex::paths::Kind,
        _: &Scope,
    ) -> car_codex::Result<rusqlite::Connection> {
        self.documented.fetch_add(1, Ordering::Relaxed);
        Err(car_codex::Error::unavailable())
    }
}

impl Os for Reads {
    fn is_symlink(&self, path: &Path) -> bool {
        PolicyOs.is_symlink(path)
    }
    fn is_junction(&self, path: &Path) -> bool {
        PolicyOs.is_junction(path)
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        PolicyOs.normcase(text)
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        PolicyOs.abspath(text)
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        self.paths.fetch_add(1, Ordering::Relaxed);
        // LocalSource::check_file resolves each database just before opening it.
        if String::from_utf16_lossy(text).ends_with(".sqlite") {
            self.databases.fetch_add(1, Ordering::Relaxed);
        }
        PolicyOs.resolve(text)
    }
}

#[test]
fn the_turn_id_costs_no_lookup_and_changes_no_answer() {
    let mut home = world::World::new("after-turn", &|_, _, _| Arc::new(Guarded::null()));
    let thread = home.new_conversation();
    let path = home.codex(|db| {
        db.fail_with(&thread, world::BASE, "serverOverloaded");
        db.root.clone()
    });
    let reads = Arc::new(Reads::default());
    let local = LocalSource::new(reads.clone(), path.to_str().unwrap(), None).unwrap();
    let failed = local.latest(&thread).unwrap().unwrap();
    let ordinal = &failed["ordinal"];
    let turn = car_engine::py::text_of(&failed, "turn_id").unwrap();
    home.codex(|db| db.complete(&thread, world::BASE + 10.0));
    let marker = "00000000-0000-4000-8000-ffffffffffff";
    let counts = || {
        (
            reads.paths.swap(0, Ordering::Relaxed),
            reads.databases.swap(0, Ordering::Relaxed),
        )
    };
    counts();
    let later = local.later_turns(&thread, ordinal, marker).unwrap();
    let progress = local.progress(&thread, ordinal).unwrap();
    let baseline = counts();
    assert_eq!(later.len(), 1);
    assert_eq!(progress["later_completed"], Value::Bool(true));
    assert_eq!(baseline.1, 4); // one state and one history per read

    let watcher = CodexSource(local.with_documented(Some(reads.clone())));
    for on in [false, true] {
        documented::set_on(on);
        assert_eq!(
            watcher
                .later_turns(&thread, ordinal, Some(turn), marker)
                .unwrap(),
            later
        );
        assert_eq!(
            watcher.progress(&thread, ordinal, Some(turn)).unwrap(),
            progress
        );
        assert_eq!(counts(), baseline);
        assert_eq!(reads.documented.load(Ordering::Relaxed), 0);
    }
    documented::set_on(documented::DOCUMENTED_READS);
}
