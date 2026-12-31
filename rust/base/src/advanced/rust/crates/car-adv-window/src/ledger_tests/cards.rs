//! What the open feature's cards and its questions say: test_advanced_arming_keep_choice_follows, _page_auto_check,
//! _page_analytics, _page_analytics_route, _page_anchor, _page_watched, _page_requirement_refused, _page_failed_measurement,
//! _diagnostics_goal_tries, _diagnostics_local_proof and _rows.
use super::*;
use crate::arm::Arm;
use car_platform::ui::desktop::{Native, Picked};
use car_window::page::Ask;

/// Keep it on is told in the question's second paragraph, before what the feature does: what the box as it stands means,
/// and that what it needs follows it.
#[test]
fn the_question_says_what_the_keep_it_on_box_means_as_it_is_ticked() {
    let c = catalog();
    for (needs, failed) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut f = feature("window_anchor", "off", &[]);
        let row = if needs {
            r#","requires_off":["early_reset"]"#
        } else {
            ""
        };
        f.c.adopt(map(&format!(
            r#"{{"done":true,"generation":8,"capabilities":[{{"id":"window_anchor","state":"off"{row}}},{{"id":"early_reset","state":"off"}}]}}"#
        )));
        let warning = if failed {
            r#"{"warning":"failed_here","text":"It failed"}"#
        } else {
            ""
        };
        f.c.read_statement(
            "window_anchor",
            map(&format!(
                r#"{{"done":true,"capability":"window_anchor","warnings":{{"items":[{warning}]}},"fields":[{{"title":"What it does","text":"The statement"}}]}}"#
            )),
        );
        f.c.read_statement(
            "early_reset",
            map(r#"{"done":true,"capability":"early_reset"}"#),
        );
        let d = Data::default();
        let q = Arm::new(&f.c, "armed", false).question(&f.c, &d).unwrap();
        let (enabled, checked) = q.choice.clone().unwrap();
        assert_eq!(enabled, !failed);
        let expected = if failed {
            ["confirm.keep_failed_here"; 2]
        } else {
            ["confirm.keep_choice", "confirm.keep_choice_off"]
        };
        for (body, key) in [&checked, &q.body].into_iter().zip(expected) {
            let mut line = c.w(key);
            if needs {
                line = format!("{line} {}", c.w("confirm.keep_needs"));
            }
            let parts: Vec<_> = body.split("\r\n\r\n").collect();
            assert_eq!(
                parts[0],
                c.fill("confirm.on", "name", c.name("window_anchor"))
            );
            assert_eq!(parts[1], line);
            assert!(parts.iter().skip(2).any(|p| p.contains("The statement")));
            let kept = parts.iter().filter(|p| p.starts_with(&c.w(key))).count();
            assert_eq!(kept, 1);
        }
        // Watch first keeps nothing on, so it says nothing of it.
        let q = Arm::new(&f.c, "shadow", false).question(&f.c, &d).unwrap();
        assert!(q.choice.is_none() && !q.body.contains(&c.w("confirm.keep_choice_off")));
    }
}

