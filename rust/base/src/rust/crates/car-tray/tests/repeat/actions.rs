//! One repetition of each action of the notification area, as RepeatActions.cs has them: `act(world, i)` in the i-th of
//! six looks. Each ends with everything it opened gone, and says what it did (`World::did`), which `MUST` holds it to.
use std::time::{Duration, Instant};

use car_brand::tray_motion::*;
use car_machine::json::Value;
use car_platform::ui::elsewhere::{self, Standing};
use car_platform::ui::taskbar::Icon;
use car_platform::ui::tray::{Change, Tray};
use car_tray::wire::decode;

use crate::world::*;

pub type Do = fn(&mut World, usize);
/// The action, N, what it does, and what it must be seen to do: a count of `World::did`, or an action the core was asked.
pub const ACTIONS: [(&str, usize, Do, &[&str]); 12] = [
    ("frames", 6, frames, &["frame", "removed"]),
    (
        "icon",
        6,
        icon,
        &[
            "added again",
            "changed again",
            "changed",
            "entry 1",
            "entry 2",
            "entry 3",
            "entry 4",
            "entry 5",
            "entry 6",
            "open_dashboard",
            "toggle",
            "stop",
            "disarm_power",
            "failure_seen",
        ],
    ),
    ("tip", 12, tip, &["tip", "tip by itself"]),
    (
        "popup",
        6,
        popup,
        &[
            "opened before the first read",
            "set_interruption_recovery",
            "set_enabled",
            "row menu",
            "submenu",
            "postpone",
        ],
    ),
    ("menu", 6, menu, &["menu", "chosen", "left", "escaped"]),
    (
        "card",
        6,
        card,
        &["card", "stayed", "notice_action", "notice_complete"],
    ),
    (
        "stack",
        6,
        stack,
        &["card", "pushed out", "by itself", "notice_complete"],
    ),
    ("look", 6, look, &["look"]),
    ("image", 6, image, &["looks"]),
    (
        "refused",
        6,
        refused,
        &["card refused", "call refused", "Windows' own menu"],
    ),
    ("asked", 6, asked, &["asked", "answered", "gone"]),
    (
        "mixed",
        3,
        mixed,
        &["tip", "row menu", "chosen", "card", "look", "asked"],
    ),
];

/// The icon's frames as its frame timer makes them - drawn, made an icon of Windows', handed to the shell, the one before
/// destroyed - in every state through one whole watching loop, over each day's look at a small and a large icon.
fn frames(w: &mut World, i: usize) {
    let looks = [None, Some("christmas"), Some("new_year")];
    let day = looks[i % looks.len()];
    let size = if i.is_multiple_of(2) { 20 } else { 24 };
    let frames = IconFrames::new(size, ICON_MOTION.at("tray_fine").i(), day).unwrap();
    let mut tray = Tray::new(std::path::Path::new(ICO)).unwrap();
    tray.notify(Change::Add, "Example", true);
    for state in ["watching", "recovering", "waiting", "failed", "idle"] {
        let (mut ms, mut last) = (0., None);
        while ms < 22_000. {
            let (at, level) = icon_frame(Some(state), ms, false, frames.fine).unwrap();
            let colour =
                icon_level_colour(icon_head_colour(Some(state)).unwrap(), level as f64).unwrap();
            if last.replace((at, colour)) != Some((at, colour)) {
                let image = Icon::new(size as u32, &frames.compose(at, colour).unwrap());
                tray.replace(Some(image.unwrap()), Change::Frame, "", false);
                w.did("frame");
            }
            let pace = icon_frame_ms(Some(state), ms, false, frames.fine).unwrap();
            ms += pace.map_or(1000., |pace| pace as f64);
        }
    }
    let removed = w.shell.told()[2];
    drop(tray);
    if w.shell.told()[2] > removed {
        w.did("removed");
    }
}

