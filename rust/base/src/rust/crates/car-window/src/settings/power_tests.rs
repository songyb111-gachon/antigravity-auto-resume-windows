//! SettingsPower.cs on the page itself: the switch a person sees, not only what was sent.
use super::{
    interaction::page,
    tests::{case, data, reply},
    *,
};
use car_ui::{
    access::{Checked, Ready},
    controls::button::Button,
};

/// Every label of the page, in the order it is read.
pub(super) fn labels(v: &View<'_>) -> Vec<String> {
    let mut all = vec![];
    v.tree.walk(|n| {
        if let Some(l) = v.tree.get::<Label>(n.id) {
            all.push(l.name().to_owned())
        }
    });
    all
}
fn on(v: &View<'_>) -> bool {
    let id = v.nodes.id(power::SWITCH).unwrap();
    v.tree.get::<PowerSwitch>(id).unwrap().said().checked == Some(Checked::On)
}
fn ready(v: &View<'_>) -> bool {
    let id = v.nodes.id(power::SWITCH).unwrap();
    v.tree.get::<PowerSwitch>(id).unwrap().said().ready == Ready::Yes
}
/// What the window does with one message, and the page as it is drawn next.
fn send(s: &mut Settings, v: &mut View<'_>, m: Message) -> Vec<Effect> {
    let mut out = vec![];
    s.receive(m, v.data, &mut out);
    s.update(v);
    out
}
fn answered(accept: bool) -> Message {
    let outcome = if accept {
        Outcome::Accept
    } else {
        Outcome::Cancel
    };
    Message::Answered("power.confirm", ResultOf::Dialog(outcome, None))
}
fn calls(out: &[Effect]) -> Vec<&str> {
    out.iter()
        .filter_map(|e| match e {
            Effect::Call(_, call, _) => Some(&*call.command),
            _ => None,
        })
        .collect()
}
fn asked(out: &[Effect]) -> Vec<&str> {
    out.iter()
        .filter_map(|e| match e {
            Effect::Ask(key, _) => Some(*key),
            _ => None,
        })
        .collect()
}
fn with<'a>(v: &'a mut View<'_>, data: &'a Data) -> View<'a> {
    View {
        tree: &mut *v.tree,
        nodes: &mut *v.nodes,
        data,
        ..*v
    }
}
fn offers(i: usize) -> Data {
    let mut d = data(0);
    d.complete(Read::Power, case("power-action", i), 0);
    d
}

#[test]
fn the_switch_is_the_cards_first_line() {
    page(&data(0), |_, v, _, _| {
        let card = v.nodes.id("power.title").unwrap();
        let switch = v.tree.rect(v.nodes.id(power::SWITCH).unwrap());
        let mut heading = None;
        v.tree.walk(|n| {
            if v.tree
                .get::<Label>(n.id)
                .is_some_and(|l| l.name() == v.word("power.title"))
            {
                heading = Some(n.rect)
            }
            let inside = n.rect.y >= v.tree.rect(card).y && n.rect.end_y() <= switch.y;
            if inside && let Some(l) = v.tree.get::<Label>(n.id) {
                assert_eq!(l.name(), v.word("power.title"), "only its heading is above")
            }
        });
        assert!(heading.unwrap().end_y() <= switch.y);
        for key in power::FIELDS {
            assert!(v.tree.rect(v.nodes.id(key).unwrap()).y >= switch.end_y());
        }
    })
}

#[test]
fn it_moves_on_at_the_yes_and_back_off_before_a_refusal_is_said() {
    page(&data(0), |s, v, _, _| {
        assert_eq!(
            asked(&send(s, v, Message::Press(power::SWITCH))),
            ["power.confirm"]
        );
        assert!(!on(v), "nothing moves while it asks");
        assert!(send(s, v, answered(false)).is_empty());
        assert!(!on(v) && s.power.pending.is_none());
        send(s, v, Message::Press(power::SWITCH));
        assert_eq!(calls(&send(s, v, answered(true))), ["power-arm"]);
        assert_eq!(s.power.pending, Some(true));
        assert!(on(v), "on while the bridge is asked");
        let out = send(s, v, Message::Reply("power-arm", case("power-arm", 2)));
        assert_eq!(asked(&out), ["report"]);
        assert_eq!(calls(&out), ["power-action"]);
        assert_eq!(s.power.pending, None);
        assert!(!on(v), "off again in the frame before the report");
    })
}