/// Each grade of an automatic check in its own words, on the card and in the question; one with no words adds no line.
#[test]
fn each_grade_of_a_check_is_said_on_the_card_and_in_the_question() {
    for locale in ["en", "ko"] {
        let words = crate::held_tests::words(locale);
        let c = Catalog {
            words: words.clone(),
            locale: locale.into(),
            ..Default::default()
        };
        let version = "codex-cli 0.150.0";
        let mut seen = std::collections::HashSet::new();
        for (check, key) in [
            (
                format!(r#"{{"grade":"auto_checked","version":"{version}"}}"#),
                "auto_checked",
            ),
            (r#"{"grade":"auto_checked"}"#.into(), "auto_checked_whole"),
            (r#"{"grade":"measured"}"#.into(), "measured"),
            (r#"{"grade":"offered_only"}"#.into(), "offered_only"),
            (
                r#"{"grade":"failed_still_offered"}"#.into(),
                "failed_still_offered",
            ),
            (r#"{"grade":"unmeasured"}"#.into(), ""),
        ] {
            let mut f = feature("window_anchor", "off", &[]);
            f.c.words.clone_from(&words);
            f.c.read_statement(
                "window_anchor",
                map(&format!(
                    r#"{{"done":true,"capability":"window_anchor","check":{check}}}"#
                )),
            );
            let l = look(&mut f, &Data::default());
            f.c.locale = locale.into();
            let q = Arm::new(&f.c, "armed", false).question(&f.c, &Data::default());
            let q = q.unwrap().body;
            if key.is_empty() {
                for grade in [
                    "measured",
                    "auto_checked",
                    "offered_only",
                    "failed_still_offered",
                ] {
                    let start = c.w(&format!("check.{grade}"));
                    let start = start.split('{').next().unwrap();
                    assert!(!q.contains(start) && !l.said.iter().any(|s| s.contains(start)));
                }
                continue;
            }
            let line = c.fill(&format!("check.{key}"), "version", version);
            assert!(
                !line.is_empty() && seen.insert(line.clone()),
                "{locale} {key}"
            );
            assert!(q.contains(&line), "{locale} {key}");
            assert!(l.says(&line), "{locale} {key}");
        }
    }
}

const ANALYTICS: &str = r#"{"done":true,"days":7,"route":"per_day","behind":true,"paces":[{"used":25,"minutes":300,"change_hour":2,"eta":1800003600,"reset_at":1800007200},{"used":0,"minutes":10080}],"projects":[{"key":"k1","label":"Example","input":1200,"turns":3,"conversations":[{"thread_id":"0123456789","input":7},{"label":"Named","output":5}]},{"key":"k2"}],"total":{"input":1300}}"#;

#[test]
fn analytics_shows_the_pace_the_tokens_and_a_projects_conversations_when_asked() {
    let c = catalog();
    let mut d = Data::default();
    d.now = 1.8e9;
    let mut f = feature(
        "usage_analytics",
        "armed",
        &[("advanced-analytics", ANALYTICS)],
    );
    let l = look(&mut f, &d);
    for s in [
        c.w("analytics.pace"),
        c.fill("analytics.tokens", "n", 7),
        c.w("analytics.behind"),
        c.w("analytics.not_enough"),
    ] {
        assert!(l.says(&s), "{s}");
    }
    let starts = |l: &Look, s: &str| l.said.iter().any(|said| said.starts_with(s));
    assert!(starts(&l, "Example · ") && starts(&l, &format!("{} · ", c.w("analytics.total"))));
    assert!(l.says(&c.w("analytics.other")), "a project with no name");
    assert!(!starts(&l, "01234567 · ") && !l.says(&c.w("analytics.hide")));
    let out = press(&mut f, "project.0");
    assert!(matches!(out.as_slice(), [Effect::Rebuild]));
    let l = look(&mut f, &d);
    assert!(starts(&l, "01234567 · ") && starts(&l, "Named · "));
    assert!(l.says(&c.w("analytics.hide")) && l.says(&c.w("analytics.show")));
    press(&mut f, "project.0");
    assert!(!starts(&look(&mut f, &d), "01234567 · "));

    // The file goes where the person says, over one that is there because Windows has asked.
    let saves = |f: &mut Features, path: &std::path::Path| {
        let out = press(f, "analytics.save");
        let [
            Effect::Ask(
                "analytics.csv",
                Ask::Windows(Native::File {
                    save_as, folder, ..
                }),
            ),
        ] = out.as_slice()
        else {
            panic!()
        };
        assert_eq!(
            (save_as.as_deref(), *folder),
            (Some("codex-usage.csv"), false)
        );
        let picked = ResultOf::Windows(Picked::File(path.into()));
        calls(send(f, &d, Message::Answered("analytics.csv", picked)))
    };
    let new = saves(&mut f, std::path::Path::new("Z:/example/usage.csv"));
    assert_eq!(
        new,
        [call_of(
            "advanced-analytics-csv",
            r#"{"days":7,"path":"Z:/example/usage.csv","replace":false}"#
        )]
    );
    send(
        &mut f,
        &d,
        reply("advanced-analytics-csv", r#"{"done":true}"#),
    );
    assert!(look(&mut f, &d).says(&c.w("report.saved")));
    let own = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let again = saves(&mut f, &own);
    assert_eq!(map(&again[0].1).get("replace"), Some(&Value::Bool(true)));
    send(
        &mut f,
        &d,
        reply("advanced-analytics-csv", r#"{"refusal":"not_written"}"#),
    );
    let l = look(&mut f, &d);
    assert!(
        !l.says(&c.w("report.saved"))
            && l.says(&c.report_error(&map(r#"{"refusal":"not_written"}"#)))
    );
    // Turned off, nothing of it stands.
    let mut f = feature(
        "usage_analytics",
        "off",
        &[("advanced-analytics", ANALYTICS)],
    );
    assert!(!look(&mut f, &d).says(&c.w("analytics.pace")));
    assert!(press(&mut f, "analytics.save").is_empty());
}

/// Why lifetime totals stand in place of the counts by day, or nothing where they do not.
#[test]
fn analytics_says_which_check_put_the_lifetime_totals_there() {
    let c = catalog();
    let keys = ["analytics.lifetime_only", "analytics.lifetime_checked"];
    for (route, shown) in [
        (r#""route":"per_day""#, None),
        (r#""route":"lifetime""#, Some(keys[0])),
        (r#""route":"lifetime","route_by":"measured""#, Some(keys[0])),
        (r#""route":"lifetime","route_by":"check""#, Some(keys[1])),
    ] {
        let card = format!(
            r#"{{"done":true,"days":7,{route},"projects":[{{"key":"k","label":"Example","lifetime":4567}}]}}"#
        );
        let mut f = feature("usage_analytics", "armed", &[("advanced-analytics", &card)]);
        let l = look(&mut f, &Data::default());
        for key in keys {
            assert_eq!(l.says(&c.w(key)), shown == Some(key), "{route} {key}");
        }
    }
}

/// The window anchor's three times and its switch, a time of the person's own, and how its last start went.
#[test]
fn the_window_anchor_offers_its_times_and_says_how_its_starts_go() {
    let c = catalog();
    let mut f = feature("window_anchor", "armed", &[]);
    let options = [1, 2, 3]
        .map(|n| {
            format!(
                r#"{{"key":"anchor_at_{n}","custom":[2,1441],"choices":[1,2,32,422],"value":{}}}"#,
                [1, 422, 453][n - 1]
            )
        })
        .join(",");
    f.c.adopt(map(&format!(
        r#"{{"done":true,"generation":8,"capabilities":[{{"id":"window_anchor","state":"armed","stored":"armed","options":[{options},{{"key":"anchor_after_reset","value":2}}]}}]}}"#
    )));
    let mut d = status(
        r#"{"window_anchor":{"fixed_at":1800003600,"retry_until":1800001800},"window_anchor_last":{"at":1799990000,"result":"unfixed","input_tokens":1234,"output_tokens":5}}"#,
    );
    d.now = 1.8e9;
    view(&d, &Advanced::default(), |v| {
        laid(&mut f, v);
        for (i, (key, chosen, count)) in [
            ("choice.0", "Off", 5),
            ("choice.1", "07:00", 5),
            // A time of the person's own is one of the list, before Custom...
            ("choice.2", "07:31", 6),
        ]
        .into_iter()
        .enumerate()
        {
            let id = v.nodes.id(key).unwrap();
            let combo = v
                .tree
                .get::<crate::dropdown::Field>(id)
                .unwrap()
                .combo
                .borrow();
            let items = combo.items();
            assert_eq!(items[combo.selected().unwrap()], chosen, "{key}");
            assert_eq!(items.len(), count);
            assert_eq!(items[1..4], ["00:00", "00:30", "07:00"]);
            assert_eq!(*items.last().unwrap(), c.w("option.custom"));
            assert_eq!(combo.name(), c.label(&format!("anchor_at_{}", i + 1)));
        }
        assert!(v.nodes.id("choice.3").is_some());
        let l = Look::of(v);
        let has = |s: String| {
            let s = s.split('{').next().unwrap().to_owned();
            l.said.iter().any(|said| said.starts_with(&s))
        };
        assert!(has(c.w("anchor.fixed")) && has(c.w("anchor.retrying")));
        assert!(has(c.w("anchor.last.unfixed")));
        assert!(l.said.iter().any(|s| s.contains(" 5 output tokens")));
        assert!(!l.says(&c.w("anchor.needs_occasion")) && !l.says(&c.w("anchor.stopped")));
    });
    let mut out = vec![];
    f.choose("choice.1", Some("32"), &mut out);
    assert_eq!(
        calls(out),
        [call_of(
            "advanced-option",
            r#"{"capability":"window_anchor","key":"anchor_at_2","value":32,"generation":8}"#
        )]
    );
    let mut f2 = feature("window_anchor", "armed", &[]);
    f2.c.list.clone_from(&f.c.list);
    look(&mut f2, &d);
    let mut out = vec![];
    f2.choose("choice.0", Some("custom"), &mut out);
    let q = build_dialog(out.pop().unwrap());
    let mut hint = false;
    q.tree.walk(|n| {
        hint |= n
            .widget
            .is_some_and(|w| w.name().contains("00:00") && w.name().contains("23:59"))
    });
    assert!(hint, "between which times");
    // Ended, and nothing picked to start one again.
    let mut d = status(r#"{"window_anchor":{"stopped_at":5}}"#);
    d.now = 1.8e9;
    let mut row = f.c.row().unwrap().clone();
    row.insert(
        "options".into(),
        map(r#"{"o":[{"key":"anchor_at_1","value":1},{"key":"anchor_after_reset","value":2}]}"#)["o"].clone(),
    );
    f2.c.adopt(fields([
        ("done", true.into()),
        ("capabilities", vec![Value::Object(row)].into()),
    ]));
    let l = look(&mut f2, &d);
    assert!(l.says(&c.w("anchor.stopped")) && l.says(&c.w("anchor.needs_occasion")));
    // The watcher that could not tell whether crash restart was on.
    let mut f = feature("crash_restart", "armed", &[]);
    let l = look(
        &mut f,
        &status(r#"{"crash_restart":{"unsupervised":"unreadable"}}"#),
    );
    assert!(l.says(&c.w("crash.unsupervised")));
    assert!(!look(&mut f, &status(r#"{"crash_restart":{}}"#)).says(&c.w("crash.unsupervised")));
}

/// Watch first sets up the same cards as Turn on does, and off there is none.
#[test]
fn a_watched_feature_has_the_card_it_is_set_up_on() {
    let c = catalog();
    for (id, cmd, title) in [
        ("reset_message", "advanced-resets", "resets.message.title"),
        ("reset_credit", "advanced-resets", "resets.credit.title"),
        ("keep_going", "advanced-keep-going", "keep.title"),
        ("prompt_queue", "advanced-prompts", "queue.title"),
    ] {
        for (state, shown) in [("armed", true), ("shadow", true), ("off", false)] {
            let mut f = feature(id, state, &[(cmd, r#"{"done":true}"#)]);
            assert_eq!(
                look(&mut f, &Data::default()).says(&c.w(title)),
                shown,
                "{id} {state}"
            );
        }
    }
}

/// What it needs refused three times over: asked again as it stands twice, then said, with nothing turned on.
#[test]
fn a_requirement_refused_three_times_is_said() {
    let c = catalog();
    let mut f = feature("window_anchor", "off", &[]);
    let list = map(
        r#"{"done":true,"generation":8,"capabilities":[{"id":"window_anchor","state":"off","requires_off":["early_reset"]},{"id":"early_reset","state":"off"}]}"#,
    );
    let statement = |id: &str| format!(r#"{{"done":true,"capability":"{id}","revision":3}}"#);
    f.c.adopt(list.clone());
    f.c.read_statement("window_anchor", map(&statement("window_anchor")));
    f.c.read_statement("early_reset", map(&statement("early_reset")));
    let d = Data::default();
    let listing =
        car_machine::json::to_string(&Value::Object(list), &car_machine::json::Options::wire());
    let listing = listing.unwrap();
    let mut out = press(&mut f, "turn_on");
    for round in 0..3 {
        let question = asked(out);
        assert_eq!(
            question.starts_with(&c.w("confirm.changed")),
            round > 0,
            "{round}"
        );
        let yes = Message::Answered("arm", ResultOf::Dialog(Outcome::Accept, None));
        assert_eq!(calls(send(&mut f, &d, yes))[0].0, "advanced-arm");
        out = send(
            &mut f,
            &d,
            reply("advanced-arm", r#"{"refusal":"requirement_refused"}"#),
        );
        if round == 2 {
            break;
        }
        assert!(
            !out.iter().any(|e| matches!(e, Effect::Ask(..))),
            "nothing is said yet"
        );
        for (cmd, raw) in [
            ("advanced-list", listing.clone()),
            ("advanced-statement", statement("window_anchor")),
            ("advanced-watch-log", "{}".into()),
            ("advanced-statement", statement("early_reset")),
        ] {
            assert_eq!(calls(std::mem::take(&mut out))[0].0, cmd);
            out = send(&mut f, &d, reply(cmd, &raw));
        }
    }
    let told = out
        .into_iter()
        .filter(|e| matches!(e, Effect::Ask(..)))
        .collect();
    assert_eq!(asked(told), c.w("refused.requirement"));
    assert!(f.note.is_empty());
}

/// A measurement that failed is not one that was never made.
#[test]
fn a_failed_measurement_and_none_have_words_of_their_own() {
    let c = catalog();
    for (id, cmd, card, field, words) in [
        (
            "account_switch",
            "advanced-account",
            r#""present":true"#,
            "measurement_failed",
            vec!["account.guidance"],
        ),
        (
            "keep_going",
            "advanced-keep-going",
            r#""count_capped":true,"limits":{"unmeasured":3}"#,
            "count_failed",
            vec!["keep.capped"],
        ),
        (
            "reset_credit",
            "advanced-resets",
            r#""count_unproven":true"#,
            "",
            vec!["resets.unproven", "resets.ask.note"],
        ),
    ] {
        for failed in [false, true] {
            let fields = if field.is_empty() {
                vec!["count_failed", "credit_failed"]
            } else {
                vec![field]
            };
            let more: String = fields
                .iter()
                .map(|k| format!(r#","{k}":{failed}"#))
                .collect();
            let mut f = feature(
                id,
                "armed",
                &[(cmd, &format!(r#"{{"done":true,{card}{more}}}"#))],
            );
            let l = look(&mut f, &Data::default());
            for key in &words {
                let [plain, after] =
                    [(*key).to_owned(), format!("{key}_failed")].map(|k| c.fill(&k, "n", 3));
                assert_eq!((l.says(&plain), l.says(&after)), (!failed, failed), "{key}");
            }
        }
    }
}

/// The Diagnostics page's two cards of the edition's, from the snapshot.
fn proof(locale: &str, advanced: &str) -> Vec<String> {
    let plug = Advanced::default();
    plug.adopt_catalog(locale, &crate::held_tests::words(locale));
    let d = status(advanced);
    let mut said = vec![];
    super::window::localised(locale, &d, &plug, |v| {
        let mut page = (crate::status::PROOF.create)();
        laid(page.as_mut(), v);
        said = Look::of(v).said;
    });
    said
}
use car_window::plug::WindowPlug;

#[test]
fn diagnostics_says_each_try_and_proof_whole_and_nothing_where_there_is_none() {
    let goals = r#""goal_tries":{"engines":[{"engine":"0.150.0-alpha.3","worked":2,"did_not":1,"unknown":0,"last":"worked","last_at":1799990000,"thread_id":"id-kept-out","words":"words-kept-out"},{"engine":"0.151.0","did_not":4,"last":"did_not"},{"engine":"0.152.0","last":"else"}]}"#;
    let local = r#""local_proof":{"capabilities":[{"capability":"reset_credit","verified":2,"contradicted":1,"unknown":3,"last":"verified","last_at":1799990000,"route":"keep_going.route","thread_id":"id-kept-out"},{"capability":"keep_going"}]}"#;
    assert!(proof("en", "{}").is_empty());
    assert!(
        proof(
            "en",
            r#"{"goal_tries":{},"local_proof":{"capabilities":[]}}"#
        )
        .is_empty()
    );
    for locale in ["en", "ko", "ar"] {
        let c = Catalog {
            words: crate::held_tests::words(locale),
            locale: locale.into(),
            ..Default::default()
        };
        let [tries, proofs] = ["goal_tries", "local_proof"].map(|k| format!("diagnostics.{k}."));
        let both = proof(locale, &format!("{{{goals},{local}}}"));
        assert_eq!(both.len(), 3 + 3, "{both:?}");
        assert_eq!(both[0], c.w(&format!("{tries}title")));
        assert_eq!(both[3], c.w(&format!("{proofs}title")));
        assert_eq!(proof(locale, &format!("{{{goals}}}")), both[..3]);
        assert_eq!(proof(locale, &format!("{{{local}}}")), both[3..]);
        assert!(both[1].contains(&c.embed("0.150.0-alpha.3")));
        assert!(both[2].contains(&c.embed("0.151.0")) && both[2].contains(&c.embed(4)));
        assert!(both[1].contains(&c.w(&format!("{tries}last.worked"))));
        assert!(both[2].contains(&c.w(&format!("{tries}last.did_not"))));
        assert!(both[4].contains(&c.embed(c.name("reset_credit"))));
        assert_eq!(
            both[5],
            c.fill(
                &format!("{proofs}none_yet"),
                "feature",
                c.name("keep_going")
            )
        );
        if locale == "ar" {
            assert!(both[1].contains("\u{202a}0.150.0-alpha.3\u{202c}"));
        }
        for secret in ["kept-out", "keep_going.route", "reset_credit"] {
            assert!(!both.iter().any(|s| s.contains(secret)), "{secret}");
        }
        for (k, field, value) in [
            (&tries, "goal_tries", r#"{"unreadable":true}"#),
            (&proofs, "local_proof", r#"{"readable":false}"#),
        ] {
            assert_eq!(
                proof(locale, &format!(r#"{{"{field}":{value}}}"#)),
                [c.w(&format!("{k}title")), c.w(&format!("{k}unreadable"))]
            );
        }
    }
}

/// Only the runs' own card stops one (AdvancedRuns.cs): Pending and History name where a turn runs and end none.
#[test]
fn a_run_is_stopped_from_its_card_alone() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut asks = vec![];
    for file in std::fs::read_dir(src).unwrap().flatten() {
        let name = file.file_name().into_string().unwrap();
        if name.ends_with(".rs") && !name.contains("tests") && name != "scenes.rs" {
            let text = std::fs::read_to_string(file.path()).unwrap();
            asks.extend(vec![
                name;
                text.matches("\"advanced-headless-stop\",").count()
            ]);
        }
    }
    assert_eq!(asks, ["runs.rs"]);
}

/// The rows a feature's examples show are only read: none stands as if it were chosen.
#[test]
fn no_row_of_an_example_is_chosen() {
    let mut c = catalog();
    let mut lists = 0;
    let ids: Vec<_> = c
        .words
        .keys()
        .filter_map(|k| k.as_str()?.strip_prefix("name."))
        .map(String::from)
        .collect();
    for id in ids {
        c.open = id;
        let Some(asked) = crate::examples::Examples::default().ask(&c, &Data::default()) else {
            continue;
        };
        let d = build_dialog(asked);
        d.tree.walk(|n| {
            if let Some(list) = d.tree.get::<car_ui::list::List>(n.id) {
                lists += 1;
                assert!(list.selected().is_none());
            }
        });
    }
    assert!(lists > 10, "{lists}");
}
