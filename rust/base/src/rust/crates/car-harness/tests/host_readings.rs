//! Reproduce the host draining a queued snapshot between the second and third reads.
#[path = "../../car-host/tests/common/mod.rs"]
mod common;
#[path = "repeat/host.rs"]
mod host;
#[path = "repeat/meter.rs"]
mod meter;
#[path = "repeat/world.rs"]
mod world;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

#[test]
fn draining_a_snapshot_cannot_hide_the_unreturned_replies() {
    let mut run = host::Run {
        bounded: &[],
        rounds: 4,
        wrong: Vec::new(),
    };
    let mut call = 0;
    let mut temporary = Vec::with_capacity(114);
    run.judge("bridge-thread-tier", &mut || {
        // Two replies a round. The empty request is refused without starting a watcher.
        for _ in 0..2 {
            host::post("");
        }
        if meter::is_planted("car_free") {
            call += 1;
            // 52173915502: 3045, 3167, 3073. Reproduce the swing on both passes (N=2, then 4).
            match call {
                4 | 16 => temporary.extend((0..114).map(Box::new)),
                5 | 17 => temporary.clear(),
                _ => {}
            }
        }
    });
    assert!(call >= 24);
    assert!(run.wrong.is_empty(), "{:?}", run.wrong);

    // Extra replies must never supply the missing stack for an action that returns none.
    run.judge("bridge-thread-tier", &mut || {});
    assert_eq!(run.wrong.len(), 1);
    assert!(run.wrong[0].contains("replies never handed back were not caught"));
}
