use super::*;

fn installed(old: &str) -> Facts {
    Facts {
        installed: Some(Edition::Standard),
        from: old.into(),
        version: "2".into(),
        ..Default::default()
    }
}

#[test]
fn finish_reports_the_actual_result_before_the_watcher_notice() {
    let c = Clock::at_moment(Duration::ZERO);
    for locale in ["en", "ko"] {
        for (f, key) in [
            (Flow::setup(installed("1"), &[]), "updated"),
            (Flow::setup(installed(""), &[]), "updated"),
            (Flow::setup(installed("2"), &[]), "repaired"),
            (
                Flow::setup(
                    Facts {
                        version: "2".into(),
                        ..Default::default()
                    },
                    &[],
                ),
                "installed",
            ),
            (Flow::update(installed("1"), false), "updated_to"),
        ] {
            for (line, notice, state) in [
                (
                    "The watcher was not running before this update",
                    "left_stopped",
                    State::Idle,
                ),
                (
                    "The watcher had ended unexpectedly before this repair",
                    "started_again",
                    State::Monitoring,
                ),
                (
                    "The watcher could not be confirmed running",
                    "unconfirmed",
                    State::Idle,
                ),
            ] {
                let mut w = Window::new(f.clone(), Words::new(locale));
                w.hear(&c, line);
                w.ended(&c, 0, false);
                let rows = w.rows(w.page);
                let title = w
                    .words
                    .fill(&format!("installer.done.{key}"), &[("version", "2")]);
                assert_eq!(rows[0].text, title);
                assert_eq!(rows[1].text, w.words.exit(0));
                assert!(matches!(rows[2].item, Item::Callout));
                assert_eq!(
                    rows[2].text,
                    w.words.say(&format!("installer.done.{notice}"))
                );
                sheets::header(&w, state);
            }
        }
    }
}

#[test]
fn only_real_exit_codes_reach_finish_and_the_log() {
    let c = Clock::at_moment(Duration::ZERO);
    for removed in [true, false] {
        let f = Flow::setup(installed("1"), if removed { &["-Uninstall"] } else { &[] });
        for (code, key, why) in [
            (0, if removed { "removed" } else { "updated" }, None),
            (1, "failed", None),
            (14, "failed", Some("edition_kept")),
            (43, "failed", Some("setup_stopped")),
            (
                STILL_RUNNING,
                if removed {
                    "still_removing"
                } else {
                    "still_running"
                },
                None,
            ),
            (NOT_STARTED, "not_started", None),
            (LATER, "", None),
            (HANDED_OVER, "", None),
        ] {
            let mut w = make(f.clone());
            w.hear(&c, "last");
            w.ended(&c, code, false);
            let real = matches!(code, 0 | 1 | 14 | 43);
            let mut log = String::from("last\r\n");
            if real {
                log.push_str(&format!("Exit code: {code}\r\n"))
            }
            assert_eq!(w.log, log);
            if key.is_empty() {
                assert!(w.closed);
                continue;
            }
            assert_eq!(w.page, Page::Finish);
            let rows = w.rows(w.page);
            let title = w.words.fill(
                &format!("installer.done.{key}"),
                &[("code", &code.to_string()), ("version", "2")],
            );
            assert_eq!(rows[0].text, title);
            assert_eq!(
                w.words.explain(code),
                why.map(|s| w.words.say(&format!("installer.done.{s}")))
            );
            if let Some(s) = why {
                assert_eq!(rows[1].text, w.words.say(&format!("installer.done.{s}")))
            }
            if code == 0 {
                assert_eq!(rows[1].text, "Exit code: 0")
            }
            if !real {
                assert!(rows.iter().all(|r| !r.text.contains(&code.to_string())))
            }
            if code != STILL_RUNNING {
                sheets::header(
                    &w,
                    if code == 0 && !removed {
                        State::Monitoring
                    } else {
                        State::Idle
                    },
                );
            }
        }
    }
}

#[test]
fn only_a_failed_blocked_program_gets_a_named_callout() {
    let c = Clock::at_moment(Duration::ZERO);
    let mut forms = vec![
        (
            "[x]  A security program on this PC stopped or removed core.dll.".to_string(),
            Some("core.dll"),
        ),
        ("[x]  unrelated error".into(), None),
    ];
    for code in [225, 226, 1260, 4551, 2, 3, 5, 193, 0] {
        forms.push((
            lines::refusal("example.exe", code, false)[0].clone(),
            Some("example.exe"),
        ));
    }
    for (line, file) in forms {
        for code in [0, 1] {
            let mut w = make(Flow::setup(Facts::default(), &[]));
            w.hear(&c, &line);
            w.ended(&c, code, false);
            let warnings = w
                .rows(w.page)
                .into_iter()
                .filter(|r| matches!(r.item, Item::Callout))
                .map(|r| r.text)
                .collect::<Vec<_>>();
            let expected = file
                .filter(|_| code != 0)
                .map(|name| w.words.fill("installer.done.blocked", &[("file", name)]));
            assert_eq!(warnings, expected.into_iter().collect::<Vec<_>>());
        }
    }
}

#[test]
fn notes_offer_one_reopen_only_after_acceptance() {
    let c = Clock::at_moment(Duration::ZERO);
    for (accept, reopened) in [(false, false), (true, false), (true, true)] {
        let mut w = make(Flow::update(installed("1"), false));
        w.shown(&c);
        w.ask(&c, Some("Changes".into()));
        assert_eq!(w.page, Page::Notes);
        let title = &w.rows(w.page)[0].text;
        assert!(title.contains('1') && title.contains('2'));
        let answer = if accept {
            Action::Forward
        } else {
            Action::Cancel
        };
        assert_eq!(w.press(answer, &c), Effect::Answer(accept));
        if reopened {
            w.hear(&c, "[ok] The Dashboard was opened again on the new version")
        }
        w.ended(&c, if accept { 0 } else { LATER }, false);
        assert_eq!(w.open_dashboard(), accept && !reopened);
        if accept {
            assert_eq!(w.page, Page::Finish);
            assert!(
                w.rows(w.page)
                    .iter()
                    .all(|r| !matches!(r.item, Item::Check(Action::Open, _)))
            );
            assert_eq!(w.buttons()[0].1, w.words.say("installer.done.open"));
        } else {
            assert!(w.closed)
        }
    }
}
