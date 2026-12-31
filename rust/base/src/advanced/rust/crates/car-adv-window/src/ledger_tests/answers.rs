//! The choices, previews and final answers on the actual page, without a host window.
use super::*;

fn usage(style: i32, weekly: i32, value: i32) -> Features {
    let mut f = feature(
        "usage_wrap_up",
        "armed",
        &[(
            "advanced-wordings",
            r#"{"done":true,"limit":2000,"previews":{"300":"Short preview","10080":"Long preview"},"wordings":{"wrap_custom_five_hour":"Short draft","wrap_custom_weekly":"Long draft"}}"#,
        )],
    );
    f.c.adopt(map(&format!(
        r#"{{"done":true,"generation":9,"capabilities":[{{"id":"usage_wrap_up","state":"armed","options":[
            {{"key":"window_five_hour","value":2}},{{"key":"window_weekly","value":{weekly}}},
            {{"key":"wrap_style","value":{style},"choices":[1,5]}},
            {{"key":"wrap_five_hour","value":{value},"choices":[85,90],"custom":[1,100]}}
        ]}}]}}"#
    )));
    f
}

fn field<'a>(v: &'a View<'_>, key: Key) -> &'a str {
    v.tree
        .get::<Editor>(v.nodes.id(key).unwrap())
        .unwrap()
        .value()
}

#[test]
fn each_preview_stays_with_its_period_and_only_custom_has_boxes() {
    for style in [1, 5] {
        for weekly in [1, 2] {
            let mut f = usage(style, weekly, 90);
            view(&Data::default(), &Advanced::default(), |v| {
                laid(&mut f, v);
                let page = Look::of(v);
                assert_eq!(page.says(&f.c.w("option.no_window")), weekly == 2);
                for key in ["choice.0", "choice.1"] {
                    assert!(
                        v.tree
                            .get::<crate::switch::Toggle>(v.nodes.id(key).unwrap())
                            .is_some()
                    );
                }
                for (period, label, key, save) in [
                    ("300", "Short", "wrap_custom_five_hour", "save.five"),
                    ("10080", "Long", "wrap_custom_weekly", "save.week"),
                ] {
                    let title = f.c.w(&format!("preview.{period}"));
                    assert!(page.says(&format!("{title}\r\n{label} preview")));
                    assert_eq!(v.nodes.id(key).is_some(), style == 5);
                    assert_eq!(page.button(save).is_some(), style == 5);
                    if style == 5 {
                        assert_eq!(field(v, key), format!("{label} draft"));
                    }
                }
            });
        }
    }
}

#[test]
fn a_custom_percentage_is_sent_only_if_accepted_and_in_range() {
    for (n, outcome) in [
        (0, Outcome::Accept),
        (1, Outcome::Accept),
        (93, Outcome::Cancel),
        (93, Outcome::Accept),
        (100, Outcome::Accept),
        (101, Outcome::Accept),
    ] {
        let mut f = usage(1, 1, n);
        look(&mut f, &Data::default());
        let mut asks = vec![];
        f.choose("choice.3", Some("custom"), &mut asks);
        assert!(matches!(asks.as_slice(), [Effect::Ask("custom", _)]));
        let output = send(
            &mut f,
            &Data::default(),
            Message::Answered("custom", ResultOf::Dialog(outcome, None)),
        );
        let bad = !(1..=100).contains(&n);
        assert_eq!(
            output.iter().any(|e| matches!(e, Effect::Ask("custom", _))),
            bad
        );
        assert_eq!(f.custom.is_some(), bad);
        let sent = calls(output);
        if outcome == Outcome::Cancel || bad {
            assert!(sent.is_empty());
        } else {
            assert_eq!(
                sent,
                [call_of(
                    "advanced-option",
                    &format!(
                        r#"{{"capability":"usage_wrap_up","key":"wrap_five_hour","value":{n},"generation":9}}"#
                    )
                )]
            );
        }
    }
}

