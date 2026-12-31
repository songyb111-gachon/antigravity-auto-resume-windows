//! The counting allocator (seat R0, `src/bench/alloc.rs`): it counts while it is told to and never otherwise, and it
//! forwards every call. This test binary registers it as its own global allocator, as `car-harness` (the binary) does.
//! Other test threads allocate too, so the counts are held from below; what is exact is that a stopped counter is frozen.

use std::sync::Mutex;

use car_harness::bench::alloc::{Counting, start, stop};

#[global_allocator]
static COUNTING: Counting = Counting;

/// One test counts at a time: the counters are the process's.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

#[test]
fn it_counts_the_allocations_asked_for_while_counting() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|each| each.into_inner());
    start();
    let boxes: Vec<Box<[u8; 64]>> = (0..100).map(|_| Box::new([7u8; 64])).collect();
    let counted = stop();
    assert!(counted.allocations >= 100, "{counted:?}");
    assert!(counted.bytes >= 100 * 64, "{counted:?}");
    assert_eq!(boxes.len(), 100);
}

#[test]
fn a_stopped_counter_is_frozen_and_start_zeroes_it() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|each| each.into_inner());
    start();
    let kept: Vec<Box<[u8; 1024]>> = (0..100).map(|_| Box::new([1u8; 1024])).collect();
    let first = stop();
    // Allocate a lot while not counting: the second reading is the first, exactly.
    let more: Vec<Vec<u8>> = (0..1000).map(|each| vec![each as u8; 128]).collect();
    let second = stop();
    assert_eq!(first, second, "a stopped counter does not move");
    assert!(first.bytes >= 100 * 1024, "{first:?}");
    // A new start begins from zero: what was counted before is not carried over.
    start();
    let again = stop();
    assert!(again.bytes < 100 * 1024, "{again:?}");
    assert!(again.allocations < 100, "{again:?}");
    assert_eq!((kept.len(), more.len()), (100, 1000));
}

#[test]
fn a_growing_vector_is_counted_each_time_it_asks_for_more() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|each| each.into_inner());
    let mut grown: Vec<u64> = Vec::new();
    start();
    for each in 0..10_000u64 {
        grown.push(each);
    }
    let counted = stop();
    // Doubling from 4 to 16,384 elements: more than ten reallocations, and the bytes asked for add up past the last size.
    assert!(counted.allocations >= 10, "{counted:?}");
    assert!(counted.bytes >= 10_000 * 8, "{counted:?}");
    assert_eq!(grown.len(), 10_000);
}

#[test]
fn zeroed_memory_is_counted_too() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|each| each.into_inner());
    start();
    let zeroed = vec![0u8; 1 << 20];
    let counted = stop();
    assert!(counted.bytes >= 1 << 20, "{counted:?}");
    assert!(zeroed.iter().all(|byte| *byte == 0));
}
