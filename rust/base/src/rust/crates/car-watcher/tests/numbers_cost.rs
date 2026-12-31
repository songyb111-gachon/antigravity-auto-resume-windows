//! What one number line costs (v0.6.28, seat line): its allocations, counted by this binary's own allocator, the CPU of its
//! thread and its length, over 500 lines of this process into a scratch folder. Printed with `--nocapture`; the bounds
//! asserted are the allocations and the length, never a time (a loaded PC would fail one falsely).

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use car_machine::json::{Map, Value};
use car_watcher::numbers::{COUNTS, EVERY, FILE, Numbers, ThisProcess, Work};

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
fn a_line_costs_a_millisecond_and_a_day_of_them_a_hundred_kilobytes() {
    const LINES: u64 = 500;
    let folder = std::env::temp_dir().join(format!("car-numbers-cost-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let connection = car_store::session::connect(&folder.join("held.sqlite")).expect("sqlite");
    connection
        .execute_batch("CREATE TABLE t (x)")
        .expect("a table");
    let mut lines = Numbers::new(
        &folder.to_string_lossy(),
        "0.6.28-beta.1",
        false,
        &COUNTS,
        Box::new(ThisProcess),
        0.0,
    );
    let mut host = Map::new();
    for (name, value) in [
        ("managed", 34_194_304i64),
        ("collections", 300),
        ("popups", 2),
    ] {
        host.insert(name.into(), Value::from(value));
    }
    let mut write = |at: u64| {
        COUNTS.host(&host, at as f64 * EVERY);
        COUNTS.ran(Work::Snapshot);
        COUNTS.reached("waiting_reset");
        COUNTS.reached("submitting");
        COUNTS.reached("recovered");
        lines.look(at as f64 * EVERY, 1_797_763_800.0 + at as f64 * EVERY);
    };
    write(1);
    let (calls, bytes) = (CALLS.load(Ordering::Relaxed), BYTES.load(Ordering::Relaxed));
    let cycles = car_platform::win::thread_cycles().expect("cycles");
    let clock = Instant::now();
    for at in 2..LINES + 2 {
        write(at);
    }
    let took = clock.elapsed().as_secs_f64() * 1e6 / LINES as f64;
    let cycles = (car_platform::win::thread_cycles().expect("cycles") - cycles) / LINES;
    let calls = (CALLS.load(Ordering::Relaxed) - calls) / LINES;
    let bytes = (BYTES.load(Ordering::Relaxed) - bytes) / LINES;
    let written = std::fs::read_to_string(folder.join(FILE)).expect("the lines");
    assert_eq!(written.lines().count() as u64, LINES + 1);
    let length = written.len() as u64 / (LINES + 1);
    println!(
        "number line: {took:.0} us and {cycles} cycles of its thread, {calls} allocations, {bytes} bytes allocated, \
         {length} bytes long = {} bytes a day",
        length * 144
    );
    println!("{}", written.lines().last().unwrap_or_default());
    drop(connection);
    let _ = std::fs::remove_dir_all(&folder);
    assert!(calls <= 400, "{calls} allocations a line");
    assert!(length <= 900, "{length} bytes a line");
}