#[test]
fn turning_it_off_asks_nothing_moves_at_once_and_a_refusal_puts_it_back() {
    page(&offers(4), |s, v, _, _| {
        assert!(on(v));
        let out = send(s, v, Message::Press(power::SWITCH));
        assert!(asked(&out).is_empty());
        assert_eq!(calls(&out), ["power-disarm"]);
        assert_eq!(s.power.pending, Some(false));
        assert!(!on(v), "at once, not at the answer");
        let refused = case("power-disarm", 3);
        let out = send(s, v, Message::Reply("power-disarm", refused));
        assert_eq!(asked(&out), ["report"]);
        assert!(on(v), "it is still on");
    })
}

#[test]
fn the_question_is_in_the_cards_words_and_starts_on_cancel() {
    page(&data(0), |s, v, skin, setter| {
        for picks in [
            ["sleep", "all_recovered", "once", "5"],
            ["hibernate", "handed_over_too", "always", "2"],
            ["shut_down", "any_end", "always", "30"],
        ] {
            for (i, value) in picks.into_iter().enumerate() {
                s.power.pick(i, value)
            }
            let mut out = send(s, v, Message::Press(power::SWITCH));
            let Some(Effect::Ask(_, Ask::Dialog(make))) = out.pop() else {
                panic!()
            };
            let d = make(setter, v.measure, v.room, skin).unwrap();
            assert!(d.cancel.is_some());
            assert_eq!((d.default, d.focus), (d.cancel, d.cancel));
            let body = d
                .tree
                .get::<Label>(d.body)
                .map(|l| l.name().to_owned())
                .unwrap_or_else(|| d.tree.get::<Editor>(d.body).unwrap().value().to_owned())
                .replace("\r\n", "\n");
            let words = v.word("power.confirm");
            assert!(body.starts_with(words.split('{').next().unwrap()));
            assert!(!body.contains('{'), "{body}");
            let minutes = words_of(v, picks);
            for (label, name) in minutes
                .iter()
                .zip(["Then: ", "When: ", "How often: ", "for: "])
            {
                assert!(
                    body.contains(&format!("{name}{label}\n")),
                    "{label}: {body}"
                )
            }
            let warned = body.contains(&v.word("power.confirm.shut_down"));
            assert_eq!(warned, picks[0] == "shut_down");
            assert!(send(s, v, answered(false)).is_empty(), "nothing is armed");
            assert!(!on(v));
        }
    })
}
fn words_of(v: &View<'_>, picks: [&str; 4]) -> [String; 4] {
    let [action, after, repeat, grace] = picks;
    [
        v.word(&format!("power.action.{action}")),
        v.word(&format!("power.after.{after}")),
        v.word(&format!("power.repeat.{repeat}")),
        words(v).field("time.minutes", "n", grace),
    ]
}

#[test]
fn every_offered_action_can_be_turned_on_and_the_switch_waits_for_a_call_in_flight() {
    let free = data(0);
    let mut busy = data(0);
    busy.busy.change(false, true);
    assert!(busy.busy.waiting());
    page(&free, |s, v, _, _| {
        assert_eq!(
            s.rows.combos[power::FIELDS[0]],
            ["sleep", "hibernate", "shut_down"]
        );
        for action in ["sleep", "hibernate", "shut_down"] {
            s.power.pick(0, action);
            let mut v = with(v, &free);
            s.update(&mut v);
            assert!(ready(&v), "{action}");
            let mut v = with(&mut v, &busy);
            s.update(&mut v);
            assert!(!ready(&v), "{action}");
            assert!(send(s, &mut v, Message::Press(power::SWITCH)).is_empty());
            // Drawn anew in the middle of it, by a status or what Windows offers.
            for whole in [false, true] {
                (s.card, s.rebuild) = (true, whole);
                s.update(&mut v);
                assert!(!ready(&v), "{action} drawn anew");
            }
            let mut v = with(&mut v, &free);
            s.update(&mut v);
            assert!(ready(&v), "{action} free again");
        }
    })
}

