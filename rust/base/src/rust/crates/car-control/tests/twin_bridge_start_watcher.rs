//! Rust twin of what seat amend dropped from tests/test_control.py on the Rust core (tests/tag_amendments.json class W-d;
//! DECISIONS.md "Two maintainer answers", 2026-12-01): StartWatcherTests `test_the_bridge_exposes_it` patches
//! `subprocess.Popen` and runs the bridge's `start-watcher`; on the Rust core the start is car-control's own, which the
//! launch guard refuses (seat guardfix: a refused start fails the test). Here the bridge's command table is asked
//! `start-watcher` over a scratch installation whose host records the start instead of making it: the bridge answers ok
//! with `started` true, and exactly one start was asked, of the installation's own watcher.

mod twin_common;

use car_control::bridge::Command;

use car_control::commands::run;
use car_machine::json::{Map, Value};

#[test]
fn the_bridge_exposes_start_watcher() {
    let made = twin_common::made("bridge-start");
    let home = std::path::PathBuf::from(&made.control.paths.home);
    std::fs::create_dir_all(home.join("app").join("bin")).unwrap();
    std::fs::write(
        home.join("app").join("bin").join(car_config::names::HOST),
        b"host",
    )
    .unwrap();
    let Value::Object(reply) = &run(&made.control, Command::StartWatcher, &Map::new())
        .expect("an answer")
        .into_value()
    else {
        panic!("an object")
    };
    assert_eq!(reply.get("ok"), Some(&Value::Bool(true)), "{reply:?}");
    let Some(Value::Object(result)) = reply.get("result") else {
        panic!("a result: {reply:?}")
    };
    assert_eq!(
        result.get("started"),
        Some(&Value::Bool(true)),
        "{result:?}"
    );
    let launched = made.host.launched.lock().unwrap().clone();
    assert_eq!(launched.len(), 1, "one start");
    assert!(
        launched[0].0[0].ends_with(car_config::names::HOST),
        "the installation's own watcher: {launched:?}"
    );
}
