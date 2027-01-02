//! Compile the core's own page model in a test crate to inspect its private rows.
//! There is no native window, installer runner or event loop in this probe.
#![allow(dead_code)]
#[path = "../../../base/src/rust/crates/car-installer/src/flow.rs"]
mod flow;
#[path = "../../../base/src/rust/crates/car-installer/src/lines.rs"]
mod lines;
#[path = "../../../base/src/rust/crates/car-installer/src/notes.rs"]
mod notes;
#[path = "../../../base/src/rust/crates/car-installer/src/pages.rs"]
mod pages;
#[path = "../../../base/src/rust/crates/car-installer/src/progress.rs"]
mod progress;
#[path = "../../../base/src/rust/crates/car-installer/src/window.rs"]
mod window;
#[path = "../../../base/src/rust/crates/car-installer/src/words.rs"]
mod words;
use car_ui::clock::{Clock, Motion};
use flow::*;
use window::{Effect, Window};
use words::Words;

fn has(w: &Window, key: &str) {
    let text = w.words.say(key);
    assert_ne!(text, key);
    assert!(w.rows(w.page).iter().any(|row| row.text == text), "{key}");
}

fn main() {
    use window::Action::*;
    let script = std::fs::read_to_string(std::env::temp_dir().join("lines.txt")).unwrap();
    let lines: Vec<_> = script.lines().collect();
    let [
        check,
        held,
        close,
        _,
        remove_held,
        files,
        plugin,
        setup,
        doctor,
        remove,
        erase,
        missing,
    ] = lines.as_slice()
    else {
        panic!("{lines:?}")
    };
    assert_eq!(
        *held,
        "  [x]  Antigravity is holding the plugin files; the program files were not replaced."
    );
    assert_eq!(
        close.trim(),
        "Close Antigravity and run this installer again."
    );
    assert_eq!(
        remove_held.trim(),
        "Close Antigravity to release the plugin files, then run this uninstaller again."
    );
    let steps = std::fs::read_to_string(std::env::temp_dir().join("steps.txt")).unwrap();
    let actual: Vec<_> = [Mode::Install, Mode::Update, Mode::Uninstall]
        .into_iter()
        .flat_map(progress::milestones)
        .map(|(line, share, step)| format!("{line}|{share:.2}|{step}"))
        .collect();
    assert_eq!(actual, steps.lines().collect::<Vec<_>>());
    let en = Words::new("en");
    assert_eq!(*missing, en.say("desktop.agy_missing"));
    let clock = Clock::new(Motion::Nothing);
    let facts = Facts {
        home: r"C:\Users\Example User\setup".into(),
        version: "0.1.4".into(),
        ..Facts::default()
    };
    let installed = Facts {
        installed: Some(Edition::Standard),
        from: "0.1.4".into(),
        ..facts.clone()
    };
    let mut repair = Window::new(Flow::setup(installed.clone(), &[]), en);
    assert_eq!(repair.page, Page::Maintain);
    assert!(repair.flow.repair());
    assert_eq!(repair.press(Forward, &clock), Effect::Start);
    assert_eq!(repair.page, Page::Progress);
    repair.hear(&clock, held);
    repair.ended(&clock, 1, false);
    has(&repair, "installer.done.antigravity_open");
    assert_eq!(repair.press(Cancel, &clock), Effect::Closed);
    for (index, flow) in [
        Flow::setup(facts.clone(), &[]),
        Flow::update(installed.clone(), false),
        Flow::update(installed.clone(), true),
        Flow::setup(installed.clone(), &["-Uninstall"]),
        Flow::setup(installed.clone(), &[]),
        Flow::setup(
            Facts {
                edition: Edition::Advanced,
                ..installed.clone()
            },
            &[],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut w = Window::new(flow, en);
        if w.page == Page::Welcome {
            has(&w, "installer.welcome.what");
            w.press(Forward, &clock);
            assert_eq!(w.page, Page::Options);
            has(&w, "installer.options.plugin");
            if index == 0 {
                w.press(SignIn, &clock);
                assert!(w.rows(w.page).iter().any(|r| r.text=="Antigravity plugin" &&
                    matches!(&r.item,pages::Item::Pair(s) if s=="Continues conversations through Antigravity")));
            } else {
                assert!(!w.enabled(Forward));
                w.press(Change, &clock);
            }
        }
        if index == 4 {
            assert_eq!(w.page, Page::Maintain);
            w.press(Remove, &clock);
            w.press(Forward, &clock);
        }
        let mode = w.flow.mode;
        if mode == Mode::Uninstall {
            assert_eq!(w.page, Page::Confirm);
            has(&w, "installer.uninstall.what");
            w.press(Purge, &clock);
        }
        let choices = w.flow.answers.clone();
        let switches = w.flow.switches(&[]);
        if mode == Mode::Update {
            assert_eq!(w.shown(&clock), Effect::Start);
            if index == 1 {
                w.ask(&clock, Some("Changes".into()));
                assert_eq!(w.page, Page::Notes);
                assert_eq!(w.press(Forward, &clock), Effect::Answer(true));
            }
        } else {
            assert_eq!(w.press(Forward, &clock), Effect::Start);
        }
        assert_eq!(w.page, Page::Progress);
        if mode != Mode::Uninstall {
            w.hear(&clock, check);
        }
        w.hear(
            &clock,
            if mode == Mode::Uninstall {
                remove_held
            } else {
                held
            },
        );
        w.ended(&clock, 1, false);
        assert_eq!(w.page, Page::Finish);
        has(&w, "installer.done.antigravity_open");
        assert_eq!(
            w.buttons(),
            vec![(Forward, "Try again".into()), (Cancel, "Close".into())]
        );
        assert_eq!(w.press(Forward, &clock), Effect::Start);
        assert_eq!(w.flow.answers, choices);
        assert_eq!(w.flow.switches(&[]), switches);
        let steps: &[(&str, f64, &str)] = match mode {
            Mode::Install => &[
                (check, 0.27, "plugin_check"),
                (files, 0.50, "files"),
                (plugin, 0.62, "plugin"),
                (setup, 0.78, "setup"),
                (doctor, 0.92, "check"),
            ],
            Mode::Update => &[
                (check, 0.40, "prepare"),
                (files, 0.57, "files"),
                (plugin, 0.68, "plugin"),
                (setup, 0.80, "setup"),
                (doctor, 0.92, "check"),
            ],
            Mode::Uninstall => &[
                (remove, 0.40, "remove_plugin"),
                (erase, 0.60, "remove_files"),
            ],
        };
        for &(line, at, step) in steps {
            w.hear(&clock, line);
            assert_eq!((w.progress.at, w.progress.step), (at, step));
            has(&w, &format!("installer.step.{step}"));
            has(&w, &format!("installer.steps.{step}"));
            if matches!(step, "plugin_check" | "plugin" | "remove_plugin") {
                assert_eq!(w.words.step(step), line.trim());
            }
        }
        if matches!(index, 2 | 4) {
            w.hear(&clock, if index == 4 { remove_held } else { held });
            w.ended(&clock, 1, false);
            assert!(!w.buttons().iter().any(|(_, s)| s == "Try again"));
        } else {
            if mode != Mode::Uninstall {
                w.hear(&clock, missing);
            }
            w.ended(&clock, 0, false);
            assert_eq!(w.page, Page::Finish);
            if mode != Mode::Uninstall {
                has(&w, "desktop.agy_missing");
            }
        }
    }
}