#[test]
fn what_windows_does_not_offer_is_said_once() {
    let off = "power.unavailable.hibernate";
    let account = "power.unavailable.privilege";
    let program = "power.unavailable.no_power_action";
    let mut turned_off = data(0);
    turned_off.complete(
        Read::Power,
        reply(r#"{"ok":true,"result":{"view":{},"actions":[{"value":"sleep","available":false,"reason":"no_power_action"},{"value":"hibernate","available":false,"reason":"no_power_action"},{"value":"shut_down","available":false,"reason":"no_power_action"}],"managed":false,"upgrade_pending":false}}"#),
        0,
    );
    for (d, said, blocked) in [
        (data(0), None, false),
        (offers(1), Some(off), false),
        (offers(2), Some(account), true),
        (turned_off, Some(program), true),
    ] {
        page(&d, |s, v, _, _| {
            let all = labels(v);
            for key in [off, account, program] {
                let count = all.iter().filter(|l| **l == v.word(key)).count();
                assert_eq!(count, usize::from(said == Some(key)), "{key}")
            }
            assert_eq!(s.rows.combos[power::FIELDS[0]].is_empty(), blocked);
            for key in power::FIELDS {
                let id = v.nodes.id(key).unwrap();
                assert_eq!(
                    v.tree.get::<dropdown::Field>(id).unwrap().ready(),
                    !blocked,
                    "{key}"
                );
            }
            assert_eq!(ready(v), !blocked);
        })
    }
}

#[test]
fn an_administrators_key_greys_the_whole_card_and_says_so() {
    for (d, managed) in [(offers(3), true), (offers(0), false)] {
        page(&d, |_, v, _, _| {
            assert_eq!(labels(v).contains(&v.word("power.managed")), managed);
            let logs = v.nodes.id("power.logs").unwrap();
            let logs = v.tree.get::<Spoken<Button>>(logs).unwrap();
            assert_eq!(logs.0.touch().is_ready(), !managed);
            assert_eq!(ready(v), !managed);
            for key in power::FIELDS {
                let id = v.nodes.id(key).unwrap();
                assert_eq!(v.tree.get::<dropdown::Field>(id).unwrap().ready(), !managed);
            }
        })
    }
}

#[test]
fn a_status_says_off_without_its_file_and_that_a_stopped_watcher_waits() {
    let status = |power: &str| {
        let mut d = offers(4);
        let body = format!(r#"{{"ok":true,"status":{{"watcher_running":false{power}}}}}"#);
        d.complete(Read::Status, reply(&body), 1);
        d.drain();
        d
    };
    let none = status("");
    let mut armed = status(
        r#","power_action":{"armed":{"action":"sleep","after":"all_recovered","repeat":"once","grace_seconds":300},"shown":null,"last":null}"#,
    );
    armed.snapshot_revision += 1;
    page(&offers(4), |s, v, _, _| {
        assert!(on(v));
        for (d, is_on) in [(&none, false), (&armed, true)] {
            let mut v = with(v, d);
            assert!(
                send(s, &mut v, Message::Tick).is_empty(),
                "nothing is asked"
            );
            let said = v
                .tree
                .get::<PowerSwitch>(v.nodes.id(power::SWITCH).unwrap());
            let state = if is_on {
                "power.state.on.sleep"
            } else {
                "power.state.off"
            };
            assert_eq!(said.unwrap().said().help, v.word(state));
            assert_eq!(on(&v), is_on);
            assert_eq!(labels(&v).contains(&v.word("power.wait.watcher")), is_on);
        }
    })
}

// tests/test_gui_view_logs.py: under how the action last ended, over the help, with its own words and its card's name.
#[test]
fn view_logs_stands_under_the_last_run_names_its_card_and_asks_for_the_actions_lines() {
    let d = offers(4);
    page(&d, |s, v, _, _| {
        let last = map_of(r#"{"view":{"last":{"result":"failed","at":1800000000}}}"#);
        s.power.options(&last);
        s.card = true;
        s.update(v);
        v.tree.arrange(v.room, v.measure);
        let button = v.nodes.id("power.logs").unwrap();
        let line = |v: &View<'_>, start: &str| {
            let mut found = None;
            v.tree.walk(|n| {
                if n.widget.is_some_and(|w| w.name().starts_with(start)) {
                    found = Some(n.rect)
                }
            });
            found.unwrap_or_else(|| panic!("{start}: {:?}", labels(v)))
        };
        let failed = v.word("power.last.failed");
        let failed = line(v, failed.split('{').next().unwrap());
        let help = line(v, &v.word("power.help"));
        let at = v.tree.rect(button);
        assert!(at.y >= failed.end_y() && at.end_y() <= help.y);
        let said = v.tree.get::<Spoken<Button>>(button).unwrap().said();
        assert_eq!(said.name, v.word("logs.view"));
        assert_eq!(said.help, v.word("power.title"));
        for locale in ["en", "ko"] {
            s.locale = locale.into();
            let out = send(s, v, Message::Press("power.logs"));
            let [Effect::Tool("logs", Value::Str(words))] = &out[..] else {
                panic!()
            };
            assert_eq!(words.as_str(), Some("power action"));
        }
    })
}
fn map_of(s: &str) -> Map {
    car_machine::json::from_str(s)
        .unwrap()
        .into_object()
        .unwrap()
}

#[test]
fn first_hour_off_during_read_is_an_order_before_leaving_page() {
    let mut d = offers(4);
    d.ask(Read::Power);
    page(&offers(4), |s, v, _, _| {
        let v = &mut with(v, &d);
        assert!(on(v));
        let out = send(s, v, Message::Press(power::SWITCH));
        assert_eq!(calls(&out), ["power-disarm"]);
        assert!(!s.power.held);
        assert!(!on(v));
    });
}

#[test]
fn first_hour_off_during_post_arm_read_stays_off_until_its_reply() {
    page(&offers(4), |s, v, _, _| {
        s.power.pending = Some(true);
        s.power.reading = true;
        assert_eq!(
            calls(&send(s, v, Message::Press(power::SWITCH))),
            ["power-disarm"]
        );
        send(
            s,
            v,
            Message::Reply("power-action", case("power-action", 4)),
        );
        assert!(!on(v));
        assert!(send(s, v, Message::Press(power::SWITCH)).is_empty());
    });
}

#[test]
fn equal_status_keeps_both_power_lines_without_another_layout() {
    let sample = || {
        let mut d = data(0);
        d.complete(Read::Power, reply(r#"{"ok":true,"result":{"view":{"last":{"result":"failed","at":1800000000}},
            "actions":[{"value":"sleep","available":false,"reason":"no_sleep_state"},
                       {"value":"hibernate","available":true},{"value":"shut_down","available":true}]}}"#), 0);
        d.complete(
            Read::Status,
            reply(
                r#"{"ok":true,"status":{"watcher_running":true,
            "power_action":{"last":{"result":"failed","at":1800000000}}}}"#,
            ),
            1,
        );
        d
    };
    let mut d = sample();
    page(&sample(), |s, v, _, setter| {
        let before = (v.tree.laid(), setter.kept());
        let check = |v: &View<'_>| {
            let lines = labels(v);
            assert!(lines.contains(&v.word("power.unavailable.sleep")));
            let failed = v.word("power.last.failed");
            assert!(
                lines
                    .iter()
                    .any(|l| l.starts_with(failed.split('{').next().unwrap()))
            );
        };
        check(v);
        for _ in 0..10 {
            d.snapshot_revision += 1;
            s.update(&mut with(v, &d));
            v.tree.arrange(v.room, v.measure);
            check(v);
            assert_eq!((v.tree.laid(), setter.kept()), before);
        }
    })
}
