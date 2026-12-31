//! This edition's plug over a world of the repeat check (the engine's events and the days).

use std::path::Path;
use std::sync::Arc;

use car_adv_codex::codex::inuse;
use car_adv_control::surfaces;
use car_machine::json::{self, Value};
use car_policy::plug::{Edition, Guarded};

use crate::armed;
use crate::world;

/// The advanced plug over the world's own home, on the world's clock, every capability of ARMED on but for `without`.
///
/// It is told the world's Codex home, as the watcher tells its plug the one it found. Until 2026-12-24 it was told
/// none, so `usage_analytics` looked where a process that holds no watcher looks, in this PC's own `.codex`: up to 2 MB
/// of each real conversation a pass here, nothing on a runner, and the memory that took was judged as the product's.
pub fn plug(base: &Path, codex: &Path, clock: world::Clock, without: &[&str]) -> Arc<Guarded> {
    let root = car_adv::product::project_root();
    let home = base.join("home").to_string_lossy().into_owned();
    // SAFETY: a program of one test, whose world has no thread yet.
    unsafe {
        std::env::set_var("CODEX_HOME", codex);
        std::env::set_var("USERPROFILE", base);
    }
    let here = car_config::Os::here(false, Arc::new(car_control::host::Probe));
    let exe = base.join("no-codex").join("codex.exe");
    inuse::tell(
        &home,
        &exe.to_string_lossy(),
        &codex.to_string_lossy(),
        &here,
    )
    .expect("the scratch Codex home");
    let paths = car_adv::product::hook::paths_of(&home, &root).expect("paths");
    let made_for = paths.clone();
    let made = car_adv::plug::AdvancedPlug::new(
        paths,
        Box::new(move || {
            let ticking = clock.clone();
            let mut options = car_adv::product::options(&made_for, &root);
            options.clock = Arc::new(move || ticking.now());
            options
        }),
        Box::new(|| car_config::Os::here(false, Arc::new(car_control::host::Probe))),
    );
    armed::arm(without, &|command, argument| {
        let argument = json::from_str(&argument.to_string()).expect("json");
        let reply = made
            .runtime()
            .enter(|runtime| surfaces::bridge(runtime, &Value::from(command), &argument))
            .expect("an answer")
            .expect("a command of this edition");
        let reply = json::to_string(&reply, &json::Options::wire()).expect("json");
        let reply: serde_json::Value = serde_json::from_str(&reply).expect("json");
        serde_json::json!({ "result": reply })
    });
    let (_, read) = inuse::told(Some(&home)).expect("told above");
    assert!(
        Path::new(&read).ends_with(codex.strip_prefix(base).expect("a home of the world's")),
        "this edition reads the world's Codex home and no other"
    );
    let guarded = Guarded::new(Box::new(made));
    assert_eq!(guarded.edition(), Edition::Advanced);
    Arc::new(guarded)
}
