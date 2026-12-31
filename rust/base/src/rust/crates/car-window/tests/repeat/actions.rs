//! One repetition of each action of the Dashboard, as repeatwindow.py has them: `act(world, i)`. Each ends with the window as
//! it was - no dialog, no list, the first page - or closed, and says what it did (`World::done`).
//!
//! | here | there |
//! |---|---|
//! | unchanged, changed, failed, late | the same: the refresh |
//! | days | the same through a day: what a window that stays open does |
//! | pages | the same, with the pages and lists scrolled |
//! | opened | the same, in six looks |
//! | dialogs | questions, and what of `shown` is a dialog |
//! | shown | tips, lists, menus, the version's own light, the window hidden and back, moved and sized |
//! | looks | what changes under a window that is open: contrast, the text size, the day, another theme that finds no other window |
//! | device | a graphics device lost and made again |
//! | mixed | the same, in a seeded order |
// The advanced edition takes its own from these.
#![allow(dead_code)]

use car_platform::ui::elsewhere::{self, Look};

use crate::world::*;

pub type Do = fn(&mut World, usize);
/// The action, N, what it does, and what it must be seen to do.
///
/// Every action comes back to the same turn of what it goes through after N, or a reading would be of another page.
pub type Action = (&'static str, usize, Do, &'static [&'static str]);
pub const ACTIONS: [Action; 12] = [
    ("unchanged", 6, unchanged, &["refresh"]),
    ("changed", 6, changed, &["refresh"]),
    ("days", 2, days, &["day"]),
    ("failed", 3, failed, &["failed", "helper died"]),
    ("late", 4, late, &["late"]),
    ("pages", 2, pages, &["page", "scrolled"]),
    ("opened", 6, opened, &["opened"]),
    ("dialogs", 2, dialogs, &["dialog"]),
    (
        "shown",
        2,
        shown,
        &["tip", "list", "menu", "hidden", "sized"],
    ),
    ("looks", 12, looks, &["look", "another window"]),
    ("device", 3, device, &["device lost"]),
    (
        "mixed",
        1,
        mixed,
        &["page", "dialog", "refresh", "failed", "list"],
    ),
];
pub const PAGES: [&str; 6] = [
    "Overview",
    "Pending",
    "History",
    "Statistics",
    "Diagnostics",
    "Settings",
];

/// A press on a page's tab, and the time it takes to come in.
pub fn page(w: &mut World, name: &str) {
    let (main, at) = (w.window(), tab(w, name));
    w.press(main, at);
    pause(260);
}
fn tab(w: &mut World, name: &str) -> (i32, i32) {
    let main = w.window();
    let at = w.place(main, "", &format!("tab \"{name}\""));
    at.expect("a tab")
}
/// Where the first thing of a page stands that says so. The page is read once, when it is the one that shows: another can
/// have a thing that is called the same.
pub fn on(w: &mut World, name: &str, said: &str) -> (i32, i32) {
    let began = std::time::Instant::now();
    loop {
        if let Some(at) = w.known(name, said) {
            return at;
        }
        assert!(began.elapsed().as_secs() < 120, "no {said} on {name}");
        page(w, name);
        let (main, tab) = (w.window(), format!("tab \"{name}\""));
        let all = w.read(main, name);
        let here = |line: &str| line.starts_with(&tab) && line.ends_with(" chosen");
        if !all.iter().any(|(line, _)| here(line)) {
            w.forget(name);
        }
    }
}
/// Presses it until something stands over the window: its page first each time, as a window that is still busy with the
/// one before takes no press.
pub fn opens(w: &mut World, name: &str, said: &str, how: fn(&World, (i32, i32))) {
    let (tab, at) = (tab(w, name), on(w, name, said));
    w.insist(
        said,
        |w| {
            w.press(w.window(), tab);
            pause(200);
            how(w, at);
        },
        |w| w.over() > 0,
    );
    pause(250);
}
/// The first recovery chosen: none is once the list was empty, as after a refusal, and its buttons are then nobody's.
pub fn first_row(w: &mut World) {
    let at = on(w, "Pending", "row \"example-project\"");
    page(w, "Pending");
    w.press(w.window(), at);
    pause(120);
}
pub fn pressed(w: &World, at: (i32, i32)) {
    w.press(w.window(), at)
}
/// Escape until nothing stands over the window.
pub fn goes(w: &World) {
    w.insist("its end", |w| w.front_key(ESCAPE), |w| w.over() == 0);
    pause(60);
}
pub fn refreshed(w: &World) {
    let before = w.asked("dashboard");
    w.insist(
        "a refresh",
        |w| w.main_key(F5),
        // A helper that was replaced begins to count anew.
        |w| w.asked("dashboard") != before,
    );
    pause(60);
}

pub fn unchanged(w: &mut World, i: usize) {
    page(w, PAGES[i % 3]);
    for _ in 0..4 {
        refreshed(w);
        w.did("refresh");
    }
}
/// Rows come, go to History and are gone, on the page that shows them.
pub fn changed(w: &mut World, i: usize) {
    page(w, PAGES[i % 3]);
    for rows in ["rows 0", "rows 1", "rows 2", "rows 1", "rows 0"] {
        w.mode(&[rows]);
        refreshed(w);
        w.did("refresh");
    }
}
/// The window that stays open: a day with the page as it was left, read again each hour, its countdowns, ages and dates
/// going on, and the day's look with them.
pub fn days(w: &mut World, _: usize) {
    for hour in 0..24 {
        // Each of the three that show what is read for eight hours.
        if hour % 8 == 0 {
            page(w, PAGES[hour as usize / 8]);
        }
        elsewhere::time_is(NOW + f64::from(hour) * 3601.);
        if hour == 12 {
            elsewhere::look_as(Look {
                day: (2026, 12, 25),
                ..PLAIN
            });
        }
        w.mode(&[["rows 0", "rows 1", "rows 2"][hour as usize % 3]]);
        refreshed(w);
    }
    elsewhere::look_as(PLAIN);
    elsewhere::time_is(NOW);
    w.did("day");
}
/// The core says no, and then its helper ends in the middle of an answer: another is started.
pub fn failed(w: &mut World, i: usize) {
    page(w, PAGES[i % 3]);
    w.mode(&["fails"]);
    refreshed(w);
    w.did("failed");
    w.mode(&["rows 0"]);
    refreshed(w);
    if i.is_multiple_of(3) {
        w.mode(&["dies"]);
        w.main_key(F5);
        pause(300);
        w.mode(&["rows 0"]);
        w.did("helper died");
    }
    refreshed(w);
}
/// An answer that comes when the page that asked has gone.
pub fn late(w: &mut World, i: usize) {
    page(w, PAGES[1 + i % 4]);
    w.mode(&["late"]);
    w.main_key(F5);
    page(w, "Overview");
    pause(800);
    w.mode(&["rows 0"]);
    refreshed(w);
    w.did("late");
}

/// Every page in turn, to its end and back, a tick on each.
pub fn pages(w: &mut World, _: usize) {
    for name in PAGES {
        page(w, name);
        w.did("page");
        wheel(w, -6);
        wheel(w, 6);
        w.did("scrolled");
        pause(120);
    }
    page(w, "Overview");
}
/// The next page, by the keys and so without anybody who listens: what `memory` reads. After the last comes the first.
pub fn next(w: &mut World) {
    w.main_key(ARROW_RIGHT);
    pause(280);
}
pub fn wheel(w: &World, notches: i32) {
    let main = w.standing(MAIN)[0].clone();
    let [left, top, right, bottom] = main.at;
    let at = point((left + right) / 2, (top + bottom) / 2);
    let one = 120 * notches.signum();
    for _ in 0..notches.abs() {
        w.to(WHEEL, (one as u32 as usize & 0xffff) << 16, at);
        pause(20);
    }
}

/// The looks a window opens in.
pub const LOOKS: [&[&str]; 6] = [
    &["--theme=light"],
    &["--theme=dark", "--page=pending"],
    &["--theme=light", "--design=classic", "--page=history"],
    &["--theme=dark", "--design=classic", "--page=settings"],
    &["--theme=light", "--maximized"],
    &["--theme=dark", "--page=diagnostics"],
];
/// A window opened, looked at and closed, its helper with it.
pub fn opened(w: &mut World, i: usize) {
    if w.is_open() {
        w.close();
    }
    let day = [(2026, 5, 9), (2026, 12, 25), (2027, 1, 1)][i % 3];
    elsewhere::look_as(Look {
        contrast: i % 6 == 4,
        day,
        ..PLAIN
    });
    w.open(LOOKS[i % 6]);
    // One device of the graphics card's lost in each: a third within a minute, and a window draws without the card.
    elsewhere::lose_device();
    w.main_key(ARROW_RIGHT);
    pause(300);
    w.close();
    w.did("opened");
}

/// The dialogs a person opens from the pages, each closed by its Escape.
const DIALOGS: [(&str, &str); 7] = [
    ("Pending", "button \"Timeline\""),
    ("Pending", "button \"Cancel all\""),
    ("History", "button \"Clear history\""),
    ("Diagnostics", "button \"Search the log"),
    ("Diagnostics", "button \"Check why a failure"),
    ("Diagnostics", "button \"Compatibility report"),
    ("Diagnostics", "button \"Install another version"),
];
pub fn dialogs(w: &mut World, _: usize) {
    first_row(w);
    for (name, button) in DIALOGS {
        opens(w, name, button, pressed);
        w.did("dialog");
        for key in [TAB, TAB, ARROW_DOWN] {
            w.front_key(key);
        }
        goes(w);
    }
    page(w, "Overview");
}

/// What shows itself beside the window, and the window itself hidden, back, moved and sized.
pub fn shown(w: &mut World, _: usize) {
    let main = w.window();
    // The tip of a button, by its rest under the pointer.
    let at = on(w, "Pending", "button \"Rescan\"");
    page(w, "Pending");
    elsewhere::post(main, MOVE, 0, point(at.0, at.1));
    pause(700);
    w.to(LEAVE, 0, 0);
    w.did("tip");
    // A row's menu, and a list that drops.
    opens(w, "Pending", "row \"example-project\"", |w, at| {
        w.to(CONTEXT, w.window() as usize, w.on_screen(at))
    });
    w.front_key(ARROW_DOWN);
    goes(w);
    w.did("menu");
    opens(w, "Statistics", "combo \"Period\"", pressed);
    w.main_key(ARROW_DOWN);
    goes(w);
    w.did("list");
    // The version's own light, by its presses.
    let pill = w
        .place(main, "", "text \"<version>\"")
        .expect("the version");
    for _ in 0..7 {
        w.press(main, pill);
        pause(40);
    }
    // Minimised and back, larger and back.
    for (command, name) in [
        (0xf020, "hidden"),
        (0xf120, "hidden"),
        (0xf030, "sized"),
        (0xf120, "sized"),
    ] {
        w.to(COMMAND, command, 0);
        pause(350);
        w.did(name);
    }
    page(w, "Overview");
}

/// What changes under an open window.
pub fn looks(w: &mut World, i: usize) {
    let all = [
        Look {
            contrast: true,
            ..PLAIN
        },
        Look {
            day: (2026, 12, 25),
            ..PLAIN
        },
        Look {
            day: (2027, 1, 1),
            ..PLAIN
        },
        PLAIN,
    ];
    for look in all {
        elsewhere::look_as(look);
        w.to(SETTINGS, 0, 0);
        // The day is looked at once a second.
        pause(1150);
        w.did("look");
    }
    // Another theme in the settings opens another window in this one's place. Here none comes, and this one goes on.
    // It does not ask twice for the look that did not come.
    let before = w.started();
    let (theme, design) = [("dark", "soft"), ("dark", "classic"), ("light", "classic")][i % 3];
    w.settings(theme, design);
    w.until("another window's start", |w| w.started() > before);
    w.did("another window");
    pause(300);
    refreshed(w);
}

pub fn device(w: &mut World, i: usize) {
    elsewhere::lose_device();
    page(w, PAGES[3 + i % 3]);
    w.did("device lost");
    page(w, "Overview");
}

pub fn mixed(w: &mut World, _: usize) {
    let every: [Do; 7] = [unchanged, changed, failed, late, pages, dialogs, shown];
    for at in w.order.order(every.len()) {
        every[at](w, 0);
    }
}
