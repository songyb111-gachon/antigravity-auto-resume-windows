use super::*;
use crate::window::Close;

fn checks(w: &Window, page: Page) -> Vec<bool> {
    w.rows(page)
        .into_iter()
        .filter_map(|r| match r.item {
            Item::Check(Action::Shortcut, on) => Some(on),
            _ => None,
        })
        .collect()
}

#[test]
fn shortcut_switches_and_the_last_observation() {
    let installed = Facts {
        installed: Some(Edition::Standard),
        version: "2".into(),
        from: "2".into(),
        ..Default::default()
    };
    let repair = Flow::setup(installed.clone(), &[]);
    assert!(repair.maintaining);
    let upgrade = Flow::setup(
        Facts {
            from: "1".into(),
            ..installed.clone()
        },
        &[],
    );
    let change = Flow::setup(
        Facts {
            installed: Some(Edition::Advanced),
            ..installed.clone()
        },
        &["-AllowEditionChange"],
    );
    for (flow, args) in [
        (Flow::setup(Facts::default(), &[]), vec![]),
        (repair, vec![]),
        (upgrade, vec![]),
        (Flow::update(installed.clone(), false), vec![]),
        (change, vec!["-AllowEditionChange"]),
        (Flow::setup(installed, &["-Uninstall"]), vec!["-Uninstall"]),
    ] {
        for observed in [true, false] {
            let mut f = flow.clone();
            f.know_shortcut(!observed);
            for tick in [true, false] {
                f.answers.shortcut = tick;
                for (given, expected) in [
                    (&[][..], &[][..]),
                    (
                        &["-dEsktopShortcut", "-DesktopShortcut", "-silent"][..],
                        &["-dEsktopShortcut"][..],
                    ),
                    (
                        &["-NODESKTOPShortcut", "-NoDesktopShortcut"][..],
                        &["-NODESKTOPShortcut"][..],
                    ),
                ] {
                    assert_eq!(
                        f.switches(given),
                        [args.as_slice(), expected, &["-Silent"]].concat()
                    );
                }
            }
            let w = done(f, 0, observed);
            for page in [
                Page::Welcome,
                Page::Maintain,
                Page::Options,
                Page::Confirm,
                Page::Progress,
            ] {
                assert!(checks(&w, page).is_empty())
            }
            assert_eq!(
                checks(&w, Page::Finish),
                if flow.mode == Mode::Uninstall {
                    vec![]
                } else {
                    vec![observed]
                }
            );
        }
    }
}

fn calls(w: &Window) -> Vec<String> {
    w.rows(Page::Finish)
        .into_iter()
        .filter(|r| matches!(r.item, Item::Callout))
        .map(|r| r.text)
        .collect()
}

#[test]
fn shortcut_only_runs_on_finish_and_refusal_stays_inline() {
    let c = Clock::at_moment(Duration::ZERO);
    for (code, line, key) in [
        (
            3,
            "[!]  Another shortcut with the same name is on the Desktop. It was left as it is, and none was made.",
            "desktop_taken",
        ),
        (
            1,
            "[!]  The desktop shortcut could not be changed. Nothing else was changed.",
            "desktop_failed",
        ),
    ] {
        let mut w = make(Flow::setup(Facts::default(), &[]));
        assert_eq!(w.press(Action::Forward, &c), Effect::None);
        assert_eq!(w.page, Page::Options);
        assert_eq!(w.press(Action::Shortcut, &c), Effect::None);
        assert!(!w.flow.answers.shortcut);
        assert_eq!(w.press(Action::Forward, &c), Effect::Start);
        assert_eq!(w.flow.switches(&[]), ["-Silent"]);
        assert_eq!(w.ended(&c, 0, false), Effect::None);
        assert_eq!(w.press(Action::Shortcut, &c), Effect::None);
        assert_eq!(
            w.press(Action::Forward, &c),
            Effect::Shortcut(Shortcut::Make)
        );
        let before = w.log.clone();
        assert_eq!(w.changed(&c, code, "details"), Effect::None);
        assert_eq!(w.log, format!("{before}    details\r\n{line}\r\n"));
        assert_eq!(checks(&w, Page::Finish), [true]);
        assert_eq!(calls(&w), [w.words.say(&format!("installer.done.{key}"))]);
        assert_eq!(w.press(Action::Forward, &c), Effect::Closed);
    }
}

