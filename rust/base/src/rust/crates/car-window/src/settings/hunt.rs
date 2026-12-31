//! Settings edits while the bridge is answering.
use super::{
    tests::{data, reply, sent, settings},
    *,
};
use crate::data::tests::golden;

fn send(s: &mut Settings, d: &Data, m: Message) -> Vec<Effect> {
    let mut out = vec![];
    s.receive(m, d, &mut out);
    out
}

#[test]
fn changes_follow_the_latest_observed_policy() {
    let mut d = data(0);
    d.settings
        .as_mut()
        .unwrap()
        .insert("observe_only".into(), true.into());
    let mut s = settings(&d);
    let mut other = d.settings.clone().unwrap();
    other.insert("observe_only".into(), false.into());
    s.model.set("quiet_hours_start", "07:00".into());
    other.insert("quiet_hours_end".into(), "16:00".into());
    d.observed = Some(other);
    s.sync(&d);
    assert!(!s.model.on("observe_only"));
    assert_eq!(s.model.get("quiet_hours_end"), "16:00");
    s.model.set("observe_only", true.into());
    let update = sent(&send(&mut s, &d, Message::Press("save")), "update");
    assert!(update.contains(r#""observe_only":true"#));
    assert!(update.contains("07:00"));
    assert!(!update.contains("16:00"));
}

#[test]
fn the_home_update_names_the_list_it_was_built_from() {
    let mut d = data(0);
    d.complete(Read::Status, reply(r#"{"ok":true,"status":{"codex_homes":{"homes":[{"key":"a","path":"C:/A","alias":"A"}]}}}"#), 0);
    let mut s = settings(&d);
    let update = sent(
        &send(&mut s, &d, Message::Press("homes.remove.0")),
        "update",
    );
    assert!(update.contains(r#""expected_codex_homes":[{"path":"C:/A","alias":"A"}]"#));
}

#[test]
fn a_second_removal_keeps_the_first_removed() {
    let mut d = data(0);
    d.complete(Read::Status, reply(r#"{"ok":true,"status":{"codex_homes":{"homes":[{"key":"a","path":"C:/A","alias":"A"},{"key":"b","path":"C:/B","alias":"B"}]}}}"#), 0);
    let mut s = settings(&d);
    send(&mut s, &d, Message::Press("homes.remove.0"));
    assert!(send(&mut s, &d, Message::Press("homes.remove.1")).is_empty());
    let effects = send(&mut s, &d, Message::Reply("homes.write", golden("update")));
    let update = effects
        .iter()
        .find_map(|e| match e {
            Effect::Call("homes.write", c, _) => Some(c.argument.as_str()),
            _ => None,
        })
        .unwrap();
    assert!(update.contains(r#""codex_homes":[]"#), "{update}");
    assert!(update.contains(r#""expected_codex_homes":[{"path":"C:/B","alias":"B"}]"#));
}

#[test]
fn late_startup_status_is_never_an_edit() {
    let mut d = data(0);
    d.status = None;
    let mut s = settings(&d);
    s.model.set("reduce_motion", true.into());
    send(&mut s, &d, Message::Press("save"));
    d.complete(
        Read::Status,
        reply(r#"{"ok":true,"status":{"startup_enabled":true}}"#),
        1,
    );
    let effects = send(&mut s, &d, Message::Reply("save", golden("update")));
    assert_eq!(s.model.registered, Some(true));
    assert!(matches!(effects.as_slice(), [Effect::Started(_)]));
}

#[test]
fn startup_follows_the_save_even_beside_a_home_request() {
    let mut d = data(0);
    d.complete(
        Read::Status,
        reply(r#"{"ok":true,"status":{"startup_enabled":false}}"#),
        0,
    );
    d.drain();
    let mut book = crate::page::Book::default();
    book.page(
        *crate::pages::STANDARD
            .iter()
            .find(|p| p.name == "settings")
            .unwrap(),
    );
    for key in ["setting.__startup", "save", "homes.suggest.switch"] {
        book.deliver("settings", Message::Press(key), &d);
        book.flush(&mut d, 0);
    }
    let sent = d.drain();
    let calls: Vec<_> = sent
        .iter()
        .filter(|(_, call)| call.command == "update")
        .collect();
    assert_eq!(calls.len(), 2);
    let Read::Page(id) = calls[0].0 else { panic!() };
    book.reply(id, golden("update"), &mut d);
    book.flush(&mut d, 0);
    assert!(d.drain().iter().any(|(_, call)| call.command == "startup"));
}

#[test]
fn the_arming_survives_a_lost_reread() {
    let d = data(0);
    let mut s = settings(&d);
    send(&mut s, &d, Message::Reply("power-arm", golden("power-arm")));
    send(
        &mut s,
        &d,
        Message::Reply("power-action", Err(crate::bridge::Error::Lost)),
    );
    assert_eq!(
        sent(
            &send(&mut s, &d, Message::Press(power::SWITCH)),
            "power-disarm"
        ),
        "{}"
    );
}

#[test]
fn unreadable_power_does_not_offer_to_arm() {
    let d = data(0);
    let mut s = settings(&d);
    s.power.status(
        &body([("power_action", body([("unreadable", true.into())]))])
            .into_object()
            .unwrap(),
    );
    assert!(!s.power.can_switch());
}

fn restoring(d: &Data) -> Settings {
    let mut s = settings(d);
    s.model.set("observe_only", true.into());
    send(&mut s, d, Message::Press("restore"));
    s.confirm_restore(true, &mut vec![]);
    s
}

#[test]
fn a_tick_before_the_settings_request_is_not_its_reply() {
    let mut d = data(0);
    let mut s = restoring(&d);
    send(&mut s, &d, Message::Reply("defaults", golden("defaults")));
    send(
        &mut s,
        &d,
        Message::Reply("restore.describe", golden("describe")),
    );
    s.sync(&d);
    assert!(s.restoring);
    d.ask(Read::Settings);
    d.complete(Read::Settings, golden("settings"), 1);
    s.sync(&d);
    assert!(!s.restoring && !s.model.on("observe_only"));
}

#[test]
fn edits_wait_for_restore() {
    let d = data(0);
    let mut s = restoring(&d);
    let was = s.model.startup;
    send(&mut s, &d, Message::Press("setting.__startup"));
    assert_eq!(s.model.startup, was);
}

#[test]
fn custom_hours_keep_the_seconds() {
    let d = data(0);
    let w = Words {
        locale: "en",
        data: &d,
    };
    for seconds in [1, 59] {
        assert_eq!(
            advanced::duration(&w, 3600 + seconds),
            format!(
                "{} {}",
                advanced::duration(&w, 3600),
                advanced::duration(&w, seconds)
            )
        );
    }
}

#[test]
fn equal_empty_drafts_do_not_share_undo() {
    let mut d = data(0);
    d.section = "continuation".into();
    let m = d.settings.as_mut().unwrap();
    m.insert("continuation_style".into(), "custom".into());
    m.insert("custom_message_mode".into(), "per_reason".into());
    interaction::page(&d, |s, v, _, _| {
        let id = v.nodes.id(LOCAL).unwrap();
        v.tree.change::<Editor>(id, |e| {
            e.insert("A");
            e.select(0, 1);
            e.insert("");
            assert_eq!(e.value(), "");
            None
        });
        s.pick(continuation::REASON, 1, &d, &mut vec![]);
        s.update(v);
        v.tree.change::<Editor>(v.nodes.id(LOCAL).unwrap(), |e| {
            assert!(!e.undo(false));
            None
        });
    });
}

#[test]
fn typed_counts_reach_the_strict_validator() {
    use car_ui::controls::number::Number;
    for (typed, expected) in [
        ("99", "99"),
        ("-1", "-1"),
        ("", "\"\""),
        ("١٢", "12"),
        ("۵", "5"),
        ("１２", "12"),
    ] {
        let mut d = data(0);
        d.section = "advanced".into();
        interaction::page(&d, |s, v, _, _| {
            let name = "setting.max_recovery_attempts";
            let id = v.nodes.id(name).unwrap();
            v.nodes.focused = Some(id);
            s.update(v);
            v.tree.change::<Number>(id, |n| {
                n.editor().select(0, 1);
                None
            });
            if typed.is_empty() {
                s.input(&interaction::key(8, true), Some(name), v, &mut vec![]);
            }
            for ch in typed.chars() {
                s.input(&Event::Text(ch), Some(name), v, &mut vec![]);
            }
            v.nodes.focused = None;
            s.update(v);
            let update = sent(&send(s, &d, Message::Press("save")), "update");
            assert!(
                update.contains(&format!(r#""max_recovery_attempts":{expected}"#)),
                "{typed}: {update}"
            );
        });
    }
}

#[test]
fn a_negative_hour_is_never_checked_as_midnight() {
    use car_ui::controls::number::Number;
    interaction::page(&data(0), |s, v, skin, setter| {
        let w = words(v);
        let own = own::Own::new(
            &s.model,
            &w,
            "setting.quiet_hours_start",
            "quiet_hours_start",
        )
        .unwrap();
        let Effect::Ask(_, Ask::Dialog(build)) = dialogs::own(&w, &own) else {
            panic!()
        };
        let mut d = build(setter, v.measure, v.room, skin).unwrap();
        s.own = Some(own);
        let mut first = None;
        d.tree.walk(|n| {
            if first.is_none() && d.tree.get::<Number>(n.id).is_some() {
                first = Some(n.id)
            }
        });
        d.tree.change::<Number>(first.unwrap(), |n| {
            n.editor().load("-1");
            None
        });
        s.dialog_input("own", &mut d, None, v.clock);
        let mut out = vec![];
        s.own.as_mut().unwrap().check(&mut out);
        assert!(sent(&out, "check-setting").contains("-1:"));
    });
}

#[test]
fn a_restore_read_can_be_retried_after_failure() {
    let mut d = data(0);
    let mut s = restoring(&d);
    send(&mut s, &d, Message::Reply("defaults", golden("defaults")));
    send(
        &mut s,
        &d,
        Message::Reply("restore.describe", golden("describe")),
    );
    d.ask(Read::Settings);
    d.complete(Read::Settings, Err(crate::bridge::Error::Lost), 1);
    s.sync(&d);
    d.f5();
    assert!(d.loading(Read::Settings));
    d.complete(Read::Settings, golden("settings"), 2);
    s.sync(&d);
    assert!(!s.restoring && !s.model.on("observe_only"));
}

#[test]
fn a_local_edit_during_save_does_not_follow_its_own_reply_back() {
    let mut d = data(0);
    let mut s = settings(&d);
    s.model.set("observe_only", true.into());
    send(&mut s, &d, Message::Press("save"));
    s.model.set("observe_only", false.into());
    let mut current = d.settings.clone().unwrap();
    current.insert("observe_only".into(), true.into());
    d.observed = Some(current);
    send(&mut s, &d, Message::Reply("save", golden("update")));
    assert!(!s.model.on("observe_only"));
    assert_eq!(encode(&s.model.changes()), r#"{"observe_only":false}"#);
}

#[test]
fn renaming_the_other_home_does_not_undo_a_removal() {
    let mut d = data(0);
    d.complete(Read::Status, reply(r#"{"ok":true,"status":{"codex_homes":{"homes":[{"key":"a","path":"C:/A","alias":"A"},{"key":"b","path":"C:/B","alias":"B"}]}}}"#), 0);
    let mut s = settings(&d);
    send(&mut s, &d, Message::Press("homes.remove.0"));
    send(&mut s, &d, Message::Press("homes.rename.1"));
    s.homes.alias.as_mut().unwrap().1 = "Renamed".into();
    s.homes.answered(true, &mut vec![]);
    let effects = send(&mut s, &d, Message::Reply("homes.write", golden("update")));
    assert!(effects.iter().any(|e| matches!(e,
        Effect::Call("homes.write",c,_) if c.argument.contains("Renamed") && !c.argument.contains("C:/A")
    )));
}

#[test]
fn a_failed_restore_description_cannot_revive_a_draft() {
    let mut d = data(0);
    let mut s = restoring(&d);
    send(&mut s, &d, Message::Reply("defaults", golden("defaults")));
    let effects = send(
        &mut s,
        &d,
        Message::Reply("restore.describe", Err(crate::bridge::Error::Lost)),
    );
    assert!(!s.dirty());
    assert!(send(&mut s, &d, Message::Press("save")).is_empty());
    assert!(matches!(effects.first(), Some(Effect::DescriptionFailed)));
    d.description_failed();
    d.f5();
    assert!(d.loading(Read::Describe));
    d.complete(Read::Describe, golden("describe"), 1);
    assert!(d.loading(Read::Settings));
    d.complete(Read::Settings, golden("settings"), 2);
    s.sync(&d);
    assert!(s.ready && !s.model.on("observe_only"));
    s.model.set("reduce_motion", true.into());
    assert!(!sent(&send(&mut s, &d, Message::Press("save")), "update").contains("observe_only"));
}

#[test]
fn an_edit_during_validation_outlives_success_and_refusal() {
    for answer in [
        reply(r#"{"ok":true,"result":{"value":"07:00"}}"#),
        Err(crate::bridge::Error::Lost),
    ] {
        let d = data(0);
        let mut s = settings(&d);
        let name = "quiet_hours_start";
        let mut o = own::Own::new(
            &s.model,
            &Words {
                locale: "en",
                data: &d,
            },
            "setting.quiet_hours_start",
            name,
        )
        .unwrap();
        o.input = own::InputValue::Time(7, 0);
        s.own = Some(o);
        s.routing.live = true;
        s.check_own(true, &mut vec![]);
        s.own.as_mut().unwrap().input = own::InputValue::Time(8, 30);
        let asked_again = answer.is_ok();
        if asked_again {
            s.check_own(true, &mut vec![]);
        }
        send(&mut s, &d, Message::Reply("check-setting", answer));
        assert_ne!(s.model.get(name), "07:00");
        let o = s.own.as_ref().unwrap();
        assert!(!o.refused);
        let mut out = vec![];
        s.check_own(false, &mut out);
        if !asked_again {
            assert!(out.is_empty());
            s.check_own(true, &mut out);
        }
        assert!(sent(&out, "check-setting").contains("08:30"));
        send(
            &mut s,
            &d,
            Message::Reply(
                "check-setting",
                reply(r#"{"ok":true,"result":{"value":"08:30"}}"#),
            ),
        );
        assert_eq!(s.model.get(name), "08:30");
    }
}

#[test]
fn live_dialog_edits_hold_an_update_until_cancelled_or_accepted() {
    let mut d = data(0);
    d.complete(Read::Status, reply(r#"{"ok":true,"status":{"codex_homes":{"homes":[{"key":"a","path":"C:/A","alias":"A"}]}}}"#),0);
    let mut s = settings(&d);
    send(&mut s, &d, Message::Press("homes.rename.0"));
    assert!(!s.dirty());
    s.homes.alias.as_mut().unwrap().1 = "unfinished".into();
    assert!(s.dirty());
    s.homes.answered(false, &mut vec![]);
    assert!(!s.dirty());
    for answer in [false, true] {
        s.own = own::Own::new(
            &s.model,
            &Words {
                locale: "en",
                data: &d,
            },
            "setting.quiet_hours_start",
            "quiet_hours_start",
        );
        assert!(!s.dirty());
        s.own.as_mut().unwrap().input = own::InputValue::Time(7, 13);
        assert!(s.dirty());
        if answer {
            s.check_own(true, &mut vec![]);
            assert!(s.dirty());
            send(
                &mut s,
                &d,
                Message::Reply(
                    "check-setting",
                    reply(r#"{"ok":true,"result":{"value":"07:13"}}"#),
                ),
            );
            assert!(s.own.is_none() && s.dirty());
        } else {
            send(
                &mut s,
                &d,
                Message::Answered("own", ResultOf::Dialog(Outcome::Cancel, None)),
            );
            assert!(!s.dirty());
        }
    }
}

#[test]
fn provider_writes_reach_the_time_validator_just_as_typed() {
    use car_ui::{access, controls::number::Number};
    interaction::page(&data(0), |s, v, skin, setter| {
        let w = words(v);
        let own = own::Own::new(
            &s.model,
            &w,
            "setting.quiet_hours_start",
            "quiet_hours_start",
        )
        .unwrap();
        let Effect::Ask(_, Ask::Dialog(build)) = dialogs::own(&w, &own) else {
            panic!()
        };
        let mut d = build(setter, v.measure, v.room, skin).unwrap();
        s.own = Some(own);
        let mut providers = car_ui::list::providers::Providers::default();
        let fields: Vec<_> = providers
            .read(&d.tree, v.clock, "Time", d.focus, d.room.flow)
            .0
            .into_iter()
            .filter_map(|node| {
                d.tree.get::<Number>(providers.node(node.key)?)?;
                assert!(matches!(node.said.value, access::Value::Text(..)));
                Some(node.key)
            })
            .collect();
        assert_eq!(fields.len(), 2);
        for (index, words, expected) in
            [(0, "-1", "-1:00"), (0, "１２", "12:00"), (1, "75", "12:75")]
        {
            let request = access::Request {
                key: providers.node(fields[index]).unwrap().key(),
                act: Act::Write(words.into()),
            };
            let (id, act) = access::perform(&mut d.tree, v.clock, request).unwrap();
            assert!(s.access_field(
                "own",
                &mut d,
                v.clock,
                &crate::page::DialogAction {
                    id,
                    act,
                    part: None
                }
            ));
            let mut out = vec![];
            s.own.clone().unwrap().check(&mut out);
            let received = sent(&out, "check-setting");
            assert!(received.contains(expected), "{received}");
        }
    });
}

#[test]
fn reopening_settings_retries_a_failed_read_after_restore() {
    let mut d = data(0);
    let mut s = restoring(&d);
    send(&mut s, &d, Message::Reply("defaults", golden("defaults")));
    let effects = send(
        &mut s,
        &d,
        Message::Reply("restore.describe", golden("describe")),
    );
    let [Effect::Settings(schema)] = effects.as_slice() else {
        panic!("missing reload")
    };
    d.reload_defaults(schema.clone());
    d.complete(Read::Settings, Err(crate::bridge::Error::Lost), 1);
    s.sync(&d);
    assert!(!s.ready);
    d.show("overview", 2);
    d.complete(Read::Dashboard, golden("dashboard"), 3);
    d.show("settings", 4);
    assert!(d.loading(Read::Settings));
    assert!(!d.loading(Read::Describe));
    d.complete(Read::Settings, golden("settings"), 5);
    s.sync(&d);
    assert!(s.ready && !s.restoring && !s.model.on("observe_only"));
}
