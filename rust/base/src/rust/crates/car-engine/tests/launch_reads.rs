//! Include transport preparation in the ordinary tick's read trace.
mod r6_world;
use r6_world::{World, record};

#[test]
fn healthy_files_keep_the_same_launch_reads() {
    let world = World {
        during_preflight: Some("unchanged"),
        ..World::default()
    };
    world.current.replace(Some(record()));
    world.engine().tick().unwrap();
    let calls = world.calls.borrow();
    let start = calls.iter().position(|s| s == "send").unwrap();
    let end = calls.iter().position(|s| s == "launch").unwrap();
    assert_eq!(
        calls[start..end].join(" "),
        "send app_identity loaded latest detect projection marker_presence clock \
         foreign_queued drained latest projection home_lock submission_guard clock"
    );
}
