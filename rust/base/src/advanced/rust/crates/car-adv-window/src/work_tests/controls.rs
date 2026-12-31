use super::{behavior::view, *};

#[test]
fn regression_reset_limit_follows_the_card() {
    let mut f = feature("reset_message", "advanced-resets", "{}");
    let editor = f
        .fields
        .field("message.words", "", car_ui::edit::Kind::Multi, 2, "ab");
    f.fields.edits.insert("message.words", editor);
    let mut new = f
        .fields
        .field("message.words", "", car_ui::edit::Kind::Multi, 5, "");
    assert!(new.insert("c"));
    assert_eq!(new.value().len(), 3);
}
#[test]
fn regression_hover_is_not_a_fleet_draft() {
    let mut f = feature(
        "fleet_view",
        "advanced-fleet",
        r#"{"folder":"A","alias":"Example"}"#,
    );
    let d = Data::default();
    view(&d, &Advanced::default(), |v| {
        f.build(v);
        let e = car_platform::ui::window::Event::Pointer(car_platform::ui::window::Pointer::Moved(
            car_platform::ui::Point::new(1., 1.),
        ));
        f.field_input(&e, Some("fleet.folder"), v, &mut vec![]);
    });
    f.c.cards
        .insert("advanced-fleet", map(r#"{"folder":"B","alias":"Example"}"#));
    let a = calls(send(&mut f, &d, Message::Press("fleet.save")));
    assert_eq!(get(&map(&a[0].1), "folder"), "B");
}

#[test]
fn regression_clock_rollback_does_not_park_a_job() {
    let mut f = Features::default();
    f.report_started(
        "advanced-report-check",
        &map(r#"{"done":true,"job":"example"}"#),
        5000.,
    );
    let mut out = vec![];
    f.poll_report(1400., &mut out);
    f.poll_report(1400., &mut out);
    assert_eq!(calls(out).len(), 1);
    let mut p = chat();
    p.next = 5002.;
    let mut d = Data::default();
    d.page = "chat".into();
    d.now = 1400.;
    assert_eq!(calls(send(&mut p, &d, Message::Tick)).len(), 1);
}
#[test]
fn regression_access_selects_the_requested_capability() {
    use car_ui::{access::Act, list::providers::Part};
    let mut f = crate::tests::loaded();
    let d = Data::default();
    view(&d, &Advanced::default(), |v| {
        f.build(v);
        f.perform(
            Message::Virtual(
                "advanced.list",
                Act::Choose,
                Part::Row("early_reset".into()),
            ),
            v,
            &mut vec![],
        );
        assert_eq!(f.c.open, "early_reset");
    });
}
#[test]
fn regression_access_writes_the_live_chat_draft() {
    use car_ui::{access::Act, edit::Editor};
    let mut p = chat();
    let plug = Advanced::default();
    plug.lists.shared.borrow_mut().c.list = p.warm.c.list.clone();
    view(&Data::default(), &plug, |v| {
        p.build(v);
        p.perform(
            Message::Access("chat.words", Act::Write("hello".into())),
            v,
            &mut vec![],
        );
        assert_eq!(p.warm.fields.value("chat.words"), "hello");
        assert_eq!(
            v.tree
                .get::<Editor>(v.nodes.id("chat.words").unwrap())
                .unwrap()
                .value(),
            "hello"
        );
    });
}
pub(super) fn spoken(v: &car_window::page::View<'_>, key: &str) -> String {
    told(v, key).0
}
/// What a screen reader is told a control is, and what it says of it.
fn told(v: &car_window::page::View<'_>, key: &str) -> (String, String) {
    let id = v.nodes.id(key).unwrap();
    let mut provider = car_ui::list::providers::Providers::default();
    let (nodes, _) = provider.read(v.tree, v.clock, "", None, v.room.flow);
    let said = nodes.into_iter().find(|n| n.key == id.key()).unwrap().said;
    (said.name.to_string(), said.help.to_string())
}
/// AdvancedAnchor.cs BuildLogsButton, and each AccessibleName of AdvancedResets.cs that is more than the button's words.
#[test]
fn view_logs_says_its_feature_and_a_rules_buttons_their_rule() {
    let d = Data::default();
    let c = catalog();
    let mut seen = 0;
    let ids = c
        .words
        .keys()
        .filter_map(|k| k.as_str()?.strip_prefix("name."));
    for id in ids.map(String::from).collect::<Vec<_>>() {
        for unread in [false, true] {
            let mut f = feature(&id, "unused", "{}");
            if unread {
                f.c.unread.insert(id.clone());
            } else {
                let mut told = crate::tests::statement();
                told.insert("capability".into(), id.clone().into());
                f.c.read_statement(&id, told);
            }
            view(&d, &Advanced::default(), |v| {
                f.build(v);
                v.tree.arrange(v.room, v.measure);
                assert_eq!(
                    v.nodes.id("feature.logs").is_some(),
                    f.c.log_query().is_some()
                );
                if v.nodes.id("feature.logs").is_some() {
                    seen += 1;
                    let of = told(v, "feature.logs");
                    assert_eq!(of, (v.word("logs.view"), f.c.name(&id)));
                    assert_ne!(of.1, id);
                }
            });
        }
    }
    assert_eq!(
        seen, 6,
        "the three features with lines of their own in the log"
    );
    let mut f = feature(
        "reset_credit",
        "advanced-resets",
        r#"{"families":[{"bucket":"codex","minutes":300,"open_full":true}],"rules":[{"rule_id":1,"capability":"reset_credit","state":"held","minutes":300},{"rule_id":2,"capability":"reset_credit","state":"ready","reason":"ask_first","minutes":10080}]}"#,
    );
    view(&d, &Advanced::default(), |v| {
        f.build(v);
        v.tree.arrange(v.room, v.measure);
        for (key, words, of) in [
            ("rule.go.0", "resets.go_on", "5-hour"),
            ("rule.cancel.0", "resets.cancel", "5-hour"),
            ("rule.now.1", "resets.now", "weekly"),
            ("rule.cancel.1", "resets.cancel", "weekly"),
            ("family.now.0", "resets.now", "5-hour"),
        ] {
            let name = spoken(v, key);
            assert!(
                name.starts_with(&c.w(words)) && name.contains(of),
                "{key} {name}"
            );
        }
    });
}
#[test]
fn regression_repeated_buttons_say_which_target() {
    let d = data(
        r#"{"ok":true,"pending":[{"interruption_id":"a","name":"Example A","code":"scheduled"}],"history":[],"week":{},"status":{"advanced":{"runs":[{"interruption_id":"a","capability":"headless_run"}]}}}"#,
    );
    for (cap, key) in [("send_now", "send.now.0"), ("headless_run", "run.stop.0")] {
        let mut f = feature(cap, "unused", "{}");
        view(&d, &Advanced::default(), |v| {
            f.build(v);
            v.tree.arrange(v.room, v.measure);
            assert!(spoken(v, key).ends_with(" Example A"), "{cap}");
        });
    }
}
#[test]
fn regression_remote_help_obeys_continue_permission() {
    for allowed in [false, true] {
        let mut f = feature(
            "telegram_remote",
            "advanced-remote-pair-state",
            &format!(r#"{{"continue":{allowed}}}"#),
        );
        view(&Data::default(), &Advanced::default(), |v| {
            f.build(v);
            for k in ["continue", "lift_pause"] {
                let name = f.c.w(&format!("remote.command.{k}"));
                let mut found = false;
                v.tree
                    .walk(|n| found |= n.widget.is_some_and(|w| w.name() == name));
                assert_eq!(found, allowed, "{k}");
            }
        });
    }
}
#[test]
fn regression_power_log_shortcut() {
    use car_ui::{chrome::Spoken, controls::button::Button, tree::Widget};
    let mut f = feature("power_after_tasks", "advanced-power-tasks", "{}");
    f.c.read_statement(
        "power_after_tasks",
        map(r#"{"done":true,"capability":"power_after_tasks"}"#),
    );
    let d = Data::default();
    view(&d, &Advanced::default(), |v| {
        f.build(v);
        let id = v.nodes.id("feature.logs").unwrap();
        let button = v.tree.get::<Spoken<Button>>(id).unwrap();
        // Whose they are, for a screen reader: the feature's own name.
        assert_eq!(button.said().help, f.c.name("power_after_tasks"));
    });
    let out = send(&mut f, &d, Message::Press("feature.logs"));
    assert!(matches!(out.as_slice(),[Effect::Tool("logs",v)] if string(v)==Some("power action")));
}
#[test]
fn regression_first_sample_is_a_real_choice() {
    let mut f = feature(
        "structured_rules",
        "advanced-rules",
        r#"{"limit":10,"tags":["Example"]}"#,
    );
    f.c.adopt(map(
        r#"{"done":true,"capabilities":[{"id":"structured_rules","rules_editor":true}]}"#,
    ));
    view(&Data::default(), &Advanced::default(), |v| {
        f.build(v);
        let id = v.nodes.id("rule.sampled").unwrap();
        assert_eq!(
            v.tree
                .get::<crate::dropdown::Field>(id)
                .unwrap()
                .combo
                .borrow()
                .selected(),
            None
        );
        f.field_input(
            &car_platform::ui::window::Event::Key(key(40)),
            Some("rule.sampled"),
            v,
            &mut vec![],
        );
        assert_eq!(f.fields.value("rule.tag"), "Example");
    });
}
#[test]
fn regression_today_has_only_a_clock() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let mut d = Data::default();
    d.now = now;
    let c = catalog();
    let w = car_window::display::Words {
        locale: "en",
        data: &d,
    };
    let m = fields([
        ("checked_at", now.into()),
        ("read", "available".into()),
        ("confirm_at", (now + 86400.).into()),
    ]);
    let expected = c
        .fill("early.available_first", "time", w.clock_time(now))
        .replace("{confirm}", &c.embed(w.clock_time(now + 86400.)));
    assert_eq!(c.early_text(&m), expected);
}

#[test]
fn regression_cannot_reopen_from_the_other_schedule_entry() {
    let mut bar = crate::schedule::Bar::new(true);
    bar.shared.replace(ready());
    let mut f = feature("prompt_queue", "advanced-prompts", r#"{"done":true}"#);
    f.shared = Some(bar.shared.clone());
    let d = Data::default();
    send(&mut f, &d, Message::Press("queue.add"));
    f.editor.as_mut().unwrap().draft.borrow_mut().next = Some(crate::editor::Step::Find);
    send(&mut f, &d, Message::Answered("compose", ResultOf::Called));
    assert!(send(&mut bar, &d, Message::Press("schedule.add")).is_empty());
    drop(f);
    assert!(matches!(
        send(&mut bar, &d, Message::Press("schedule.add")).as_slice(),
        [Effect::Ask("compose", _)]
    ));
}
#[test]
fn regression_samples_use_the_code_offered_not_the_new_first_code() {
    let mut f = feature(
        "structured_rules",
        "advanced-rules",
        r#"{"limit":10,"tags":["Example"]}"#,
    );
    f.c.adopt(map(
        r#"{"done":true,"capabilities":[{"id":"structured_rules","rules_editor":true}]}"#,
    ));
    view(&Data::default(), &Advanced::default(), |v| {
        f.build(v);
        f.c.cards.insert(
            "advanced-rules",
            map(r#"{"limit":10,"tags":["Other","Example"]}"#),
        );
        f.field_input(
            &car_platform::ui::window::Event::Key(key(40)),
            Some("rule.sampled"),
            v,
            &mut vec![],
        );
        assert_eq!(f.fields.value("rule.tag"), "Example");
    });
}
#[test]
fn regression_option_uses_drawn_value() {
    let mut f = feature("example", "unused", "{}");
    let listing = |values: &str| {
        map(&format!(
            r#"{{"done":true,"generation":8,"capabilities":[{{"id":"example","options":[{{"key":"attempts","value":1,"choices":[{values}]}}]}}]}}"#
        ))
    };
    f.c.adopt(listing("1,3,5"));
    view(&Data::default(), &Advanced::default(), |v| {
        f.build(v);
        f.c.adopt(listing("1,5,3"));
        let mut out = vec![];
        f.field_input(
            &car_platform::ui::window::Event::Key(key(40)),
            Some("choice.0"),
            v,
            &mut out,
        );
        assert_eq!(int(&map(&calls(out)[0].1), "value"), 3);
    });
}
#[test]
fn regression_changed_courier_events_reject_instead_of_flipping_a_neighbour() {
    let mut f = feature(
        "push_notices",
        "advanced-courier",
        r#"{"event_order":["a","b"],"events":3}"#,
    );
    draw(&mut f, &Data::default());
    f.c.cards.insert(
        "advanced-courier",
        map(r#"{"event_order":["b","a"],"events":3}"#),
    );
    let mut out = vec![];
    f.courier_option("push.0", &mut out);
    assert!(matches!(
        out.as_slice(),
        [Effect::Ask("advanced.notice", _)]
    ));
}
#[test]
fn regression_copy_does_not_substitute_a_different_host() {
    let mut f = feature(
        "local_api",
        "advanced-api",
        r#"{"state":"running","token_saved":true,"lan":true,"lan_urls":["http://192.0.2.1:1"]}"#,
    );
    f.remote.private_copy = Some(|_| panic!());
    draw(&mut f, &Data::default());
    f.c.cards.insert("advanced-api",map(r#"{"state":"running","token_saved":true,"lan":true,"lan_urls":["http://192.0.2.2:1"]}"#));
    let out = send(&mut f, &Data::default(), Message::Press("api.copy"));
    assert!(matches!(
        out.as_slice(),
        [Effect::Ask("advanced.notice", _)]
    ));
}

#[test]
fn regression_removed_rows_refuse_the_displayed_action() {
    let d = Data::default();
    for (cap, cmd, key, raw) in [
        (
            "power_after_tasks",
            "advanced-power-tasks",
            "task.pick.0",
            r#"{"running":[{"thread_id":"a"}]}"#,
        ),
        (
            "account_switch",
            "advanced-accounts",
            "switch.0",
            r#"{"store":"usable","offered":true,"profiles":[{"id":"a","state":"ready","mask":"Example"}]}"#,
        ),
        (
            "reset_credit",
            "advanced-resets",
            "rule.cancel.0",
            r#"{"rules":[{"rule_id":1,"capability":"reset_credit","state":"held"}]}"#,
        ),
        (
            "reset_credit",
            "advanced-resets",
            "family.now.0",
            r#"{"families":[{"minutes":300,"open_full":true}]}"#,
        ),
        (
            "keep_going",
            "advanced-keep-going",
            "keep.stop.0",
            r#"{"rows":[{"thread_id":"a","state":"on"}]}"#,
        ),
        (
            "usage_analytics",
            "advanced-analytics",
            "project.0",
            r#"{"projects":[{"key":"a","label":"Example"}]}"#,
        ),
    ] {
        for missing in [false, true] {
            let mut f = feature(cap, cmd, raw);
            draw(&mut f, &d);
            assert!(f.c.target(key).is_some(), "{key}");
            if missing {
                f.c.cards.remove(cmd);
            } else {
                f.c.cards.insert(cmd, Map::new());
            }
            let out = send(&mut f, &d, Message::Press(key));
            assert!(
                matches!(out.as_slice(), [Effect::Ask("advanced.notice", _)]),
                "{key} missing={missing}"
            );
            assert!(f.question.is_none());
        }
    }
}
#[test]
fn regression_account_and_credit_confirm_the_row_that_was_visible() {
    let d = Data::default();
    let mut f = feature(
        "account_switch",
        "advanced-accounts",
        r#"{"store":"usable","offered":true,"profiles":[{"id":"a","state":"ready","mask":"Example A"},{"id":"b","state":"ready","mask":"Example B"}]}"#,
    );
    draw(&mut f, &d);
    f.c.cards.insert("advanced-accounts",map(r#"{"store":"usable","offered":true,"profiles":[{"id":"b","state":"ready","mask":"Example B"},{"id":"a","state":"ready","mask":"Example A"}]}"#));
    let out = send(&mut f, &d, Message::Press("switch.0"));
    let q = build_dialog(out.into_iter().next().unwrap());
    assert_eq!(get(&f.question.unwrap().1, "id"), "a");
    assert_eq!(q.focus, q.cancel);
    use car_ui::tree::{Label, Widget};
    let body = q.tree.get::<Label>(q.body).unwrap().name();
    assert!(body.contains("Example A") && !body.contains("Example B"));
    let mut f = feature(
        "reset_credit",
        "advanced-resets",
        r#"{"families":[{"open_full":true,"minutes":300,"bucket":"alpha"},{"open_full":true,"minutes":300,"bucket":"beta"}]}"#,
    );
    draw(&mut f, &d);
    f.c.cards.insert("advanced-resets",map(r#"{"families":[{"open_full":true,"minutes":300,"bucket":"beta"},{"open_full":true,"minutes":300,"bucket":"alpha"}]}"#));
    send(&mut f, &d, Message::Press("family.now.0"));
    assert_eq!(get(&f.question.unwrap().1, "bucket"), "alpha");
}

#[test]
fn ledger_field_menu_respects_the_pointer_and_leaves_the_hourly_timer_alone() {
    use car_platform::ui::{Point, window::Event};
    let mut f = crate::tests::loaded();
    view(&Data::default(), &Advanced::default(), |v| {
        f.limits(v, v.host);
        let id = v.nodes.id("hourly").unwrap();
        v.nodes.focused = Some(id);
        let e = Event::Menu(Some(Point::new(5., 10.)));
        assert!(!f.field_input(&e, None, v, &mut vec![]));
        assert!(f.field_input(&e, Some("hourly"), v, &mut vec![]));
        assert!(f.fields.hourly.is_none());
        assert!(f.field_input(&Event::Menu(None), None, v, &mut vec![]));
        assert!(f.fields.hourly.is_none());
    });
}
#[test]
fn each_save_words_says_its_window() {
    let mut f = feature(
        "usage_wrap_up",
        "advanced-wordings",
        r#"{"limit":100,"wordings":{}}"#,
    );
    f.c.adopt(map(
        r#"{"done":true,"capabilities":[{"id":"usage_wrap_up","state":"armed","options":[{"key":"wrap_style","value":5,"choices":[5]}]}]}"#,
    ));
    view(&Data::default(), &Advanced::default(), |v| {
        f.build(v);
        for (button, key) in [
            ("save.five", "wrap_custom_five_hour"),
            ("save.week", "wrap_custom_weekly"),
        ] {
            let window = f.c.w(&format!("wording.{key}"));
            assert!(!window.is_empty() && spoken(v, button).ends_with(&window));
        }
    });
}

#[test]
fn a_message_for_a_reset_says_where_a_longer_one_is_turned_on() {
    for (most, told) in [(2000, true), (29962, false)] {
        let mut f = feature(
            "reset_message",
            "advanced-resets",
            &format!(
                r#"{{"limits":{{"words":{most}}},"families":[{{"bucket":"codex","minutes":300}}]}}"#
            ),
        );
        f.c.words = crate::tests::english();
        let mut found = false;
        view(&Data::default(), &Advanced::default(), |v| {
            f.build(v);
            assert!(v.nodes.id("reset.count").is_some(), "the form is open");
            v.tree.walk(|n| {
                found |= n.widget.is_some_and(|w| {
                    w.name().contains("Longer messages") && w.name().contains("29962")
                });
            });
        });
        assert_eq!(found, told, "{most}");
    }
}
