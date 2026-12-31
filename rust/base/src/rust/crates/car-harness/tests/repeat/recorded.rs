//! Who holds a block of Rust's heap: every live one counted, and while it is asked for, each new one's call stack written
//! down, so that the stacks whose blocks are still there name the place that keeps them. With it, what every repeat check
//! needs: the leaks planted in a test's own world, the seeded order, and which actions a run was asked for.
//!
//! Shared by path: `meter.rs`, and the checks of the windows (car-tray's tests/repeat_tray.rs).
#![allow(dead_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::backtrace::Backtrace;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

static BLOCKS: AtomicI64 = AtomicI64::new(0);
static BYTES: AtomicI64 = AtomicI64::new(0);
/// Whether a new block's stack is written down.
static NAMING: AtomicBool = AtomicBool::new(false);

pub fn naming() -> bool {
    NAMING.load(Ordering::Relaxed)
}

/// Which call is being written down.
static CALL: AtomicUsize = AtomicUsize::new(0);
static STACKS: Mutex<Option<Stacks>> = Mutex::new(None);
/// One new block of this many is written down, whatever its size; 0 is every one of a wanted size ([`sampled`]).
static SAMPLE: AtomicUsize = AtomicUsize::new(0);
static MADE: AtomicUsize = AtomicUsize::new(0);

/// A live block's address: its size, the call that made it and its stack.
type Stacks = HashMap<usize, (usize, usize, Option<Backtrace>)>;

/// The classes of size whose stacks are wanted; none while a first pass finds which sizes are held at all. A stack costs
/// a millisecond, and an action makes ten thousand blocks for each one it keeps.
static WANTED: Mutex<BTreeSet<usize>> = Mutex::new(BTreeSet::new());

/// Wide from 64 bytes on, where texts are: the same text is not as long in every call.
fn class(size: usize) -> usize {
    if size > 64 {
        size.next_power_of_two()
    } else {
        size.div_ceil(8)
    }
}

thread_local! {
    /// The recorder's own allocations are nobody's: not counted, not recorded.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

/// Told of every block made (its address and size) and given back, where a diagnostic asks for them (repeat/peak.rs).
pub static WATCHED: OnceLock<Watch> = OnceLock::new();
pub type Watch = (fn(usize, usize), fn(usize));

/// `act`, whose own blocks are nobody's.
pub fn unseen<T>(act: impl FnOnce() -> T) -> T {
    let before = INSIDE.with(|inside| inside.replace(true));
    let done = act();
    INSIDE.with(|inside| inside.set(before));
    done
}

fn stacks() -> MutexGuard<'static, Option<Stacks>> {
    STACKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Blocks this large are few, and each has its stack written down whatever sizes were met before: a table with a limit
/// doubles once in many calls, and its new block is of a size no earlier call made.
const LARGE: usize = 16 * 1024;

/// Counts every live block of this process, and while NAMING keeps each new one's stack.
pub struct Recording;

impl Recording {
    fn made(at: *mut u8, size: usize) {
        if at.is_null() || INSIDE.with(Cell::get) {
            return;
        }
        BLOCKS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(size as i64, Ordering::Relaxed);
        if let Some((made, _)) = WATCHED.get() {
            unseen(|| made(at as usize, size));
        }
        if NAMING.load(Ordering::Relaxed) {
            let sample = SAMPLE.load(Ordering::Relaxed);
            if sample > 0 && !MADE.fetch_add(1, Ordering::Relaxed).is_multiple_of(sample) {
                return;
            }
            INSIDE.with(|inside| inside.set(true));
            let wanted = sample > 0 || size >= LARGE || {
                let wanted = WANTED.lock().unwrap_or_else(PoisonError::into_inner);
                wanted.contains(&class(size))
            };
            let stack = wanted.then(Backtrace::force_capture);
            if let Some(found) = stacks().as_mut() {
                found.insert(at as usize, (size, CALL.load(Ordering::Relaxed), stack));
            }
            INSIDE.with(|inside| inside.set(false));
        }
    }

    fn gone(at: *mut u8, size: usize) {
        if INSIDE.with(Cell::get) {
            return;
        }
        BLOCKS.fetch_sub(1, Ordering::Relaxed);
        BYTES.fetch_sub(size as i64, Ordering::Relaxed);
        if let Some((_, gone)) = WATCHED.get() {
            unseen(|| gone(at as usize));
        }
        if NAMING.load(Ordering::Relaxed) {
            INSIDE.with(|inside| inside.set(true));
            let dropped = stacks()
                .as_mut()
                .and_then(|found| found.remove(&(at as usize)));
            drop(dropped);
            INSIDE.with(|inside| inside.set(false));
        }
    }
}

// SAFETY: every call is System's; the counts and the record beside it touch no block handed out.
unsafe impl GlobalAlloc for Recording {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's layout.
        let at = unsafe { System.alloc(layout) };
        Recording::made(at, layout.size());
        at
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's layout.
        let at = unsafe { System.alloc_zeroed(layout) };
        Recording::made(at, layout.size());
        at
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        Recording::gone(at, layout.size());
        // SAFETY: the caller's block and layout.
        unsafe { System.dealloc(at, layout) }
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // The old address is forgotten before System may hand it to another thread.
        Recording::gone(at, layout.size());
        // SAFETY: the caller's block, layout and size.
        let moved = unsafe { System.realloc(at, layout, size) };
        if moved.is_null() {
            Recording::made(at, layout.size());
        } else {
            Recording::made(moved, size);
        }
        moved
    }
}

