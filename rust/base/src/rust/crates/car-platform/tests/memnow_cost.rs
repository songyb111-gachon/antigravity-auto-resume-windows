//! Seat memnow: what one read of the watcher's memory costs - the allocations it makes (counted by this binary's own
//! allocator) and the time it takes, over 10,000 reads of this process. Printed with `--nocapture`; the allocation
//! bound is asserted, the time is not (a loaded PC would fail it falsely).

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use car_platform::ownprocess::private_bytes_of;

struct Counting;

static CALLS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

// SAFETY: every call goes to the system allocator unchanged; only counters are added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        CALLS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(size as u64, Ordering::Relaxed);
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn ten_thousand_reads_cost_microseconds_and_a_few_allocations_each() {
    const READS: u64 = 10_000;
    let name = std::env::current_exe()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let id = std::process::id();
    assert!(
        private_bytes_of(id, started, &[&name]).is_some(),
        "warm-up read"
    );
    let (calls, bytes) = (CALLS.load(Ordering::Relaxed), BYTES.load(Ordering::Relaxed));
    let clock = Instant::now();
    for _ in 0..READS {
        assert!(private_bytes_of(id, started, &[&name]).is_some());
    }
    let took = clock.elapsed();
    let calls = (CALLS.load(Ordering::Relaxed) - calls) as f64 / READS as f64;
    let bytes = (BYTES.load(Ordering::Relaxed) - bytes) as f64 / READS as f64;
    println!(
        "memnow cost: {READS} reads in {:.1} ms = {:.2} us per read; {calls:.2} allocations and {bytes:.0} bytes allocated per read",
        took.as_secs_f64() * 1000.0,
        took.as_secs_f64() * 1e6 / READS as f64
    );
    assert!(calls <= 4.0, "{calls} allocations per read");
    assert!(bytes <= 8192.0, "{bytes} bytes allocated per read");
}