/// The whole icon: every snapshot with its second and its frames, the session locked and unlocked, Explorer begun again,
/// the words, the day and the theme changed (the frames drawn again), a hover nobody tells of, and every entry of its
/// menu chosen.
fn icon(w: &mut World, i: usize) {
    let told = w.shell.told();
    w.look(i);
    for snapshot in 0..TURN {
        w.snapshot(snapshot, &Value::Null);
        for _ in 0..3 {
            w.tick();
            pause(35);
        }
    }
    for change in [7, 8] {
        w.to(w.tray(), SESSION, change, 0);
    }
    w.icon(MOVE as isize);
    w.to(w.tray(), TIMER, 3, 0);
    let [added, .., spoke] = w.shell.told();
    w.to(w.tray(), elsewhere::restarted(), 0, 0);
    // With its version too: refused below in its place, the icon would take no click as this shell sends it.
    w.until("the icon again", |w| {
        w.shell.told()[0] > added && w.shell.told()[4] > spoke
    });
    pause(40);
    w.did("added again");
    // A change Explorer refuses, asked for again a second later; nothing is added beside what is there.
    let [added, changed, ..] = w.shell.told();
    w.shell.refuses();
    w.insist(
        "a refusal",
        |w| {
            w.snapshot(0, &Value::Null);
            w.snapshot(2, &Value::Null);
        },
        |w| w.shell.refused(),
    );
    w.tick();
    w.until("the change again", |w| w.shell.told()[1] > changed);
    assert_eq!(w.shell.told()[0], added, "added beside itself");
    w.did("changed again");
    let mut power = w.snapshots[2].clone();
    put(&mut power, "power_armed", decode(r#"{"action":"sleep"}"#));
    let popup = w.variants[i % TURN].popup.clone();
    // Open Dashboard, Open the popup, Show what is waiting, Pause, Don't sleep, Stop, in the menu's own order.
    for (down, (entry, asked)) in [
        (1, "open_dashboard"),
        (6, ""),
        (4, "open_dashboard"),
        (2, "toggle"),
        (5, "disarm_power"),
        (3, "stop"),
    ]
    .into_iter()
    .enumerate()
    {
        w.says(&power, &popup);
        let before = w.posted(asked);
        w.icon(CONTEXT as isize);
        let menu = w.shown(MENU, 1);
        w.insist(
            "the entry's choice",
            |w| {
                w.key(menu.window, HOME);
                for _ in 0..down {
                    w.key(menu.window, ARROW_DOWN);
                }
                w.key(menu.window, ENTER)
            },
            |w| match entry {
                6 => !w.standing(POPUP).is_empty(),
                _ => w.posted(asked) > before,
            },
        );
        if entry == 6 {
            let popup = w.shown(POPUP, 1);
            w.key(popup.window, ESCAPE);
            w.gone(POPUP);
        }
        w.gone(MENU);
        w.did(
            [
                "", "entry 1", "entry 2", "entry 3", "entry 4", "entry 5", "entry 6",
            ][entry],
        );
    }
    // A failure nobody has seen is seen once the popup stands.
    let seen = w.posted("failure_seen");
    w.snapshot(3, &popup);
    pause(40);
    w.tick();
    // A click within half a second of the popup's end is the one that ended it.
    pause(520);
    w.icon(SELECT);
    let open = w.shown(POPUP, 1);
    w.until("the failure seen", |w| w.posted("failure_seen") > seen);
    w.key(open.window, ESCAPE);
    w.gone(POPUP);
    if w.shell.told()[1] > told[1] {
        w.did("changed");
    }
}

/// The shell's word that the pointer rests on the icon, until the tip stands: none opens while a menu is still ending.
fn hover(w: &World) {
    let stands = |w: &World| !w.standing(TIP).is_empty();
    w.insist("the tip", |w| w.icon(HOVER), stands);
}

/// The tooltip card: shown by the shell's word, faded in, its light and its second, and gone by the shell's word or,
/// once a turn, by itself after the pointer left.
fn tip(w: &mut World, i: usize) {
    w.look(i);
    w.snapshot(i, &Value::Null);
    w.tick();
    pause(20);
    hover(w);
    let tip = w.shown(TIP, 1);
    pause(200);
    w.did("tip");
    if i % TURN == TURN - 1 {
        // The next snapshot's words in its next second, and then nobody's pointer.
        w.snapshot(i + 1, &Value::Null);
        pause(1050);
        w.point(i, (5, 5), true);
        w.ended(TIP);
        w.did("tip by itself");
    } else {
        w.to(tip.window, SETTINGS, 0, 0);
        pause(40);
        w.icon(UNHOVER);
    }
    w.gone(TIP);
}

/// The popup opened before the core's first read, which comes while it stands; the pointer over all of it, its switch
/// pressed and answered, a row's menu with a submenu, the next view, the keyboard, and closed one way or another.
fn popup(w: &mut World, i: usize) {
    w.reader();
    w.look(i);
    let (now, next) = (
        w.variants[i % TURN].popup.clone(),
        w.variants[(i + 1) % TURN].popup.clone(),
    );
    let mut unread = now.clone();
    put(&mut unread, "read", false);
    w.snapshot(i, &unread);
    w.wait_for_unread();
    let began = Instant::now();
    w.icon(DOUBLE);
    let open = w.shown(POPUP, 1);
    // The read is sent only below: the popup stands at once with its words for loading, and no longer waits for it.
    if began.elapsed() < Duration::from_millis(250) {
        w.did("opened before the first read");
    }
    w.snapshot(i, &now);
    pause(200);
    let open = again(w, POPUP, open);
    w.sweep(&open);
    if w.variants[i % TURN].tasks > 0 {
        let at = w.place(POPUP, "check", i).expect("a switch");
        let before = w.posted("set_interruption_recovery");
        w.insist(
            "the switch's action",
            |w| {
                w.snapshot(i, &now);
                w.press(open.window, at)
            },
            |w| w.posted("set_interruption_recovery") > before,
        );
        w.snapshot(i, &now);
        row_menu(w, i, &open, at);
    } else {
        let before = w.posted("set_enabled");
        w.key(open.window, TAB);
        w.insist(
            "the button's action",
            |w| {
                w.snapshot(i, &now);
                w.key(open.window, SPACE)
            },
            |w| w.posted("set_enabled") > before,
        );
    }
    w.snapshot(i, &next);
    pause(60);
    w.key(open.window, TAB);
    w.key(open.window, ARROW_UP);
    match i % 3 {
        0 => {
            pause(620u64.saturating_sub(began.elapsed().as_millis() as u64));
            w.icon(SELECT)
        }
        1 => w.key(open.window, ESCAPE),
        _ => w.to(open.window, ACTIVATE, 0, 0),
    }
    w.gone(POPUP);
}
/// Where the window stands now: its size is its picture's, which comes after it.
fn again(w: &World, class: &str, before: Standing) -> Standing {
    let all = w.standing(class).into_iter();
    all.last().unwrap_or(before)
}
fn row_menu(w: &mut World, i: usize, popup: &Standing, at: (i32, i32)) {
    let [left, top, ..] = popup.at;
    let there = point(left + at.0, top + at.1);
    w.to(popup.window, CONTEXT, 0, there);
    let menu = w.shown(MENU, 1);
    pause(30);
    let menu = again(w, MENU, menu);
    w.sweep(&menu);
    w.did("row menu");
    // The keyboard goes to the deepest that is open, whichever window hears it. On a busy PC the pointer rested on an entry
    // as it went by and opened its submenu, which a later rest closes again: so until it stands.
    let right_to_left = i % TURN == 2;
    w.until("the submenu", |w| {
        if w.standing(MENU).len() == 1 {
            w.key(menu.window, HOME);
            w.key(
                menu.window,
                if right_to_left {
                    ARROW_LEFT
                } else {
                    ARROW_RIGHT
                },
            );
            pause(60);
        }
        w.standing(MENU).len() == 2
    });
    w.did("submenu");
    pause(30);
    match i % 3 {
        0 => {
            let before = w.posted("postpone");
            w.insist(
                "the row's action",
                |w| w.key(menu.window, ENTER),
                |w| w.posted("postpone") > before,
            );
        }
        1 => {
            w.key(menu.window, ESCAPE);
            w.key(menu.window, ESCAPE)
        }
        _ => w.key(menu.window, ALT),
    }
    w.gone(MENU);
}

/// The icon's menu: opened at the pointer and faded in, the pointer over every entry, the arrow keys, and closed by a
/// choice, by Escape or by another window's turn.
fn menu(w: &mut World, i: usize) {
    w.look(i);
    w.snapshot(i, &Value::Null);
    w.icon(CONTEXT as isize);
    let menu = w.shown(MENU, 1);
    w.did("menu");
    pause(170);
    let menu = again(w, MENU, menu);
    w.sweep(&menu);
    for key in [ARROW_DOWN, ARROW_DOWN, ARROW_UP, END, HOME] {
        w.key(menu.window, key);
    }
    match i % 3 {
        0 => {
            let before = w.posted("open_dashboard");
            w.insist(
                "the choice",
                |w| {
                    w.key(menu.window, HOME);
                    w.key(menu.window, ENTER)
                },
                |w| w.posted("open_dashboard") > before,
            );
            w.did("chosen");
        }
        1 => {
            w.key(menu.window, ESCAPE);
            w.did("escaped");
        }
        _ => {
            w.to(menu.window, ACTIVATE, 0, 0);
            w.did("left");
        }
    }
    w.gone(MENU);
}

/// A popup that comes in, stands and goes.
pub fn open_and_close(w: &mut World, i: usize) {
    let view = w.look(i).popup.clone();
    w.snapshot(i, &view);
    w.icon(DOUBLE);
    let open = w.shown(POPUP, 1);
    pause(220);
    w.key(open.window, ESCAPE);
    w.gone(POPUP);
}

/// A card that comes in, stands and is sent away.
pub fn come_and_go(w: &mut World, i: usize) {
    let view = w.look(i).card.clone();
    w.notice("a", view, true);
    let card = w.shown(CARD, 1);
    pause(420);
    w.to(card.window, RIGHT_UP, 0, point(30, 30));
    w.gone(CARD);
}

/// One notification card: come in, its light, the pointer over it and gone from it, and its button pressed. What the core
/// does not do keeps it there, saying so, until it is sent away.
fn card(w: &mut World, i: usize) {
    w.reader();
    let view = w.look(i).card.clone();
    let before = (w.posted("notice_action"), w.posted("notice_complete"));
    w.notice("a", view, true);
    let card = w.shown(CARD, 1);
    pause(380);
    let card = again(w, CARD, card);
    w.did("card");
    w.sweep(&card);
    let at = w.place(CARD, "button", i).expect("a button");
    let refused = i.is_multiple_of(2);
    w.refuses(refused);
    w.insist(
        "the card's action",
        |w| w.press(card.window, at),
        |w| w.posted("notice_action") > before.0,
    );
    if refused {
        // Its answer read and its words drawn; one that asks the core for nothing is gone by now.
        pause(400);
        w.refuses(false);
        for each in w.standing(CARD) {
            w.to(each.window, RIGHT_UP, 0, point(30, 30));
            w.did("stayed");
        }
    }
    w.until("the card's answer", |w| {
        w.posted("notice_complete") > before.1
    });
    w.gone(CARD);
}

/// Cards about four conversations: one in the place of another about the same one, one pushed out by the newest, the
/// pointer over one while the rest wait, one pressed away, and the rest gone - once a turn by themselves.
fn stack(w: &mut World, i: usize) {
    let view = w.look(i).card.clone();
    let done = w.posted("notice_complete");
    let alone = i.is_multiple_of(TURN);
    for key in ["a", "b", "a", "c", "d"] {
        w.notice(key, view.clone(), !alone);
        w.did("card");
        pause(140);
    }
    pause(600);
    let all = w.standing(CARD);
    if all.len() < 5 {
        w.did("pushed out");
    }
    if let Some(one) = all.last() {
        w.sweep(one);
    }
    if alone {
        w.ended(CARD);
        w.did("by itself");
    } else {
        w.until("the cards' end", |w| {
            let left = w.standing(CARD);
            for each in &left {
                w.to(each.window, RIGHT_UP, 0, point(30, 30));
            }
            pause(60);
            // One that waited for its place comes only now.
            left.is_empty() && w.posted("notice_complete") >= done + 5
        });
    }
    w.gone(CARD);
    w.until("every card's answer", |w| {
        w.posted("notice_complete") >= done + 5
    });
}

/// An open popup, a tip and a card through every theme, design, contrast, language, text size and day.
fn look(w: &mut World, i: usize) {
    let one = w.look(i);
    let (view, popup) = (one.card.clone(), one.popup.clone());
    w.notice("a", view, true);
    w.shown(CARD, 1);
    hover(w);
    turns(w, i);
    w.icon(UNHOVER);
    w.gone(TIP);
    w.snapshot(i, &popup);
    w.icon(DOUBLE);
    let popup = w.shown(POPUP, 1);
    turns(w, i);
    w.key(popup.window, ESCAPE);
    w.gone(POPUP);
    for each in w.standing(CARD) {
        w.to(each.window, RIGHT_UP, 0, point(30, 30));
    }
    w.gone(CARD);
}
fn turns(w: &mut World, i: usize) {
    for turn in 1..=TURN {
        w.look(i + turn);
        for class in [POPUP, TIP, CARD] {
            for each in w.standing(class) {
                w.to(each.window, SETTINGS, 0, 0);
            }
        }
        pause(70);
        w.did("look");
    }
}

/// The pump's look at the program it was started from, before each question to the core: four a second for as long as the
/// watcher runs, here a minute's at once.
fn image(w: &mut World, _: usize) {
    w.idle(240);
    w.did("looks");
}

/// What cannot be done: a card with nothing on it, a press the core refuses, and a menu that does not get the keyboard,
/// in whose place Windows' own opens.
fn refused(w: &mut World, i: usize) {
    let popup = w.look(i).popup.clone();
    let answered = w.posted("notice_complete");
    w.notice("a", decode(r#"{"locale":"en"}"#), false);
    w.until("the card's refusal", |w| {
        w.posted("notice_complete") > answered && w.heard(CARD_REFUSED)
    });
    w.did("card refused");
    w.refuses(true);
    w.snapshot(i, &popup);
    w.icon(DOUBLE);
    let open = w.shown(POPUP, 1);
    let pressed = |w: &World| w.posted("set_enabled") + w.posted("set_interruption_recovery");
    let before = pressed(w);
    w.key(open.window, TAB);
    w.insist(
        "the button's action",
        |w| {
            w.snapshot(i, &popup);
            w.key(open.window, SPACE)
        },
        |w| pressed(w) > before,
    );
    w.until("the call's refusal", |w| w.heard(CALL_REFUSED));
    w.did("call refused");
    w.refuses(false);
    w.key(open.window, ESCAPE);
    w.gone(POPUP);
    w.point(i, ICON, false);
    w.icon(CONTEXT as isize);
    w.shown(WINDOWS_MENU, 1);
    w.did("Windows' own menu");
    for each in w.standing(TRAY) {
        if each.window != w.tray() {
            w.to(each.window, CANCEL, 0, 0);
        }
    }
    w.ended(WINDOWS_MENU);
    w.until("the menu's own window's end", |w| {
        w.standing(TRAY).len() == 1
    });
    w.look(i);
}
pub const CARD_REFUSED: &str = "notification card unavailable (";
pub const CALL_REFUSED: &str = "tray popup ";

/// A screen reader, another process, that reads every surface to its last element, holds what it was given while the
/// surface goes, uses one by it, and lets go.
fn asked(w: &mut World, i: usize) {
    w.reader();
    let one = w.look(i);
    let (popup, card) = (one.popup.clone(), one.card.clone());
    w.snapshot(i, &popup);
    hover(w);
    hears(w, TIP);
    w.icon(CONTEXT as isize);
    let menu = hears(w, MENU).0;
    w.key(menu, ESCAPE);
    w.icon(DOUBLE);
    let (window, all) = hears(w, POPUP);
    w.notice("a", card, true);
    hears(w, CARD);
    // The switch of the first conversation, or the first button where none waits.
    let used = |kind: &str| {
        let found = all.iter().find(|said| said.starts_with(kind))?;
        found.split('"').nth(1).map(str::to_owned)
    };
    let pressed = |w: &World| w.posted("set_enabled") + w.posted("set_interruption_recovery");
    let before = pressed(w);
    let (name, verb) = match used("check") {
        Some(name) => (name, "toggle"),
        None => (used("button").expect("a button"), "press"),
    };
    assert_eq!(w.reader().uses(window, &name, verb), "", "{name}");
    w.until("what it used", |w| pressed(w) > before);
    w.key(window, ESCAPE);
    for each in w.standing(CARD) {
        w.to(each.window, RIGHT_UP, 0, point(30, 30));
    }
    for class in [POPUP, MENU, TIP, CARD] {
        w.gone(class);
    }
    let (gone, of) = w.reader().let_go();
    assert_eq!(gone, of, "a closed one answers");
    w.did("gone");
}
/// The window of `class` read whole and held: each element is in it.
fn hears(w: &mut World, class: &str) -> (isize, Vec<String>) {
    w.did("asked");
    // `hover` says its word again where the tip is a second late, and that word puts a new tip in the place of the one
    // that has come meanwhile. The one that stands is then read.
    for _ in 0..5 {
        if class == TIP && w.standing(TIP).is_empty() {
            hover(w);
        }
        let window = w.shown(class, 1).window;
        // What comes in moves a little on its way: a card for longer.
        pause(if class == CARD { 420 } else { 190 });
        let all = w.reader().all(window);
        let standing = w.standing(class);
        let Some(own) = standing.iter().find(|each| each.window == window) else {
            assert_eq!(class, TIP, "went while it was read");
            continue;
        };
        let [left, top, right, bottom] = own.at.map(i64::from);
        for (said, [x, y, wide, high]) in &all {
            assert!(
                left <= *x && top <= *y && x + wide <= right && y + high <= bottom,
                "{class}: {said} at {:?} is not in its window at {:?}",
                [x, y, wide, high],
                own.at
            );
        }
        assert!(w.reader().keep(window) > 0, "{class} says nothing");
        w.did("answered");
        return (window, all.into_iter().map(|(said, _)| said).collect());
    }
    panic!("{class} went each time it was read")
}

/// Every surface in one process, each once and in another order each time: what only one after the other keeps.
fn mixed(w: &mut World, i: usize) {
    let every: [Do; 7] = [tip, popup, menu, card, look, asked, refused];
    for at in w.order.order(every.len()) {
        every[at](w, i);
    }
    w.idle(5);
}
