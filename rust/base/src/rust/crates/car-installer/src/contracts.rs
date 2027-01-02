//! Non-window twins of the released page, shortcut and watcher examples.
mod choices;
mod finish;
mod language;
mod measured;
mod outcomes;
mod phases;
mod relay;
mod results;
mod setup_product;
mod sheets;
mod sizing;
mod stages;
mod work;
use crate::{
    pages::Item,
    window::{Action, Effect, Window},
    *,
};
use car_ui::{clock::Clock, light::State};
use std::time::Duration;

fn make(flow: Flow) -> Window {
    Window::new(flow, Words::new("en"))
}
fn done(flow: Flow, code: i32, shortcut: bool) -> Window {
    let mut w = make(flow);
    w.ended(&Clock::at_moment(Duration::ZERO), code, shortcut);
    assert_eq!(w.page, Page::Finish);
    w
}

#[cfg(not(car_product_file))]
#[test]
fn the_setup_and_dashboard_quote_the_shared_refusal_table() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let table = include_str!("../../../../../tests/data/start_refusals.json")
        .parse::<car_ui::render_job::Json>()
        .unwrap();
    let errors = table["not_started"].as_object().unwrap();
    assert_eq!(table["more"].as_array().unwrap().len(), 2);
    for error in ["225", "226", "1260", "4551", "2", "3", "5", "193", "none"] {
        assert!(errors.contains_key(error), "{error}");
    }
    for error in errors.keys() {
        let code = error.parse().unwrap_or(0);
        for (installed, nothing) in [(false, "nothing_installed"), (true, "nothing_changed")] {
            let said = lines::refusal(r"D:\ExampleUser\codex-auto-resume.exe", code, installed);
            assert_eq!(
                said[0],
                format!("  [x]  {}", errors[error].as_str().unwrap())
            );
            assert_eq!(said[1], table[nothing].as_str().unwrap());
            assert_eq!(said[2], table["more"][0].as_str().unwrap());
            assert_eq!(said[3], table["more"][1].as_str().unwrap());
            assert_eq!(
                lines::blocked_file(said[0].trim()),
                Some("codex-auto-resume.exe")
            );
        }
    }
    let library = format!(
        "[x]  {}",
        table["came_with"]
            .as_str()
            .unwrap()
            .replace("codex-auto-resume.exe", "car_core.dll")
    );
    assert_eq!(lines::blocked_file(&library), Some("car_core.dll"));
}

