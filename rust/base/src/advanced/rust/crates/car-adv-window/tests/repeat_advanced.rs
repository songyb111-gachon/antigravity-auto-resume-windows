//! The advanced edition's Dashboard done again and again, and what its process holds read: car-window's
//! tests/repeat_dashboard.rs with this edition's plug, and the pages only it has.
#[path = "../../../../../rust/crates/car-window/tests/repeat/actions.rs"]
mod actions;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/desk.rs"]
mod desk;
#[path = "../../../../../rust/crates/car-window/tests/repeat/helper.rs"]
mod helper;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/recorded.rs"]
mod meter;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/program.rs"]
mod program;
#[path = "../../../../../rust/crates/car-window/tests/repeat/run.rs"]
mod run;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/windows.rs"]
mod windows;
#[path = "../../../../../rust/crates/car-window/tests/repeat/world.rs"]
mod world;

use actions::{
    Action, changed, days, failed, goes, opened, opens, page, pages, pressed, unchanged,
};
use car_platform::ui::elsewhere;
use world::*;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

/// The window's own actions with this edition's pages in it, and what only they do.
const ACTIONS: [Action; 10] = [
    ("unchanged", 6, unchanged, &["refresh"]),
    ("changed", 6, changed, &["refresh"]),
    ("days", 2, days, &["day"]),
    ("failed", 3, failed, &["failed", "helper died"]),
    ("opened", 6, opened, &["opened"]),
    ("pages", 2, tabs, &["page", "scrolled", "Chat"]),
    ("features", 2, features, &["feature"]),
    ("questions", 3, questions, &["dialog"]),
    (
        "waits",
        2,
        waits,
        &["account wait", "report wait", "hourly wait", "chat wait"],
    ),
    ("mixed", 1, mixed, &["page", "feature", "dialog", "refresh"]),
];
const FEATURES: &str = "Advanced features";

fn tabs(w: &mut World, i: usize) {
    pages(w, i);
    for name in [FEATURES, "Chat"] {
        page(w, name);
        w.did(if name == "Chat" { name } else { "page" });
        actions::wheel(w, -6);
        actions::wheel(w, 6);
        pause(150);
    }
    page(w, "Overview");
}

/// The first feature chosen, whatever was: the list is what has the keys from here.
fn first(w: &mut World) {
    let row = actions::on(w, FEATURES, "row \"");
    page(w, FEATURES);
    w.press(w.window(), row);
    w.main_key(HOME);
    pause(120);
}
/// Every feature after another, each with its card read and drawn.
fn features(w: &mut World, _: usize) {
    first(w);
    for _ in 0..50 {
        w.main_key(ARROW_DOWN);
        pause(110);
        w.did("feature");
    }
    w.main_key(HOME);
    page(w, "Overview");
}

fn questions(w: &mut World, _: usize) {
    first(w);
    for said in [
        "button \"Keep it on",
        "button \"Turn every advanced feature off",
    ] {
        opens(w, FEATURES, said, pressed);
        w.front_key(TAB);
        goes(w);
        w.did("dialog");
    }
    page(w, "Overview");
}