fn finish(f: &mut Features, kind: &str, result: &str) {
    f.report.report_started_for_audit(kind);
    let mut out = vec![];
    f.poll_report(2., &mut out);
    assert_eq!(
        calls(out),
        [call_of("advanced-report-job", r#"{"job":"audit"}"#)]
    );
    send(f, &Data::default(), reply("advanced-report-job", result));
}

#[test]
fn web_instructions_are_selectable_and_cannot_send() {
    let mut f = feature("compat_report", "armed", &[]);
    f.report.built = Some(map(r#"{"sha256":"digest"}"#));
    finish(
        &mut f,
        "check",
        r#"{"status":"web","why":"no_gh","login":"ExampleUser","project_page":"example.invalid","branch":"example-branch","target":"example.txt"}"#,
    );
    view(&Data::default(), &Advanced::default(), |v| {
        laid(&mut f, v);
        assert_eq!(field(v, "report.web.1"), "example.invalid");
        assert_eq!(field(v, "report.web.2"), "example-branch");
        assert_eq!(field(v, "report.web.3"), "example.txt");
        assert!(v.nodes.id("report.send").is_none());
    });
    assert!(press(&mut f, "report.send").is_empty());
}

#[test]
fn a_send_ending_after_turn_off_still_says_what_happened() {
    for status in ["lost", "sent", "partial"] {
        let mut f = feature("compat_report", "armed", &[]);
        f.report.checked = Some(map(r#"{"status":"checked"}"#));
        f.report.report_started_for_audit("send");
        f.c.adopt(map(
            r#"{"done":true,"capabilities":[{"id":"compat_report","state":"off"}]}"#,
        ));
        let mut out = vec![];
        f.poll_report(2., &mut out);
        assert_eq!(
            calls(out),
            [call_of("advanced-report-job", r#"{"job":"audit"}"#)]
        );
        send(
            &mut f,
            &Data::default(),
            reply(
                "advanced-report-job",
                &format!(r#"{{"status":"{status}"}}"#),
            ),
        );
        assert!(f.report.checked.is_none());
        let page = look(&mut f, &Data::default());
        assert!(page.says(&f.c.w(&format!("report.{status}"))));
        assert!(page.button("report.send").is_none());
        assert!(page.button("report.write").is_none());
    }
}

#[test]
fn last_start_needs_a_time_and_counts_only_a_finished_pair() {
    let mut f = feature("window_anchor", "armed", &[]);
    for (result, count) in [
        ("started", 9),
        ("fixed", 9),
        ("unfixed", 9),
        ("failed", 9),
        ("timed_out", 9),
        ("fixed", 0),
    ] {
        let d = status(&format!(
            r#"{{"window_anchor_last":{{"at":1799990000,"result":"{result}","input_tokens":34,"output_tokens":{count}}}}}"#
        ));
        let time = car_window::display::Words {
            locale: "en",
            data: &d,
        }
        .clock_time(1799990000.);
        let mut expected = f.c.fill(&format!("anchor.last.{result}"), "time", time);
        if result != "started" && count != 0 {
            expected.push(' ');
            expected.push_str(
                &f.c.fill("anchor.last.tokens", "input", crate::status::digits(34))
                    .replace("{output}", &f.c.embed(crate::status::digits(9))),
            );
        }
        assert!(look(&mut f, &d).says(&expected), "{result}: {expected}");
    }
    for d in [
        status("{}"),
        status(r#"{"window_anchor_last":{"result":"fixed"}}"#),
    ] {
        assert!(
            !look(&mut f, &d)
                .said
                .iter()
                .any(|s| s.starts_with("Last start:"))
        );
    }
}

#[test]
fn each_shortcut_asks_only_for_its_own_lines_and_the_last_check_keeps_its_reason() {
    let mut c = catalog();
    for (id, query) in [
        ("window_anchor", Some("window anchor")),
        ("power_after_tasks", Some("power action")),
        ("idle_update_check", Some("weekly update check")),
        ("early_reset", None),
    ] {
        c.open = id.into();
        assert_eq!(c.log_query(), query);
    }
    let d = data(
        r#"{"ok":true,"status":{"power_action":{"last":{"at":1799990000,"result":"not_met"}}},"pending":[],"history":[],"week":{}}"#,
    );
    let time = car_window::display::Words {
        locale: "en",
        data: &d,
    }
    .clock_time(1799990000.);
    let mut f = feature(
        "power_after_tasks",
        "armed",
        &[("advanced-power-tasks", "{}")],
    );
    let expected = f.c.fill("powertasks.last.not_met", "time", time);
    assert!(look(&mut f, &d).says(&expected));
}

#[test]
fn a_copy_button_needs_a_running_service_and_a_saved_value() {
    for (state, kept) in [
        ("running", true),
        ("running", false),
        ("starting", true),
        ("no_watcher", true),
        ("port_taken", true),
    ] {
        let card =
            format!(r#"{{"state":"{state}","token_saved":{kept},"url":"http://127.0.0.1:8000/"}}"#);
        let mut f = feature("local_api", "armed", &[("advanced-api", &card)]);
        f.remote.private_copy = Some(|_| panic!("building the card must never copy"));
        let page = look(&mut f, &Data::default());
        assert!(page.says(&f.c.w(&format!("api.state.{state}"))));
        assert!(page.says(&f.c.w(if kept {
            "api.token_kept"
        } else {
            "api.no_token"
        })));
        assert!(page.says(&f.c.fill("api.address", "url", "http://127.0.0.1:8000/")));
        for k in ["api.copy", "api.copy_token"] {
            assert_eq!(page.button(k).is_some(), state == "running" && kept);
        }
    }
}

#[test]
fn pairing_names_the_chat_and_needs_a_saved_value() {
    let mut f = feature(
        "telegram_remote",
        "armed",
        &[(
            "advanced-remote-pair-state",
            r#"{"state":"no_token","token_saved":false}"#,
        )],
    );
    let page = look(&mut f, &Data::default());
    assert!(page.says(&f.c.w("remote.not_paired")));
    assert!(calls(press(&mut f, "remote.pair")).is_empty());
    f.c.cards.insert(
        "advanced-remote-pair-state",
        map(r#"{"state":"running","token_saved":true,"paired":true,"chat":"Example"}"#),
    );
    assert!(look(&mut f, &Data::default()).says(&f.c.fill(
        "remote.paired_chat",
        "chat",
        "Example"
    )));
    assert_eq!(
        calls(press(&mut f, "remote.pair")),
        [call_of("advanced-remote-pair-start", "{}")]
    );
    send(
        &mut f,
        &Data::default(),
        reply(
            "advanced-remote-pair-start",
            r#"{"done":true,"code":"123456"}"#,
        ),
    );
    assert!(look(&mut f, &Data::default()).says(&f.c.fill("courier.pair_code", "code", "123456")));
}