/// Rust bytes alone, also readable from a WATCHED callback without another allocation.
pub fn held_bytes() -> i64 {
    BYTES.load(Ordering::SeqCst)
}

/// (live blocks, their bytes).
pub fn held() -> (i64, i64) {
    (BLOCKS.load(Ordering::SeqCst), BYTES.load(Ordering::SeqCst))
}

/// The frames of ours in a stack, innermost first: the crates' and the tests', never the recorder's, Rust's or Windows'.
fn ours(stack: &Backtrace) -> String {
    let text = stack.to_string();
    let mut found: Vec<&str> = Vec::new();
    for line in text.lines() {
        let Some((number, name)) = line.trim_start().split_once(": ") else {
            continue;
        };
        // This file is `meter` in one test program and a module of it in another.
        let planted = name.contains("::planted_leak");
        if number.parse::<u32>().is_err()
            || name.contains("__rust_")
            || name.contains("meter::") && !planted
        {
            continue;
        }
        let ours = ["car_", "repeat_", "rusqlite"]
            .iter()
            .any(|word| name.trim_start_matches(['<', '&']).starts_with(word));
        if ours && found.last() != Some(&name) {
            found.push(name);
        }
        if found.len() == 7 {
            break;
        }
    }
    if found.is_empty() {
        text.lines().take(24).collect::<Vec<_>>().join(" | ")
    } else {
        found.join(" < ")
    }
}