/// What a card waits for, begun, read while it is still to come, and then come: repeatwindow.py's EDITION.
fn waits(w: &mut World, i: usize) {
    let main = w.window();
    first(w);
    // The report is written by a job that is asked after.
    w.mode(&["rows 0", "waits"]);
    let asked = w.asked("advanced-report-build");
    let press = |w: &mut World| w.reader().uses(main, "Write the report", "press");
    let mut said = press(w);
    for _ in 0..20 {
        if said.is_empty() && w.asked("advanced-report-build") > asked {
            break;
        }
        pause(500);
        said = press(w);
    }
    assert!(
        w.asked("advanced-report-build") > asked,
        "the report: {said}"
    );
    comes(w, "advanced-report-job");
    w.did("report wait");
    // The most an hour, a moment after it was changed.
    let asked = w.asked("advanced-ceiling");
    let said = w.reader().writes(main, HOURLY, ["22", "23"][i % 2]);
    until(
        "the hourly wait",
        || said.clone(),
        || {
            passes(1.);
            w.asked("advanced-ceiling") > asked
        },
    );
    w.did("hourly wait");
    // The accounts, on the feature that has them.
    first(w);
    w.mode(&["rows 0", "waits"]);
    up_to_the_account(w);
    comes(w, "advanced-account");
    w.did("account wait");
    // A turn of the chat's.
    w.mode(&["rows 0", "waits"]);
    let asked = w.asked("advanced-chat-read");
    if asked == 0 {
        opens(w, "Chat", "combo \"Conversation\"", pressed);
        w.main_key(ARROW_DOWN);
        w.main_key(ENTER);
    } else {
        page(w, "Chat");
    }
    w.until("the chat's read", |w| w.asked("advanced-chat-read") > asked);
    comes(w, "advanced-chat-read");
    w.did("chat wait");
    elsewhere::time_is(NOW);
    page(w, "Overview");
}
/// Up the list from its end, a row once the one before is read, to the feature whose card asks after the account: how far that
/// is, is found the first time.
fn up_to_the_account(w: &World) {
    static ROW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let known = ROW.load(std::sync::atomic::Ordering::Relaxed);
    let asked = w.asked("advanced-account");
    for row in 1..=60 {
        let read = w.asked("advanced-statement");
        w.main_key(if row == 1 { END } else { ARROW_UP });
        w.until("the next feature", |w| w.asked("advanced-statement") > read);
        for _ in 0..if known == 0 { 40 } else { 0 } {
            if w.asked("advanced-account") > asked {
                ROW.store(row, std::sync::atomic::Ordering::Relaxed);
                return;
            }
            pause(25);
        }
        if row == known {
            return w.until("the account", |w| w.asked("advanced-account") > asked);
        }
    }
    panic!("no feature asks after the account");
}
const HOURLY: &str = "Sends an hour, all advanced features together";
/// The window's time goes on, and with it what it waits for.
fn passes(seconds: f64) {
    static PASSED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let passed = PASSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 60;
    elsewhere::time_is(NOW + f64::from(passed) * seconds);
    pause(120);
}
/// `command` is asked again while the answer is that it is still to come, and once more when it has.
fn comes(w: &World, command: &str) {
    for mode in [&["rows 0", "waits"][..], &["rows 0"]] {
        w.mode(mode);
        let asked = w.asked(command);
        w.until(command, |w| {
            passes(3.);
            w.asked(command) > asked
        });
    }
    pause(200);
}

fn mixed(w: &mut World, _: usize) {
    let every: [actions::Do; 6] = [tabs, changed, features, questions, failed, unchanged];
    for at in w.order.order(every.len()) {
        every[at](w, 0);
    }
}

/// tests/repeat/record_given.py: a command and its reply on each line.
fn own(command: &str, waits: bool) -> Option<String> {
    let reply = |result: &str| {
        Some(format!(
            r#"{{"ok":true,"result":{{"done":true,{result}}}}}"#
        ))
    };
    if waits {
        return match command {
            "advanced-account" => reply(r#""switch":"waiting""#),
            "advanced-accounts" => reply(r#""add_state":"waiting","accounts":[]"#),
            "advanced-report-build" => reply(r#""job":"one""#),
            "advanced-report-job" => reply(r#""status":"running""#),
            "advanced-chat-read" => reply(r#""turns":[{"status":"inProgress"}],"messages":[]"#),
            _ => None,
        };
    }
    let mut lines = include_str!("repeat/given.txt").lines();
    lines.find_map(|line| {
        let (name, reply) = line.split_once(' ')?;
        (name == command).then(|| reply.to_owned())
    })
}

fn main() {
    std::process::exit(run::main(&run::Edition {
        name: "repeat_advanced",
        actions: &ACTIONS,
        pages: actions::PAGES.len() + 2,
        plug: || Box::new(car_adv_window::Advanced::default()),
        // 199 KB more or less with not one block more, whichever page or feature was read last.
        last: 256 << 10,
        more: own,
    }))
}
