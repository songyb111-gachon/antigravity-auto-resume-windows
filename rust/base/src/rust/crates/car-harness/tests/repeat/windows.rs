//! The repeat check's measure for a process that has windows, the Rust side of tests/repeatcheck/RepeatCheck.cs and
//! repeatcheck.py `judge`: an action done N, 2N and 4N times, what the process HOLDS read after each, and what rose from
//! 2N to 4N past what a reading moves by itself measured twice more. What goes on rising is kept, and is named: blocks
//! of Rust's by the call that made them, windows by their class, the rest by what it is.
//!
//! Shared by path; `crate::meter` is recorded.rs, whose allocator the test program has.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use car_platform::ui::elsewhere;
use car_platform::{ownnumbers, win};

use crate::meter::{self, Bounded};

/// What is read. `native` is every heap's bytes but Rust's: Windows' own for us - COM objects, fonts, strings. `committed`
/// is what the heaps took for their blocks, `outside` what this process alone is charged for that no heap has (pictures,
/// stacks, what a drawing library takes page by page), and `private` the two together, printed and not judged.
pub const NAMES: [&str; 10] = [
    "blocks",
    "bytes",
    "gdi",
    "user",
    "handles",
    "threads",
    "native",
    "committed",
    "outside",
    "private",
];
/// Where `native` stands in them.
pub const NATIVE: usize = 6;
pub type Reading = [i64; NAMES.len()];

fn read() -> Reading {
    let (blocks, bytes) = meter::held();
    // Never a silent 0: what cannot be read would be a number that never grows.
    let count = |found: Option<u64>| found.expect("Windows counts it") as i64;
    let (held, committed) = ownnumbers::heap().expect("a heap answers");
    let private = elsewhere::private_bytes().0 as i64;
    [
        blocks,
        bytes,
        count(ownnumbers::gdi_objects()),
        count(ownnumbers::user_objects()),
        count(win::handle_count().map(u64::from)),
        count(ownnumbers::threads()),
        held as i64 - bytes,
        committed as i64,
        private - committed as i64,
        private,
    ]
}

/// The process once it holds still: three readings alike in what is counted by ones, or the last of eight seconds. A
/// worker still ending, an icon's next frame and a thread of Windows' pool all move one of them.
fn settled() -> Reading {
    let began = Instant::now();
    let (mut last, mut alike) = (read(), 0);
    while alike < 3 && began.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(60));
        let next = read();
        alike = if next[..6] == last[..6] { alike + 1 } else { 0 };
        last = next;
    }
    last
}

/// What one measure may rise from 2N to 4N with nothing kept: `floor` in all and `each` for a repetition. Each action's
/// own are beside it, with the readings they are taken from.
#[derive(Clone, Copy, Debug)]
pub struct Room {
    pub floor: i64,
    pub each: i64,
}
impl Room {
    fn most(self, times: usize) -> i64 {
        self.floor + self.each * 2 * times as i64
    }
}

const fn room(floor: i64) -> Room {
    Room { floor, each: 0 }
}
/// By [`NAMES`]. Rust's own are what the check writes down of itself; no action ever moved a GDI object. The others are
/// Windows' own coming and going over 12 to 60 repetitions with nothing kept.
pub const ROOMS: [Room; NAMES.len()] = [
    room(4),
    room(2048),
    room(0),
    room(2),
    room(5),
    room(3),
    room(48 << 10),
    room(8 << 20),
    room(2 << 20),
    room(i64::MAX),
];

/// What a whole window moves by with nothing of ours kept, over the 8 to 24 repetitions judged (STEP-REPWIN.md). `native`:
/// letters, brushes and layouts of Windows' own, 1.8 MB up and 1.4 MB down again. `outside`: a card's driver took about 14 MB
/// more at once, two or three times in a process, at any moment. `handles`: what draws keeps some for each of its threads,
/// which come and go, on a card and with Windows' own device: up to 12 more in one stretch, and then none. One left behind by
/// each repetition is 12 of an action's 12.
const DRAWN: [(&str, i64); 3] = [("native", 2 << 20), ("outside", 16 << 20), ("handles", 11)];

/// What stands in a window that is open at the reading: Windows' UI Automation keeps the object of an element it was told a
/// change of, two blocks and 184 bytes each, until every one that changes has been told once.
const TOLD: [(&str, i64); 2] = [("blocks", 24), ("bytes", 4608)];

/// [`ROOMS`] for such a window, which `stands` at each reading or has been closed.
pub fn drawn(stands: bool) -> [Room; NAMES.len()] {
    let mut rooms = ROOMS;
    let told = TOLD.iter().filter(|_| stands);
    for (name, floor) in DRAWN.iter().chain(told) {
        let at = NAMES.iter().position(|each| each == name);
        rooms[at.expect("a name")].floor = *floor;
    }
    rooms
}