#[test]
fn shortcuts_are_offered_only_at_a_successful_finish_and_only_changes_run() {
    let clock = Clock::at_moment(Duration::ZERO);
    for (flow, offered) in [
        (Flow::setup(Facts::default(), &[]), true),
        (Flow::update(Facts::default(), false), true),
        (Flow::update(Facts::default(), true), false),
        (Flow::setup(Facts::default(), &["-Uninstall"]), false),
    ] {
        for code in [0, 1, 14] {
            for ours in [true, false] {
                let yes = offered && code == 0;
                let mut w = done(flow.clone(), code, ours);
                let checks = w
                    .rows(Page::Finish)
                    .into_iter()
                    .filter_map(|r| match r.item {
                        Item::Check(Action::Shortcut, checked) => Some((checked, r.text)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(checks.len(), usize::from(yes));
                for p in [Page::Options, Page::Maintain] {
                    assert!(
                        !w.rows(p)
                            .iter()
                            .any(|r| matches!(r.item, Item::Check(Action::Shortcut, _)))
                    );
                }
                if yes {
                    assert_eq!(checks[0].0, ours);
                    assert_eq!(
                        checks[0].1,
                        w.words.say(if ours {
                            "installer.done.desktop_shortcut_keep"
                        } else {
                            "installer.done.desktop_shortcut"
                        })
                    );
                    w.press(Action::Shortcut, &clock);
                    let change = if ours {
                        Shortcut::Remove
                    } else {
                        Shortcut::Make
                    };
                    assert_eq!(w.press(Action::Forward, &clock), Effect::Shortcut(change));
                    assert_eq!(w.changed(&clock, 0, ""), Effect::Closed);
                    assert_eq!(w.flow.facts.shortcut, !ours);
                }
                assert_eq!(
                    done(flow.clone(), code, ours).press(Action::Forward, &clock),
                    Effect::Closed
                );
            }
        }
    }
    let f = Flow::setup(Facts::default(), &[]);
    assert_eq!(
        f.switches(&["-DesktopShortcut", "-desktopshortcut"]),
        ["-DesktopShortcut", "-Silent"]
    );
    for code in [3, 1] {
        let mut w = done(f.clone(), 0, false);
        w.press(Action::Shortcut, &clock);
        w.press(Action::Forward, &clock);
        assert_eq!(w.changed(&clock, code, "reported"), Effect::None);
        assert_eq!(w.notices.desktop_taken, code == 3);
        assert_eq!(w.notices.desktop_failed, code != 3);
        assert!(!w.closed && w.log.contains("reported"));
        assert_eq!(w.press(Action::Forward, &clock), Effect::Closed);
    }
}

#[test]
fn welcome_options_confirm_and_the_account_question() {
    let mut facts = Facts {
        accounts: true,
        shortcut: true,
        inside: Some("ExampleApp".into()),
        ..Default::default()
    };
    let w = make(Flow::setup(facts.clone(), &[]));
    assert_eq!(
        w.rows(Page::Welcome)
            .into_iter()
            .filter_map(|r| if let Item::Point(i, _) = r.item {
                Some(i)
            } else {
                None
            })
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let has = |w: &Window, p, k| w.rows(p).iter().any(|r| r.text == w.words.say(k));
    assert!(has(&w, Page::Options, "installer.options.no_admin"));
    assert!(
        w.rows(Page::Options)
            .iter()
            .any(|r| r.text.contains("ExampleApp"))
    );
    let u = make(Flow::setup(facts.clone(), &["-Uninstall"]));
    assert!(has(
        &u,
        Page::Confirm,
        "installer.uninstall.desktop_shortcut"
    ));
    assert_eq!(
        has(&u, Page::Confirm, "installer.uninstall.saved_accounts"),
        car_brand::names::IS_CODEX
    );
    for from in [None, Some(Edition::Advanced), Some(Edition::Standard)] {
        for to in [Edition::Standard, Edition::Advanced] {
            for accounts in [false, true] {
                facts.installed = from;
                facts.edition = to;
                facts.accounts = accounts;
                let w = make(Flow::setup(
                    facts.clone(),
                    &["-DeleteSavedAccounts", "-AllowEditionChange"],
                ));
                let offer = car_brand::names::IS_CODEX
                    && accounts
                    && to == Edition::Standard
                    && from == Some(Edition::Advanced);
                for (flow, expected) in [
                    (w.flow.clone(), offer),
                    (Flow::update(facts.clone(), true), offer),
                    (Flow::update(facts.clone(), false), false),
                    (Flow::setup(facts.clone(), &["-Uninstall"]), false),
                ] {
                    assert_eq!(flow.offers_deletion(), expected, "{flow:?}");
                }
                assert_eq!(
                    w.rows(Page::Options)
                        .iter()
                        .any(|r| matches!(r.item, Item::Check(Action::DeleteAccounts, true))),
                    offer
                );
                assert_eq!(
                    w.flow
                        .switches(&[])
                        .iter()
                        .any(|s| s == "-DeleteSavedAccounts"),
                    offer
                );
                assert_eq!(
                    has(&w, Page::Options, "installer.options.saved_accounts"),
                    offer
                );
            }
        }
    }
}

#[test]
fn watcher_notices_and_wait_are_the_last_word() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let c = Clock::at_moment(Duration::ZERO);
    for locale in car_words::l10n::OFFERED {
        for (started, left) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut w = Window::new(Flow::update(Facts::default(), false), Words::new(locale));
            w.shown(&c);
            if started {
                w.hear(&c, "The watcher had ended unexpectedly before this repair")
            }
            if left {
                w.hear(&c, "The watcher was not running before this update")
            }
            w.ended(&c, 0, false);
            let calls = w
                .rows(Page::Finish)
                .into_iter()
                .filter(|r| matches!(r.item, Item::Callout))
                .map(|r| r.text)
                .collect::<Vec<_>>();
            assert_eq!(
                calls.contains(&w.words.say("installer.done.started_again")),
                started && !left
            );
            assert_eq!(
                calls.contains(&w.words.say("installer.done.left_stopped")),
                left
            );
            assert_eq!(
                w.state(),
                if left { State::Idle } else { State::Monitoring }
            );
        }
        let f = Flow::setup(Facts::default(), &["-Uninstall"]);
        let mut w = Window::new(f, Words::new(locale));
        w.press(Action::Forward, &c);
        w.hear(&c, "Asking Codex which plugins it has");
        assert_eq!(w.progress.step, "codex_wait");
        w.hear(&c, "[!]  Codex did not answer within 5 minutes");
        w.ended(&c, STILL_RUNNING, false);
        let words = w.rows(Page::Finish);
        assert_eq!(words[0].text, w.words.say("installer.done.still_removing"));
        assert!(words.iter().any(|r| {
            r.text
                == w.words
                    .fill("installer.done.plugin_left", &[("minutes", "5")])
        }));
        assert_eq!(w.state(), State::Checking);
    }
}

#[test]
fn progress_steps_and_log_survive_toggle_and_reset_next_time() {
    let clock = Clock::at_moment(Duration::ZERO);
    let f = Flow::setup(Facts::default(), &[]);
    let mut w = make(f.clone());
    w.press(Action::Forward, &clock);
    w.press(Action::Forward, &clock);
    assert_eq!(w.tabs(), [Action::Toggle, Action::Log]);
    w.hear(&clock, "Installing program files");
    let steps = w.progress.listed(&w.flow);
    w.press(Action::Toggle, &clock);
    w.hear(&clock, "progress: prepare 1/8");
    w.hear(&clock, "kept");
    assert!(!w.log.contains("progress:") && w.log.contains("kept"));
    assert_eq!(w.progress.listed(&w.flow), steps);
    w.ended(&clock, 0, false);
    assert!(!w.log_shown && make(f).log_shown);
    assert!(w.log.contains(&w.words.exit(0)));
    assert_eq!(SCRIPT_MS, 1_800_000);
}

/// The temporary folder by its long name: where Windows gives the short one, a shortcut answers with the long.
pub(crate) fn temp() -> std::path::PathBuf {
    let long = std::fs::canonicalize(std::env::temp_dir()).unwrap();
    let said = long.to_str().unwrap();
    said.strip_prefix(r"\\?\").unwrap_or(said).into()
}

/// A program run to its end, with no window: whether it succeeded, what it printed and its errors.
pub(crate) fn ran(argv: &[&str], folder: &std::path::Path) -> (bool, String, String) {
    use car_platform::spawn::{Spawn, Stream, SystemStarter};
    let spawn = Spawn::new(argv.iter().copied())
        .with_cwd(folder)
        .with_streams(Stream::Null, Stream::Piped, Stream::Piped);
    let ended = SystemStarter.start_listed_guarded(&spawn, true);
    let ended = ended.unwrap().wait_with_output().unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    (
        ended.status.success(),
        text(ended.stdout),
        text(ended.stderr),
    )
}

pub(crate) fn scratch(tag: &str) -> folder::Folder {
    folder::Folder::fresh(
        &temp(),
        &format!("car-setup-rows-{tag}-{}", std::process::id()),
    )
    .unwrap()
}
