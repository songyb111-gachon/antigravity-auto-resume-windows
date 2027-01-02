//! What the two editions' checks of the Dashboard are as programs: this one started again as the window, as its core, as the
//! screen reader and as the window that comes in its place, each by what it is asked.
use std::cell::RefCell;

use car_platform::ui::elsewhere;
use car_window::plug::WindowPlug;

use crate::actions::{self, Action};
use crate::helper::{self, Helper, More};
use crate::world::*;
use crate::{meter, program, windows};

/// An edition's window.
pub struct Edition {
    pub name: &'static str,
    pub actions: &'static [Action],
    /// How many pages its tabs show.
    pub pages: usize,
    pub plug: fn() -> Box<dyn WindowPlug>,
    /// How many bytes of a standing window's one or two largest blocks come and go: which of the core's answers came last.
    pub last: i64,
    /// What its helper answers beyond what is recorded for both.
    pub more: More,
}

pub fn main(edition: &Edition) -> i32 {
    let args = program::asked();
    let asked: Vec<&str> = args.iter().map(String::as_str).collect();
    match asked[..] {
        ["--list"] => {
            println!("{}: test", edition.name);
            0
        }
        [] => program::every(
            edition.name,
            edition.actions.iter().map(|each| each.0),
            start,
        ),
        ["bridge", ..] => Helper::new(edition.more).run(&args[1..]),
        ["reader"] => {
            let _pixels = car_platform::ui::dpi::PerMonitor::enter();
            i32::from(!elsewhere::serve())
        }
        ["one", "memory"] if elsewhere::here() => memory(edition),
        ["one", name] if elsewhere::here() => one(edition, name),
        ["memory"] => i32::from(!matches!(start("memory"), Ok(0))),
        // As the window starts another in its place.
        [word, ..] if word.starts_with("--") && elsewhere::here() => helper::replacement(),
        _ => {
            eprintln!("{} does not know {asked:?}", edition.name);
            2
        }
    }
}
fn start(name: &str) -> std::io::Result<i32> {
    let here = Installation::new(name);
    elsewhere::again(
        here.program.as_ref().unwrap(),
        &["one", name],
        // The window starts its helper, and another in its place: both are this program, in this folder. Under the guard of
        // the suites neither would be.
        &[
            ("CAR_REPEAT_ONLY", name),
            (car_brand::names::ENV_CAR_NO_REAL_LAUNCH, ""),
        ],
    )
}

fn one(edition: &Edition, name: &str) -> i32 {
    let mut all = edition.actions.iter();
    let &(_, times, act, must) = all.find(|each| each.0 == name).expect("an action");
    let times = meter::asked("CAR_REPEAT_TIMES", times as u64) as usize;
    let mut world = World::new(edition.plug);
    world.mode(&["rows 0"]);
    world.open(&[]);
    let first = world.first;
    let world = RefCell::new(world);
    let stands = name != "opened";
    let mut rooms = windows::drawn(stands);
    if stands {
        let bytes = windows::NAMES.iter().position(|each| *each == "bytes");
        rooms[bytes.expect("a name")].floor += edition.last;
    }
    if name == "looks" {
        // Each look that finds no other window has started a program, for which Windows takes some 30 handles in all over
        // the first 24 to 96 times, whichever is asked for, in steps of up to 14. One left behind each time is 24 here.
        let handles = windows::NAMES.iter().position(|each| *each == "handles");
        rooms[handles.expect("a name")].floor = 20;
    }
    let found = windows::check(
        name,
        times,
        &rooms,
        &[],
        &mut |i| act(&mut world.borrow_mut(), i + first),
        &mut || world.borrow_mut().rest(),
    );
    let mut world = world.into_inner();
    let mut wrong = Vec::new();
    for each in must {
        if !world.done.contains_key(each) {
            wrong.push(format!("never did: {each}"));
        }
    }
    // What became of its helper is written down too, and is none.
    let faults = world.faults();
    let faults = faults
        .lines()
        .filter(|line| !line.contains("(bridge serve)"));
    let faults = faults.collect::<Vec<_>>().join("\n");
    if !faults.is_empty() {
        wrong.push(format!("it wrote down a fault: {faults}"));
    }
    let code = program::verdict(&found, wrong);
    if world.is_open() {
        world.close();
    }
    elsewhere::nothing_there();
    code
}

/// What the Dashboard's process is charged for: as its first page stands with its data, after every page once, and after
/// 10 and 100 rounds of them.
fn memory(edition: &Edition) -> i32 {
    let mut world = World::new(edition.plug);
    world.mode(&["rows 0"]);
    world.open(&[]);
    let say = |at: &str| {
        pause(2500);
        let held = car_platform::ownnumbers::heap().unwrap_or_default();
        println!(
            "{at:<28} private {:>6} KiB, the most in memory {:>6} KiB, on the heaps {:>6} of {:>6} KiB",
            elsewhere::private_bytes().0 >> 10,
            elsewhere::private_bytes().1 >> 10,
            held.0 >> 10,
            held.1 >> 10
        );
    };
    say("the first page");
    let pages = edition.pages;
    // Each page for the first time, by its number after the first's.
    for page in 1..pages {
        actions::next(&mut world);
        say(&format!("page {}", page + 1));
    }
    actions::next(&mut world);
    say("the first page again");
    let mut done = 1;
    for upto in [10, 100] {
        for _ in done * pages..upto * pages {
            actions::next(&mut world);
        }
        done = upto;
        say(&format!("after {upto} rounds of the pages"));
    }
    world.close();
    0
}
