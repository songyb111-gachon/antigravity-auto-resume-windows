//! The repeat check's measure (v0.6.28, outputs/plans/v0628-fastcheck/DESIGN.md), the Rust side of
//! tests/repeatcheck/RepeatCheck.cs: one action done N, 2N and 4N times, and what is HELD after each read - the live
//! Rust blocks and bytes, SQLite's memory, the process's other heap memory and its handles. What still grows with the
//! count from 2N to 4N is kept; a one-time cache is not. Nothing is listed beforehand.
//!
//! A kept action is done N times more with every new block's call stack recorded, and the stacks whose blocks are
//! still there name the place that keeps them.
//! What counts the blocks and names their keepers is recorded.rs.
//!
//! Shared by path: this crate's repeat tests and the other edition's workspace use it.
#![allow(dead_code)]

#[path = "recorded.rs"]
mod recorded;
pub use recorded::*;

use std::sync::atomic::{AtomicI64, Ordering};

/// What the process holds now.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub blocks: i64,
    pub bytes: i64,
    pub sqlite: i64,
    /// Every heap's allocated bytes but Rust's and SQLite's: what Windows and the C runtime keep for us.
    pub native: i64,
    pub handles: i64,
    pub threads: i64,
}

/// What one database's page cache may hold: car-store's cap (CACHE_SIZE_KIB, 256) and SQLite's headers on its pages.
const CACHE_CAP: i64 = 300 * 1024;

/// The databases whose caps a reading may take off: state.sqlite's, and the file an edition attaches beside it.
static CAPPED: AtomicI64 = AtomicI64::new(1);

pub fn capped(databases: i64) {
    CAPPED.store(databases, Ordering::SeqCst);
}

/// `cache`: what SQLite holds in the page caches of the connections the action keeps open, taken off its own total up to
/// their caps. What they hold above the caps stays in, and grows with a file where its cap is gone.
pub fn read(cache: i64) -> Reading {
    let (blocks, bytes) = held();
    let sqlite = car_store::memprobe::sqlite_memory().0;
    let heaps: i64 = car_platform::memprobe::heaps()
        .iter()
        .map(|heap| heap.0 as i64)
        .sum();
    Reading {
        blocks,
        bytes,
        sqlite: sqlite - cache.min(CACHE_CAP * CAPPED.load(Ordering::SeqCst)),
        native: heaps - bytes - sqlite,
        threads: 0,
        handles: car_platform::win::handle_count().map_or(0, i64::from),
    }
}

/// How much one measure may grow from 2N to 4N before it counts as kept: less than every second call leaves something.
/// A leak of one block in each call is 2N blocks.
fn kept_of(n: i64, first: &Reading, second: &Reading, fourth: &Reading) -> Vec<String> {
    let mut kept = Vec::new();
    let mut look = |name: &str, of: fn(&Reading) -> i64, quantum: i64| {
        let (one, two, four) = (of(first), of(second), of(fourth));
        // A leak grows between every two readings, and twice as much in twice the calls; a buffer that doubled once, a
        // cache filled late, or what one reading itself leaves does not.
        if four - two >= quantum
            && two - one >= (quantum / 4).max(1)
            && 4 * (four - two) >= 5 * (two - one)
        {
            kept.push(format!(
                "{name} {one} -> {two} -> {four} ({:.2} in a call)",
                (four - two) as f64 / (2 * n) as f64
            ));
        }
    };
    look("blocks", |each| each.blocks, n);
    look("bytes", |each| each.bytes, 32 * n);
    // SQLite's count of each page it keeps is a few bytes of its own, and the state file grows by what it records. A
    // statement never ended is above this within one round.
    look("sqlite bytes", |each| each.sqlite, (64 * n).max(1024));
    // Windows' heaps take pieces of 4 KiB for themselves around a process started or a thread ended: 30 KiB over 8 calls
    // of `detection-check`, 25 KiB over 96, so not a call's. Less than this is seen only with more rounds, by hand.
    look("native bytes", |each| each.native, (256 * n).max(64 * 1024));
    look("handles", |each| each.handles, n);
    look("threads", |each| each.threads, n);
    kept
}

/// One action's answer.
pub struct Found {
    pub name: String,
    pub readings: [Reading; 3],
    /// Empty: the action gives back all it takes, or what it keeps has a limit (`bounded`).
    pub kept: Vec<String>,
    /// The limits that hold what it keeps.
    pub bounded: Vec<String>,
    /// The places that keep: how many blocks and bytes, and the product's and the test's frames, innermost first.
    pub by: Vec<(usize, usize, String)>,
}