#[test]
fn shortcut_output_is_logged_but_only_success_has_a_callout() {
    let c = Clock::at_moment(Duration::ZERO);
    for (prefix, key) in [
        (lines::FAILED, Some("desktop_failed")),
        (lines::TAKEN, Some("desktop_taken")),
        ("quiet", None),
    ] {
        for code in [0, 1] {
            let mut w = make(Flow::setup(Facts::default(), &[]));
            let line = format!("    {prefix}. More detail");
            w.hear(&c, &line);
            w.ended(&c, code, false);
            assert!(w.log.starts_with(&format!("{line}\r\n")));
            let expected = key
                .filter(|_| code == 0)
                .map(|k| w.words.say(&format!("installer.done.{k}")));
            assert_eq!(calls(&w), expected.into_iter().collect::<Vec<_>>());
        }
    }
}

#[test]
fn confirmation_and_host_notices_follow_the_facts() {
    for &locale in car_words::l10n::OFFERED {
        for shortcut in [false, true] {
            for accounts in [false, true] {
                let facts = Facts {
                    shortcut,
                    accounts,
                    inside: accounts.then(|| "ExampleApp".into()),
                    ..Default::default()
                };
                let w = Window::new(Flow::setup(facts, &["-Uninstall"]), Words::new(locale));
                let saved = w.words.say("installer.uninstall.saved_accounts");
                assert!(saved.contains("Codex"), "{locale}: {saved}");
                let desktop = w.words.say("installer.uninstall.desktop_shortcut");
                let host = w
                    .words
                    .fill("installer.inside_app", &[("app", "ExampleApp")]);
                assert!(host.contains("ExampleApp"));
                for p in [Page::Options, Page::Maintain, Page::Confirm] {
                    let rows = w.rows(p);
                    assert_eq!(
                        rows.iter().any(|r| r.text == desktop),
                        shortcut && p == Page::Confirm
                    );
                    assert_eq!(
                        rows.iter().any(|r| r.text == saved),
                        car_brand::names::IS_CODEX && accounts && p == Page::Confirm
                    );
                    assert_eq!(
                        rows.iter()
                            .any(|r| r.text == host && matches!(r.item, Item::Callout)),
                        accounts
                    );
                }
            }
        }
    }
}

#[test]
fn pick_and_update_keep_their_own_titles_until_the_user_closes() {
    let c = Clock::at_moment(Duration::ZERO);
    for &locale in car_words::l10n::OFFERED {
        for (pick, progress, finish) in [
            (true, "another", "installed_version"),
            (false, "updating", "updated_to"),
        ] {
            let facts = Facts {
                version: "1.2.3".into(),
                ..Default::default()
            };
            let mut w = Window::new(Flow::update(facts, pick), Words::new(locale));
            w.modal = true;
            assert_eq!(w.shown(&c), Effect::Start);
            assert_eq!(
                w.rows(Page::Progress)[0].text,
                w.words.say(&format!("installer.progress.{progress}"))
            );
            for why in [Close::TaskManager, Close::Owner, Close::User] {
                assert_eq!(w.close(why), Effect::None);
                assert!(w.running() && !w.closed && w.code.is_none());
                assert!(
                    w.rows(Page::Progress)
                        .iter()
                        .any(|r| r.text == w.words.say("installer.progress.busy"))
                );
            }
            let mut run = runner::Run::default();
            run.tell(runner::Delivery::Ended {
                code: 0,
                shortcut: false,
            });
            run.hear(&mut w, &c);
            assert_eq!(w.code, Some(0));
            assert!(w.open_dashboard());
            assert_eq!(w.page, Page::Finish);
            let rows = w.rows(w.page);
            assert_eq!(
                rows[0].text,
                w.words
                    .fill(&format!("installer.done.{finish}"), &[("version", "1.2.3")])
            );
            assert!(rows[0].text.contains("1.2.3"));
            assert_eq!(rows[1].text, w.words.exit(0));
            assert_eq!(w.close(Close::User), Effect::Closed);
            assert_eq!(w.close(Close::User), Effect::None);
        }
    }
}