/// `calls` times `act` with the stacks written down: the places whose blocks are still held, the most blocks first. A
/// place that holds only what its last call left (a value replaced each time) is no keeper: a keeper still holds
/// something of every second call, an early one included. What a limit holds is told however seldom it was filled. A size
/// that only these calls keep, not the first pass, is wanted too and they are made once more.
pub fn name_keepers(calls: usize, bounded: &Bounded, act: &mut dyn FnMut()) -> Keepers {
    let mut record = || {
        *stacks() = Some(HashMap::new());
        NAMING.store(true, Ordering::SeqCst);
        for call in 0..calls {
            CALL.store(call, Ordering::SeqCst);
            act();
        }
        NAMING.store(false, Ordering::SeqCst);
        stacks().take().unwrap_or_default()
    };
    // What the recorder itself makes and drops is nobody's, here as in the record.
    INSIDE.with(|inside| inside.set(true));
    WANTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    INSIDE.with(|inside| inside.set(false));
    let first = record();
    INSIDE.with(|inside| inside.set(true));
    let sizes: BTreeSet<usize> = first.values().map(|each| class(each.0)).collect();
    drop(first);
    let none = sizes.is_empty();
    *WANTED.lock().unwrap_or_else(PoisonError::into_inner) = sizes;
    INSIDE.with(|inside| inside.set(false));
    if none {
        return Keepers::default();
    }
    // How much these very calls leave: the day's limit on sends makes one call leave less than another.
    let mut again = true;
    let (held, grown) = loop {
        let before = (BLOCKS.load(Ordering::SeqCst), BYTES.load(Ordering::SeqCst));
        let held = record();
        let grown = (
            BLOCKS.load(Ordering::SeqCst) - before.0,
            BYTES.load(Ordering::SeqCst) - before.1,
        );
        let unknown = unseen(|| {
            let without = held.values().filter(|each| each.2.is_none());
            let sizes: BTreeSet<usize> = without.map(|each| class(each.0)).collect();
            let unknown = !sizes.is_empty();
            let mut wanted = WANTED.lock().unwrap_or_else(PoisonError::into_inner);
            wanted.extend(sizes);
            unknown
        });
        if !(unknown && std::mem::take(&mut again)) {
            break (held, grown);
        }
        unseen(|| drop(held));
    };
    let mut groups: BTreeMap<String, (usize, usize, BTreeSet<usize>)> = BTreeMap::new();
    for (size, call, stack) in held.values() {
        // Reading a stack's names fills them in, inside the record: the recorder's own, as the record is.
        INSIDE.with(|inside| inside.set(true));
        let place = stack.as_ref().map_or_else(
            || format!("(a block of {size} bytes, whose stack was not written down)"),
            ours,
        );
        INSIDE.with(|inside| inside.set(false));
        let known = groups.entry(String::from(place.as_str()));
        INSIDE.with(|inside| inside.set(true));
        drop(place);
        INSIDE.with(|inside| inside.set(false));
        let group = known.or_default();
        group.0 += 1;
        group.1 += size;
        group.2.insert(*call);
    }
    INSIDE.with(|inside| inside.set(true));
    drop(held);
    INSIDE.with(|inside| inside.set(false));
    let keeper =
        |of: &BTreeSet<usize>| 2 * of.len() >= calls && of.iter().any(|call| 2 * call < calls);
    // Held by too few of the calls to be named: said, so that what is measured again can be looked into. So is what only the
    // last call left, which is no keeper but may be more or less than what the last call before the count left.
    let held_by = |last: bool| {
        let mut few: Vec<_> = groups
            .iter()
            .filter(|(frames, (_, _, of))| {
                limit(bounded, frames).is_none()
                    && !keeper(of)
                    && of.iter().all(|call| call + 1 == calls) == last
            })
            .collect();
        few.sort_by_key(|(_, (count, _, _))| std::cmp::Reverse(*count));
        let all: usize = few.iter().map(|(_, (count, _, _))| count).sum();
        let what = if last {
            "of the last call only"
        } else {
            "seldom"
        };
        let lines = few.into_iter().take(if last { 12 } else { 6 });
        lines.map(move |(frames, (count, bytes, of))| {
            format!(
                "    {what}: {count} of {all} blocks, {bytes} bytes of calls {of:?} by {frames}"
            )
        })
    };
    let seldom: Vec<String> = held_by(false).collect();
    let kept_early = !seldom.is_empty();
    let seldom = seldom.into_iter().chain(held_by(true)).collect();
    let mut named: Vec<(usize, usize, String)> = groups
        .into_iter()
        .filter(|(frames, (_, _, of))| limit(bounded, frames).is_some() || keeper(of))
        .map(|(frames, (count, bytes, _))| (count, bytes, frames))
        .collect();
    named.sort_by_key(|each| std::cmp::Reverse((each.0, each.1)));
    named.truncate(40);
    Keepers {
        named,
        grown,
        kept_early,
        seldom,
    }
}

/// From here one new block of `every` is written down with its stack, in whatever the process does, until [`sampled`].
pub fn sample(every: usize) {
    *stacks() = Some(HashMap::new());
    SAMPLE.store(every, Ordering::SeqCst);
    NAMING.store(true, Ordering::SeqCst);
}

/// The places whose blocks made since [`sample`] are still held, the most bytes first: what the sample stands for.
pub fn sampled() -> Vec<(usize, usize, String)> {
    NAMING.store(false, Ordering::SeqCst);
    let every = SAMPLE.swap(0, Ordering::SeqCst);
    let held = stacks().take().unwrap_or_default();
    INSIDE.with(|inside| inside.set(true));
    let mut groups: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (size, _, stack) in held.values() {
        let place = groups
            .entry(stack.as_ref().map(ours).unwrap_or_default())
            .or_default();
        *place = (place.0 + every, place.1 + size * every);
    }
    drop(held);
    INSIDE.with(|inside| inside.set(false));
    let mut named: Vec<_> = groups
        .into_iter()
        .map(|(frames, (count, bytes))| (count, bytes, frames))
        .collect();
    named.sort_by_key(|each| std::cmp::Reverse(each.1));
    named
}