impl Found {
    pub fn told(&self) -> String {
        let mut text = format!(
            "{:<34} blocks {} {} {}  bytes {} {} {}  sqlite {} {} {}  native {} {} {}  handles {} {} {}",
            self.name,
            self.readings[0].blocks,
            self.readings[1].blocks,
            self.readings[2].blocks,
            self.readings[0].bytes,
            self.readings[1].bytes,
            self.readings[2].bytes,
            self.readings[0].sqlite,
            self.readings[1].sqlite,
            self.readings[2].sqlite,
            self.readings[0].native,
            self.readings[1].native,
            self.readings[2].native,
            self.readings[0].handles,
            self.readings[1].handles,
            self.readings[2].handles,
        );
        if self.readings[0].threads > 0 {
            let [one, two, four] = self.readings.map(|reading| reading.threads);
            text.push_str(&format!("  threads {one} {two} {four}"));
        }
        for each in &self.kept {
            text.push_str(&format!("\n    KEPT {each}"));
        }
        for each in &self.bounded {
            text.push_str(&format!("\n    bounded: {each}"));
        }
        for (count, bytes, frames) in &self.by {
            text.push_str(&format!("\n    {count} blocks, {bytes} bytes by {frames}"));
        }
        text
    }

    pub fn named(&self, word: &str) -> bool {
        self.by.iter().any(|(_, _, frames)| frames.contains(word))
    }
}

/// [`read`] once the process holds still: a watcher's own tick, running beside the action, holds what it reads only
/// until it ends. Two readings alike, or the last of three seconds.
pub fn settled(cache: &dyn Fn() -> i64) -> Reading {
    let mut last = read(cache());
    for _ in 0..150 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let next = read(cache());
        if (next.blocks, next.bytes, next.handles) == (last.blocks, last.bytes, last.handles) {
            return next;
        }
        last = next;
    }
    last
}

/// N, 2N and 4N calls of `act`, and what is kept. What rose and belongs to no place that keeps something of every second
/// call is measured once more: a table that grew once, or a tick caught halfway, does not rise again, and a leak does.
pub fn check(
    name: &str,
    n: usize,
    bounded: &Bounded,
    cache: &dyn Fn() -> i64,
    act: &mut dyn FnMut(),
) -> Found {
    let found = once(name, n, bounded, cache, act);
    if found.kept.is_empty() || !found.by.is_empty() {
        return found;
    }
    println!("    again, as nothing is named: {}", found.told());
    let mut more = once(name, n, bounded, cache, act);
    // A table the product empties every so often rises for a while and falls: after all the calls in between, this
    // measurement began below where the last one ended. What is never given back only rises.
    if more.by.is_empty() && more.readings[0].blocks < found.readings[2].blocks {
        more.kept
            .retain(|line| !line.starts_with("blocks") && !line.starts_with("bytes"));
    }
    more
}

/// `n` calls warm it up first: that is the N reading.
fn once(
    name: &str,
    n: usize,
    bounded: &Bounded,
    cache: &dyn Fn() -> i64,
    act: &mut dyn FnMut(),
) -> Found {
    let mut done = |calls: usize| {
        for _ in 0..calls {
            act();
        }
        let mut reading = settled(cache);
        // The process also has short-lived threads of its own. Judge a reader thread left
        // on every restart by the same growth across N, 2N, 4N as a handle left open.
        if name.contains("-asked") {
            reading.threads = car_platform::ownnumbers::threads().expect("own threads") as i64;
        }
        reading
    };
    let readings = [done(n), done(n), done(2 * n)];
    let mut kept = kept_of(n as i64, &readings[0], &readings[1], &readings[2]);
    let mut by = Vec::new();
    let mut held = Vec::new();
    if !kept.is_empty() {
        let calls = n.max(4);
        let found = name_keepers(calls, bounded, act);
        let (grown, seldom) = (found.grown, found.seldom);
        by = found.named;
        // What a limit holds is told and not judged: its blocks are taken off, and what is left over must be nothing.
        let mut explained = (0usize, 0usize);
        by.retain(|(count, bytes, frames)| {
            let Some((word, why)) = limit(bounded, frames) else {
                return true;
            };
            explained = (explained.0 + count, explained.1 + bytes);
            let line = format!("{word}: {why}");
            if !held.contains(&line) {
                held.push(line);
            }
            false
        });
        let blocks = (grown.0 - explained.0 as i64) as f64;
        let bytes = (grown.1 - explained.1 as i64) as f64;
        if !held.is_empty() {
            held.push(format!(
                "these hold {} blocks, {} bytes of {calls} calls",
                explained.0, explained.1
            ));
        }
        // Nothing is named, so what is left over is the difference between one call and the next: a call of a mixture is
        // many actions, and keeps a block or two more or less under its limits. Where nothing outside them is of an
        // earlier call, however many more blocks the last one left, the next replaces them.
        if by.is_empty()
            && (!found.kept_early
                || !held.is_empty() && blocks < (calls as f64 / 2.0).max(explained.0 as f64 / 50.0))
        {
            kept.retain(|line| !line.starts_with("blocks"));
            // The blocks are the explained ones, so the bytes are theirs too: a text written piece by piece takes up to
            // twice its length, and the limit's own table has a place for each, doubled as it fills.
            let room = explained.1 as f64 + 64.0 * explained.0 as f64;
            if bytes < room.max(32.0 * calls as f64) {
                kept.retain(|line| !line.starts_with("bytes"));
            }
        }
        if !kept.is_empty() && by.is_empty() {
            println!("    the naming calls kept {blocks} blocks, {bytes} bytes besides the limits");
            for line in seldom {
                println!("{line}");
            }
        }
    }
    Found {
        name: name.to_owned(),
        readings,
        kept,
        bounded: held,
        by,
    }
}
