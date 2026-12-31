//! One wait survives the switch and every reader restart. The helper reads generation one.
use crate::{meter, world::World};
use car_codex::{
    documented::{self, Reader},
    pairing,
};
use car_machine::json::Value;
use car_watcher::join::codex::CodexSource;
use std::{
    fs,
    path::Path,
    sync::{Arc, atomic::Ordering},
};

#[path = "../waiting_recovery/fixture.rs"]
mod fixture;
#[path = "../../../car-codex/tests/nu12/script.rs"]
mod script;

const ID: &str = "019a0000-0000-7000-8000-000000000001";

/// Only the copy in the scratch bin is a helper. The original runs the repeat check.
pub fn helper() -> bool {
    if std::env::current_exe().unwrap().file_name().unwrap() != "codex.exe" {
        return false;
    }
    let args: Vec<_> = std::env::args().collect();
    if args.iter().any(|s| s == "--version") {
        println!("codex-cli 0.999.0-repeat");
    } else if args.iter().any(|s| s == "app-server") {
        let home = std::env::var_os("CODEX_HOME").unwrap();
        let home = Path::new(&home);
        let _alive = fs::File::open(home.join("calls")).unwrap();
        script::server(home);
    } else {
        println!("Usage: codex queue --thread <THREAD> --message <MESSAGE>");
    }
    true
}

pub fn history(world: &mut World) {
    round(world, fixture::H, "1");
}

pub fn queue(world: &mut World) {
    round(world, fixture::Q, "1");
}

pub fn restart(world: &mut World) {
    world.turn += 1;
    round(
        world,
        fixture::H,
        if world.turn.is_multiple_of(2) {
            "dies"
        } else {
            "cut"
        },
    );
}

fn stopped(root: &Path) {
    use std::os::windows::fs::OpenOptionsExt;
    assert!(pairing::own_pids().is_empty());
    // The child holds this file open for its lifetime, even if we forgot its process id.
    fs::File::options()
        .read(true)
        .share_mode(0)
        .open(root.join("calls"))
        .expect("helper still alive");
}

fn round(world: &mut World, file: &str, mode: &str) {
    let previous = documented::on();
    documented::set_on(true);
    let root = world.codex(|db| db.root.clone());
    let exe = root.parent().unwrap().join("bin/codex.exe");
    if !exe.exists() {
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        fixture::seed(world, ID, fixture::RESET + 86_400.);
        // The simulator stores only the code. The wire also requires a string message.
        script::open(&root, "history", 1)
            .execute("UPDATE thread_turns SET error_json=json_set(error_json,'$.message','') WHERE thread_id=?", [ID])
            .unwrap();
        world.tick(1.);
        assert_eq!(world.state(ID).0, "waiting_reset");
        // The person keeps this conversation back: whatever the edition would send early, it only waits here.
        world
            .store
            .set_thread_enabled(ID, false, "user", Some(world.clock.now()))
            .unwrap();
        fixture::break_file(&root, file);
    }
    let key = world.record(ID);
    assert!(!key.is_empty());
    let row = world.store.all_records().unwrap().pop().unwrap();
    let marker = car_engine::py::text_of(&row, "marker").unwrap();
    let calls = root.join("calls");
    fs::write(&calls, "").unwrap();
    fs::write(root.join("mode"), mode).unwrap();
    let clock = Arc::new(script::Clock::default());
    let worker = Arc::downgrade(&clock);
    let reader = Reader::new(clock, root.to_str().unwrap(), exe.to_str().unwrap(), "test");
    let source = fixture::source(world, &root, Arc::new(reader));
    let old = std::mem::replace(
        &mut world.engine.source,
        Box::new(CodexSource(source.clone())),
    );
    let mut look = |tick: bool| {
        world.clock.turn(if tick { 60. } else { 30. });
        source.begin_documented_look(false);
        if tick {
            world.tick(0.);
        } else {
            source.recorded_turns(&mut std::iter::once(&row));
        }
        if file == fixture::H {
            source
                .latest(ID)
                .map(|latest| assert_eq!(latest.unwrap()["ordinal"], Value::from(900)))
        } else {
            source.foreign_queued(ID, marker).map(|n| assert_eq!(n, 0))
        }
    };
    for _ in 0..2 {
        assert!(look(false).is_err());
        assert_eq!(fs::metadata(&calls).unwrap().len(), 0);
    }
    if mode != "1" {
        assert!(look(false).is_err());
        stopped(&root);
        let failed = fs::read_to_string(&calls).unwrap();
        assert_eq!(
            failed.matches("thread/turns/list").count(),
            if mode == "dies" { 2 } else { 1 },
            "{failed}"
        );
        fs::write(root.join("mode"), "1").unwrap();
    }
    look(true).unwrap_or_else(|e| panic!("{e:?}: {:?}", fs::read_to_string(&calls)));
    let pid = pairing::own_pids();
    assert_eq!(pid.len(), 1);
    let method = if file == fixture::H {
        "thread/items/list"
    } else {
        "thread/queue/list"
    };
    let count = || fs::read_to_string(&calls).unwrap().matches(method).count();
    let first = count();
    assert!(first > 0);
    look(true).unwrap();
    assert!(count() > first);
    assert_eq!(pairing::own_pids(), pid);
    assert_eq!(
        fs::read_to_string(&calls)
            .unwrap()
            .lines()
            .filter(|s| *s == "start")
            .count(),
        if mode == "1" { 1 } else { 2 }
    );
    assert_eq!(world.state(ID).0, "waiting_reset");
    assert_eq!(world.record(ID), key);
    assert_eq!(world.sim.sends.load(Ordering::SeqCst), 0);
    world.engine.source = old;
    drop(source);
    stopped(&root);
    assert!(
        worker.upgrade().is_none(),
        "idle worker still holds its clock"
    );
    documented::set_on(previous);
    meter::passed(match (file, mode) {
        (fixture::Q, _) => "queue pages",
        (_, "1") => "history pages",
        _ => "history restart",
    });
}