/// What [`name_keepers`] finds: the places that keep (blocks, bytes, frames), how many blocks and bytes the calls left
/// in all, and the places held by too few calls to be named, said where nothing is named.
#[derive(Default)]
pub struct Keepers {
    pub named: Vec<(usize, usize, String)>,
    pub grown: (i64, i64),
    /// Something outside every limit is of a call before the last, though too seldom to be named. Where nothing is, what
    /// the calls left is how much more the last one left than the one before the count: a state that replaces another.
    pub kept_early: bool,
    pub seldom: Vec<String>,
}

/// A memory of the product that has a limit: a word of the frames that fill it, and the limit, where it is written.
pub type Bounded = [(&'static str, &'static str)];

/// The frame that keeps a block: the first that is no helper making or copying a value. A limit excuses what its own
/// frame keeps, never what something it calls does.
fn keeper(frames: &str) -> &str {
    frames
        .split(" < ")
        .find(|frame| !frame.starts_with("car_machine::") && !frame.starts_with("car_engine::py::"))
        .unwrap_or("")
}

pub fn limit<'a>(bounded: &'a Bounded, frames: &str) -> Option<&'a (&'static str, &'static str)> {
    bounded.iter().find(|each| keeper(frames).contains(each.0))
}

// ------------------------------------------------------------------ the planted faults

/// The seam that keeps what it is given, or "" for none: a leak planted in the test's own world, at the place one
/// action passes, so that each action is seen to catch a fault of its own.
static PLANTED: Mutex<&'static str> = Mutex::new("");
static KEEPS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn plant(seam: &'static str) {
    *PLANTED.lock().unwrap_or_else(PoisonError::into_inner) = seam;
    KEEPS.lock().unwrap_or_else(PoisonError::into_inner).clear();
}

pub fn is_planted(seam: &str) -> bool {
    *PLANTED.lock().unwrap_or_else(PoisonError::into_inner) == seam
}

/// Passed at `seam`: where the fault is planted there, 48 bytes that nothing ever gives back.
#[inline(never)]
pub fn passed(seam: &str) {
    if is_planted(seam) {
        planted_leak();
    }
}

#[inline(never)]
fn planted_leak() {
    let mut keeps = KEEPS.lock().unwrap_or_else(PoisonError::into_inner);
    keeps.push("a line that nothing ever gives back, 48 bytes ...".to_owned());
}

// ------------------------------------------------------------------ the seeded order (stage 4)

/// SplitMix64: the same seed gives the same order on every machine.
pub struct Seeded(pub u64);

impl Seeded {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    /// 0..count, in this seed's next order.
    pub fn order(&mut self, count: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..count).collect();
        for last in (1..count).rev() {
            order.swap(last, (self.next() % (last as u64 + 1)) as usize);
        }
        order
    }
}

/// A number the caller may set in the environment.
pub fn asked(name: &str, otherwise: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(otherwise)
}

/// Whether this run asks for `name`: CAR_REPEAT_ONLY names one or more, comma-separated; unset asks for all.
pub fn wanted(name: &str) -> bool {
    std::env::var("CAR_REPEAT_ONLY")
        .map_or(true, |only| only.split(',').any(|each| each.trim() == name))
}

/// Every name in a process of its own, as many at once as CAR_REPEAT_JOBS says (a runner's processors where CI is set,
/// else one): each reads a heap nothing else uses. False where this process is to do the work itself: one action was
/// asked for, or one job.
pub fn spread(names: impl Iterator<Item = &'static str>) -> bool {
    use std::os::windows::process::CommandExt;
    let processors = std::thread::available_parallelism().map_or(1, usize::from) as u64;
    let alone = if std::env::var_os("CI").is_some() {
        processors
    } else {
        1
    };
    let jobs = asked("CAR_REPEAT_JOBS", alone);
    if jobs < 2 || std::env::var_os("CAR_REPEAT_ONLY").is_some() {
        return false;
    }
    let waiting = Mutex::new(names.collect::<Vec<_>>());
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let Some(name) = waiting.lock().expect("names").pop() else {
                        return;
                    };
                    let done = std::process::Command::new(std::env::current_exe().expect("this"))
                        .args(["--nocapture", "--test-threads=1"])
                        .env("CAR_REPEAT_ONLY", name)
                        .creation_flags(car_platform::spawn::CREATE_NO_WINDOW)
                        .output()
                        .expect("a process of this test");
                    println!("{}", String::from_utf8_lossy(&done.stdout));
                    if !done.status.success() {
                        let said = String::from_utf8_lossy(&done.stderr).into_owned();
                        failed
                            .lock()
                            .expect("failed")
                            .push(format!("{name}: {said}"));
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().expect("failed");
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
    true
}