pub struct Found {
    pub name: String,
    pub times: usize,
    pub seconds: f64,
    /// After N, 2N and 4N, and after 6N and 8N where something rose.
    pub readings: Vec<Reading>,
    pub kept: Vec<String>,
    /// What rose once and stood.
    pub once: Vec<String>,
    /// (blocks, bytes, the frames that made them).
    pub by: Vec<(usize, usize, String)>,
}
impl Found {
    pub fn told(&self) -> String {
        let mut text = format!(
            "{:<8} N={:<3} {:5.1} s ",
            self.name, self.times, self.seconds
        );
        for (at, name) in NAMES.iter().enumerate() {
            let of = |n: usize| self.readings[n][at];
            text += &format!(" {name} {}{:+}{:+}", of(0), of(1) - of(0), of(2) - of(1));
            for n in 3..self.readings.len() {
                text += &format!("{:+}", of(n) - of(n - 1));
            }
        }
        for line in &self.once {
            text += &format!("\n    measured again: {line}");
        }
        for line in &self.kept {
            text += &format!("\n    KEPT {line}");
        }
        for (count, bytes, frames) in &self.by {
            text += &format!("\n    {count} blocks, {bytes} bytes by {frames}");
        }
        text
    }
}

/// This process's windows by class, without the number each class of ours ends with.
fn classes() -> BTreeMap<String, usize> {
    let mut found = BTreeMap::new();
    for each in elsewhere::windows() {
        let class = each.class.split('-').next().unwrap_or_default().to_owned();
        *found.entry(class).or_default() += 1;
    }
    found
}

/// repeatcheck.py `lasting`: a leak rises in both stretches after the one it was seen in, and by as much again; a table
/// that doubles at least once, by more. One late step does neither.
fn lasting(name: &str, grew: i64, more: [i64; 2], most: i64) -> bool {
    // Software drawing can return megabytes in one stretch and take even more in the
    // next. For these two counts both repeats must clear the same room as 2N..4N.
    more[0].min(more[1]) > most
        || (!matches!(name, "native" | "committed") && more[0] + more[1] >= grew)
}

/// `act(i)` is the i-th repetition; `rest` brings the surfaces to the state every reading is taken in.
pub fn check(
    name: &str,
    times: usize,
    rooms: &[Room; NAMES.len()],
    bounded: &Bounded,
    act: &mut dyn FnMut(usize),
    rest: &mut dyn FnMut(),
) -> Found {
    let began = Instant::now();
    let mut done = 0;
    let mut readings = Vec::with_capacity(5);
    let mut stretch = |upto: usize, readings: &mut Vec<Reading>| {
        while done < upto {
            act(done);
            done += 1;
        }
        rest();
        readings.push(settled());
    };
    stretch(times, &mut readings);
    let before = classes();
    stretch(2 * times, &mut readings);
    stretch(4 * times, &mut readings);
    let (kept, once) = judge(
        times,
        rooms,
        &mut readings,
        &before,
        |readings| {
            stretch(6 * times, readings);
            stretch(8 * times, readings);
        },
        classes,
    );
    let mut by = Vec::new();
    if kept.iter().any(|line| line.starts_with('b')) {
        let mut at = done;
        // As many as make every variant twice, so that what only one of them keeps is still of several calls.
        by = meter::name_keepers(times, bounded, &mut || {
            act(at);
            at += 1;
        })
        .named;
        by.truncate(8);
    }
    Found {
        name: name.to_owned(),
        times,
        seconds: began.elapsed().as_secs_f64(),
        readings,
        kept,
        once,
        by,
    }
}
fn readings_rose(readings: &[Reading], from: usize, at: usize) -> i64 {
    readings[from + 1][at] - readings[from][at]
}

pub fn judge(
    times: usize,
    rooms: &[Room; NAMES.len()],
    readings: &mut Vec<Reading>,
    before: &BTreeMap<String, usize>,
    measure_again: impl FnOnce(&mut Vec<Reading>),
    after: impl FnOnce() -> BTreeMap<String, usize>,
) -> (Vec<String>, Vec<String>) {
    // What the measure itself writes down is nobody's.
    let past: Vec<usize> = meter::unseen(|| {
        (0..NAMES.len())
            .filter(|&at| readings_rose(readings, 1, at) > rooms[at].most(times))
            .collect()
    });
    let (mut kept, mut once) = (Vec::new(), Vec::new());
    if !past.is_empty() {
        measure_again(readings);
        for at in past {
            let grew = readings_rose(readings, 1, at);
            let more = [2, 3].map(|from| readings_rose(readings, from, at));
            let line = format!(
                "{} grew by {grew} over {} repetitions and then by {} and {} (room {})",
                NAMES[at],
                2 * times,
                more[0],
                more[1],
                rooms[at].most(times)
            );
            if lasting(NAMES[at], grew, more, rooms[at].most(times)) {
                kept.push(line)
            } else {
                once.push(line)
            }
        }
    }

    if !kept.is_empty() {
        for (class, count) in after() {
            let was = before.get(&class).copied().unwrap_or_default();
            if count >= was + times {
                kept.push(format!("windows of class {class}: {was}, now {count}"));
            }
        }
    }
    (kept, once)
}
