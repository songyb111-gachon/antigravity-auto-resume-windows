//! The notification area's surfaces done again and again, and what the process holds read: tests/repeatcheck/repeatcheck.py
//! for the watcher's host in Rust. They live in the watcher's own process, so what one of them keeps the watcher keeps.
//!
//! Each action is a process of its own on a desktop of its own, where the real windows are really shown and nobody sees
//! them (`car_platform::ui::elsewhere`): the real pump, icon, popup, menus, tip and cards, driven by the messages Windows
//! and the shell send (repeat/actions.rs) and read by windows.rs. Not libtest's: a window is never shown by a program that
//! did not understand what it was asked.
//!
//! ```text
//! cargo test -p car-tray --test repeat_tray                    every action, CAR_REPEAT_JOBS at once
//! CAR_REPEAT_ONLY=popup,card CAR_REPEAT_SEED=7 cargo test ...  these, in this order
//! cargo test -p car-tray --test repeat_tray -- memory 1000     private bytes before a window, after one popup and card,
//!                                                              after 100 popups and after 1000
//! ```
#[path = "repeat/actions.rs"]
mod actions;
#[path = "../../car-harness/tests/repeat/recorded.rs"]
mod meter;
#[path = "../../car-harness/tests/repeat/program.rs"]
mod program;
#[path = "../../car-harness/tests/repeat/windows.rs"]
mod windows;
#[path = "repeat/world.rs"]
mod world;

use car_platform::ui::elsewhere;
use world::World;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

/// What Windows holds on its own heaps for each repetition of an action (STEP-REPWIN.md); Rust's own blocks do not move by
/// one in any. `asked`: 8 to 84 KB over the 12 judged, in nine readings of a process that has just begun, and 720 bytes a
/// repetition over 480 - 180 for each window another process reads, for as long as was looked. `refused`: 1,300 to 1,840 for a
/// thread with a menu of Windows' own in it, once for each time ours did not get the keyboard; the same calls from a
/// program without our code hold 200 to 300, and the rest is not explained. `mixed`: seven actions a repetition, 43 to 87 KB
/// over the 6 judged.
const HELD: [(&str, i64); 3] = [("asked", 4096), ("refused", 2048), ("mixed", 14 << 10)];

fn main() {
    let args = program::asked();
    let asked: Vec<&str> = args.iter().map(String::as_str).collect();
    let code = match asked[..] {
        ["--list"] => {
            println!("repeat_tray: test");
            0
        }
        [] => every(),
        ["reader"] => {
            // Places in the pixels of the screen, as a screen reader's own manifest asks for them.
            let _pixels = car_platform::ui::dpi::PerMonitor::enter();
            i32::from(!elsewhere::serve())
        }
        ["one", "memory"] if elsewhere::here() => memory(),
        ["one", name] if elsewhere::here() => one(name),
        ["memory"] => i32::from(!matches!(again(&own(), "memory"), Ok(0))),
        _ => {
            eprintln!("repeat_tray does not know {asked:?}");
            2
        }
    };
    std::process::exit(code)
}

/// The host's own heap: what a process commits is another heap's story without it.
fn own() -> elsewhere::Program {
    elsewhere::Program::with(include_bytes!("../../car-bin/host.manifest"))
}
fn again(program: &elsewhere::Program, name: &str) -> std::io::Result<i32> {
    elsewhere::again(program, &["one", name], &[("CAR_REPEAT_ONLY", name)])
}

/// Every action asked for, each in a process of its own.
fn every() -> i32 {
    let program = own();
    let names = actions::ACTIONS.iter().map(|each| each.0);
    program::every("tray", names, |name| again(&program, name))
}

fn one(name: &str) -> i32 {
    assert!(
        car_platform::memprobe::segment_heap(),
        "not the host's heap"
    );
    let (_, times, act, must) = actions::ACTIONS
        .into_iter()
        .find(|each| each.0 == name)
        .expect("an action");
    let times = meter::asked("CAR_REPEAT_TIMES", times as u64) as usize;
    let mut world = World::new();
    if name == "icon" {
        world.expected = vec!["tray tip card waits: "];
    }
    if name == "refused" || name == "mixed" {
        world.expected = vec![actions::CARD_REFUSED, actions::CALL_REFUSED];
    }
    let mut rooms = windows::ROOMS;
    // What Windows keeps for each repetition for a while, in bytes on its heaps.
    let held = HELD.iter().find(|each| each.0 == name);
    rooms[windows::NATIVE].each = held.map_or(0, |each| each.1);
    let first = world.first;
    let world = std::cell::RefCell::new(world);
    let found = windows::check(
        name,
        times,
        &rooms,
        &[],
        // Which look comes first is the seed's too.
        &mut |i| act(&mut world.borrow_mut(), i + first),
        &mut || world.borrow_mut().rest(),
    );
    let world = world.into_inner();
    let mut wrong = Vec::new();
    for each in must {
        if world.done.get(each).copied().unwrap_or(0) + world.posted(each) == 0 {
            wrong.push(format!("never did: {each}"));
        }
    }
    wrong.extend(world.said().iter().map(|line| format!("it logged: {line}")));
    println!("    told twice to go: {}", world.nudged);
    if world.nudged > times {
        wrong.push(format!(
            "{} surfaces had to be told twice to go",
            world.nudged
        ));
    }
    let code = program::verdict(&found, wrong);
    world.end();
    code
}

/// What a process with only the tray in it is charged for: before its first window, after one popup and one card, and
/// after 100 and 1,000 popups, each look in turn.
fn memory() -> i32 {
    let mut world = World::new();
    let say = |at: &str| {
        world::pause(2000);
        let held = car_platform::ownnumbers::heap().unwrap_or_default();
        println!(
            "{at:<28} private {:>6} KiB, the most in memory {:>6} KiB, on the heaps {:>6} of {:>6} KiB",
            elsewhere::private_bytes().0 >> 10,
            elsewhere::private_bytes().1 >> 10,
            held.0 >> 10,
            held.1 >> 10
        );
    };
    say("the icon, no window yet");
    actions::open_and_close(&mut world, 0);
    actions::come_and_go(&mut world, 0);
    say("after a popup and a card");
    let mut done = 1;
    for upto in [100, 1000] {
        while done < upto {
            actions::open_and_close(&mut world, done);
            done += 1;
        }
        say(&format!("after {upto} popups"));
    }
    world.end();
    0
}
