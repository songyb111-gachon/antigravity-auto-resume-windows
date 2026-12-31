use super::*;
use crate::data::tests::golden;
use car_machine::json;
pub(super) fn case(name: &str, index: usize) -> Answer {
    if index == 0 {
        return golden(name);
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../tests/golden/bridge")
        .join(format!("{name}.json"));
    let cases = json::from_slice(&std::fs::read(path).unwrap())
        .unwrap()
        .into_object()
        .unwrap();
    Ok(Reply::read(map(&items(&cases, "cases")[index]).unwrap()["reply"].clone()).unwrap())
}
pub(super) fn reply(s: &str) -> Answer {
    Ok(Reply::read(json::from_str(s).unwrap()).unwrap())
}
pub(super) fn data(index: usize) -> Data {
    let mut d = Data::new();
    d.now = 1800000000.;
    d.still_shift = Some(0.);
    d.load("settings", "general", 0, 0);
    d.complete(Read::Describe, case("describe", index), 0);
    d.complete(Read::Settings, golden("settings"), 0);
    d.editors_ready();
    d.complete(Read::Power, golden("power-action"), 0);
    d.complete(Read::Status, golden("status"), 0);
    d.drain();
    d
}
#[test]
fn custom_text_is_counted_after_line_conversion() {
    assert_eq!(continuation::stored("  \r\n"), Value::Null);
    assert_eq!(continuation::stored("A\r\n😀 "), Value::from("A\n😀 "));
}

pub(super) fn settings(d: &Data) -> Settings {
    let mut s = Settings {
        locale: "en".into(),
        ..Settings::default()
    };
    s.sync(d);
    s.continuation.as_mut().unwrap().pending = false;
    s
}
fn send(s: &mut Settings, d: &Data, m: Message) -> Vec<Effect> {
    let mut out = vec![];
    s.receive(m, d, &mut out);
    out
}
pub(super) fn sent(effects: &[Effect], command: &str) -> String {
    let calls = effects
        .iter()
        .filter_map(|e| {
            if let Effect::Call(_, call, _) = e {
                Some(call)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].command, command);
    calls[0].argument.clone()
}
fn yes_to(k: Key) -> Message {
    Message::Answered(k, ResultOf::Dialog(Outcome::Accept, None))
}
fn no_to(k: Key) -> Message {
    Message::Answered(k, ResultOf::Dialog(Outcome::Cancel, None))
}
#[test]
fn save_diffs_refusal_later_edit_and_panel_follow() {
    let mut d = data(0);
    let mut s = settings(&d);
    assert!(!s.dirty());
    s.model.set("reduce_motion", true.into());
    assert!(s.dirty());
    s.model.set("reduce_motion", false.into());
    assert!(!s.dirty());
    s.model.set("reduce_motion", true.into());
    let mut observed = d.settings.clone().unwrap();
    observed.insert("panel_theme".into(), "dark".into());
    observed.insert("design".into(), "plain".into());
    d.observed = Some(observed.clone());
    s.sync(&d);
    assert!(s.reopen_note());
    assert_eq!(s.model.get("panel_theme"), "dark");
    assert_eq!(
        sent(&send(&mut s, &d, Message::Press("save")), "update"),
        r#"{"reduce_motion":true}"#
    );
    assert!(send(&mut s, &d, Message::Press("save")).is_empty());
    assert!(matches!(
        send(&mut s, &d, Message::Reply("save", case("update", 2))).as_slice(),
        [Effect::Ask("settings.save_failed", _)]
    ));
    assert!(s.dirty() && s.model.on("reduce_motion"));
    s.model.set("panel_theme", "system".into());
    observed.insert("panel_theme".into(), "light".into());
    d.observed = Some(observed);
    let update = send(&mut s, &d, Message::Press("save"));
    assert_eq!(
        sent(&update, "update"),
        r#"{"panel_theme":"system","reduce_motion":true}"#
    );
    s.model.set("show_tray", false.into());
    let result = send(&mut s, &d, Message::Reply("save", golden("update")));
    assert!(matches!(
        result.as_slice(),
        [Effect::Started(Some("settings.saved"))]
    ));
    assert_eq!(encode(&s.model.changes()), r#"{"show_tray":false}"#);
}
#[test]
fn startup_is_read_first_and_never_guessed_or_written_inside() {
    for (status, stuck) in [
        (None, false),
        (Some(true), false),
        (Some(false), false),
        (Some(false), true),
    ] {
        let mut d = data(0);
        d.status = None;
        d.stuck = stuck.then(|| "ExampleApp_ExampleUser".into());
        let mut s = settings(&d);
        assert_eq!(s.model.registered, None);
        send(&mut s, &d, Message::Press("setting.__startup"));
        assert_eq!(
            sent(&send(&mut s, &d, Message::Press("save")), "update"),
            "{}"
        );
        assert!(
            sent(
                &send(&mut s, &d, Message::Reply("save", golden("update"))),
                "status"
            )
            .is_empty()
        );
        let a = if let Some(value) = status {
            reply(&format!(
                r#"{{"ok":true,"status":{{"startup_enabled":{value}}}}}"#
            ))
        } else {
            reply(r#"{"ok":true,"status":{}}"#)
        };
        let effects = send(&mut s, &d, Message::Reply("startup.read", a));
        match status {
            None => {
                assert!(matches!(
                    effects.as_slice(),
                    [Effect::Started(Some("settings.startup_unchecked"))]
                ));
                assert!(s.dirty() && s.model.startup)
            }
            Some(true) => assert!(matches!(
                effects.as_slice(),
                [Effect::Started(Some("settings.saved"))]
            )),
            Some(false) if stuck => {
                assert!(!s.model.startup);
                assert!(matches!(
                    effects.as_slice(),
                    [Effect::Ask("inside", _), Effect::Started(_)]
                ))
            }
            Some(false) => {
                assert_eq!(sent(&effects, "startup"), r#"{"enabled":true}"#);
                let result = send(&mut s, &d, Message::Reply("startup", golden("startup")));
                assert!(matches!(
                    result.as_slice(),
                    [Effect::Started(Some("settings.saved"))]
                ));
            }
        }
        if status.is_some() {
            assert!(!s.dirty())
        }
    }
    let mut m = Model::default();
    let on = body([("startup_enabled", true.into())])
        .into_object()
        .unwrap();
    m.know(&on);
    assert!(m.startup && !m.dirty());
    m.startup = false;
    m.know(&on);
    m.know(&Map::new());
    assert!(!m.startup && m.dirty());
}
#[test]
fn defaults_require_acceptance_and_both_fresh_reads() {
    let mut d = data(0);
    let mut s = settings(&d);
    s.model.set("reduce_motion", true.into());
    let ask = send(&mut s, &d, Message::Press("restore"));
    assert!(matches!(ask.as_slice(), [Effect::Ask("restore", _)]));
    crate::actions::questions::check(ask, "Restore defaults", "Cancel", true);
    assert!(send(&mut s, &d, no_to("restore")).is_empty());
    assert!(s.dirty());
    send(&mut s, &d, Message::Press("restore"));
    let accepted = send(&mut s, &d, yes_to("restore"));
    assert_eq!(sent(&accepted, "defaults"), "");
    assert!(send(&mut s, &d, yes_to("restore")).is_empty());
    assert!(matches!(
        accepted[0],
        Effect::Call(
            _,
            Call {
                mode: crate::bridge::Mode::Once,
                ..
            },
            Work::Action
        )
    ));
    assert_eq!(
        sent(
            &send(&mut s, &d, Message::Reply("defaults", golden("defaults"))),
            "describe"
        ),
        ""
    );
    assert!(matches!(
        send(
            &mut s,
            &d,
            Message::Reply("restore.describe", case("describe", 1))
        )
        .as_slice(),
        [Effect::Settings(schema)] if !schema.is_empty()
    ));
    d.ask(Read::Settings);
    s.sync(&d);
    assert!(s.dirty());
    d.complete(Read::Settings, golden("settings"), 0);
    s.sync(&d);
    assert!(!s.dirty() && !s.model.allowed("observe_only"));
}
#[test]
fn policy_ceiling_notification_dependencies_and_schema_order() {
    let d = data(1);
    let mut s = settings(&d);
    let m = &mut s.model;
    assert_eq!(bounds(m.field("max_recovery_attempts").unwrap()).most, 2);
    assert_eq!(number(&m.values, "max_recovery_attempts"), 2.);
    assert!(m.allowed("max_recovery_attempts"));
    assert!(!m.allowed("quiet_hours_days") && !m.allowed("observe_only"));
    m.set("observe_only", true.into());
    assert!(!s.model.dirty());
    let m = &mut s.model;
    assert!(!m.allowed("stall_after"));
    m.set("notify_needs_you", true.into());
    assert!(m.allowed("stall_after") && m.allowed("needs_you_sound"));
    m.set("notifications", false.into());
    assert!(!m.allowed("notify_needs_you") && !m.allowed("notify_needs_you_policy"));
    assert!(m.allowed("notices_stay"));
    m.stay("power");
    m.stay("starting");
    m.stay("memory");
    m.stay("memory");
    assert_eq!(list(&m.values, "notices_stay"), ["starting", "power"]);
}
#[test]
fn drafts_preview_debounce_and_refusal_keep_exact_text() {
    let mut d = data(0);
    let mut s = settings(&d);
    let m = &mut s.model;
    m.set("continuation_style", "custom".into());
    m.set("custom_message_mode", "per_reason".into());
    m.set("interface_language", "ko".into());
    assert!(
        m.label(
            &Words {
                locale: "en",
                data: &d
            },
            "continuation_language",
            "follow"
        )
        .contains("한국어")
    );
    let c = s.continuation.as_mut().unwrap();
    c.local.load("  A\r\n😀 ");
    c.commit(m);
    d.schedule_preview(0, c.payload(m).unwrap());
    c.switch("timeout");
    c.local.load(" {bad} ");
    c.commit(m);
    c.switch("usage_limit");
    assert_eq!(c.local.value(), "  A\n😀 ");
    c.preview = "timeout".into();
    d.schedule_preview(300, c.payload(m).unwrap());
    d.preview_due(649);
    assert!(d.drain().is_empty());
    d.preview_due(650);
    let batch = d.drain();
    assert_eq!(batch.len(), 1);
    let (r, call) = &batch[0];
    assert_eq!(call.command, "preview-continuation");
    let arg = json::from_str(&call.argument)
        .unwrap()
        .into_object()
        .unwrap();
    let changes = object(&arg, "changes").unwrap();
    assert_eq!(text(&arg, "category"), Some("timeout"));
    assert_eq!(text(changes, "custom_message_timeout"), Some(" {bad} "));
    assert_eq!(
        text(changes, "custom_message_usage_limit"),
        Some("  A\n😀 ")
    );
    assert_eq!(changes.len(), 5 + m.reasons.len());
    d.schedule_preview(700, c.payload(m).unwrap());
    d.preview_due(1050);
    d.complete(*r, golden("preview-continuation"), 1051);
    assert!(!d.results.contains_key(&Read::Preview(0)));
    let r = d.drain()[0].0;
    d.complete(r, case("preview-continuation", 2), 1052);
    let (_, _, refusal) = continuation::preview(
        &Words {
            locale: "ko",
            data: &d,
        },
        d.results.get(&Read::Preview(0)),
    );
    assert!(!refusal.is_empty());
    c.switch("timeout");
    assert_eq!(c.local.value(), " {bad} ");
    assert!(car_ui::edit::Counter::custom(&"😀".repeat(2001)).over());
}

#[test]
fn power_confirm_once_disarm_without_prompt_and_reread_even_on_failure() {
    let d = data(0);
    let mut s = settings(&d);
    for (i, v) in ["shut_down", "any_end", "always", "30"]
        .into_iter()
        .enumerate()
    {
        s.power.pick(i, v)
    }
    for accept in [false, true] {
        assert!(matches!(
            send(&mut s, &d, Message::Press(power::SWITCH)).as_slice(),
            [Effect::Ask("power.confirm", _)]
        ));
        assert!(send(&mut s, &d, Message::Press(power::SWITCH)).is_empty());
        let effects = send(
            &mut s,
            &d,
            if accept {
                yes_to("power.confirm")
            } else {
                no_to("power.confirm")
            },
        );
        if accept {
            assert_eq!(
                sent(&effects, "power-arm"),
                r#"{"action":"shut_down","after":"any_end","repeat":"always","grace_minutes":30}"#
            );
            assert!(send(&mut s, &d, yes_to("power.confirm")).is_empty());
        } else {
            assert!(effects.is_empty())
        }
    }
    assert_eq!(
        sent(
            &send(
                &mut s,
                &d,
                Message::Reply("power-arm", case("power-arm", 1))
            ),
            "power-action"
        ),
        ""
    );
    send(
        &mut s,
        &d,
        Message::Reply("power-action", case("power-action", 4)),
    );
    assert_eq!(
        sent(
            &send(&mut s, &d, Message::Press(power::SWITCH)),
            "power-disarm"
        ),
        "{}"
    );
    assert!(send(&mut s, &d, Message::Press(power::SWITCH)).is_empty());
    assert_eq!(
        sent(
            &send(
                &mut s,
                &d,
                Message::Reply("power-disarm", case("power-disarm", 3))
            ),
            "power-action"
        ),
        ""
    );
    send(
        &mut s,
        &d,
        Message::Reply("power-action", case("power-action", 4)),
    );
    assert_eq!(
        sent(
            &send(&mut s, &d, Message::Press(power::SWITCH)),
            "power-disarm"
        ),
        "{}"
    );
    assert_eq!(
        sent(
            &send(
                &mut s,
                &d,
                Message::Reply("power-disarm", case("power-disarm", 1))
            ),
            "power-action"
        ),
        ""
    );
    send(
        &mut s,
        &d,
        Message::Reply("power-action", golden("power-action")),
    );
    assert!(!s.dirty());
    assert!(matches!(
        send(&mut s, &d, Message::Press("power.logs")).as_slice(),
        [Effect::Tool("logs", _)]
    ))
}

#[test]
fn power_read_holds_one_click_and_rechecks_the_offer_and_policy() {
    let mut d = data(0);
    let mut s = settings(&d);
    s.power.pick(0, "hibernate");
    d.ask(Read::Power);
    for _ in 0..2 {
        assert!(send(&mut s, &d, Message::Press(power::SWITCH)).is_empty())
    }
    assert!(s.power.held);
    d.complete(Read::Power, case("power-action", 1), 0);
    assert!(matches!(
        send(&mut s, &d, Message::Shown).as_slice(),
        [Effect::Ask("power.confirm", _)]
    ));
    assert!(send(&mut s, &d, Message::Shown).is_empty());
    assert_eq!(s.power.selected[0], "sleep");
    send(&mut s, &d, no_to("power.confirm"));
    for r in [
        case("power-action", 2),
        case("power-action", 3),
        reply(r#"{"ok":true,"result":{"upgrade_pending":true}}"#),
        reply(r#"{"ok":true,"result":{"actions":[{"value":"sleep","reason":"no_power_action"}]}}"#),
    ] {
        send(&mut s, &d, Message::Reply("power-action", r));
        assert!(!s.power.can_switch());
        assert!(send(&mut s, &d, Message::Press(power::SWITCH)).is_empty())
    }
}

#[test]
fn homes_write_only_extras_and_suggestions_are_immediate() {
    let mut d = data(0);
    d.complete(Read::Status,reply(r#"{"ok":true,"status":{"codex_homes":{"homes":[{"key":"","path":"C:/ExampleUser/Default"},{"key":"a","alias":"First","path":"C:/ExampleUser/Other"}]}}}"#),0);
    d.complete(Read::Homes, case("home-suggestion", 1), 0);
    let mut s = settings(&d);
    assert!(matches!(
        send(&mut s, &d, Message::Press("homes.rename.0")).as_slice(),
        [Effect::Ask("homes.alias", _)]
    ));
    let alias = &mut s.homes.alias.as_mut().unwrap().1;
    assert_eq!(alias, "First");
    *alias = "  Second  ".into();
    let rename = send(&mut s, &d, yes_to("homes.alias"));
    assert_eq!(
        sent(&rename, "update"),
        r#"{"codex_homes":[{"path":"C:/ExampleUser/Other","alias":"Second"}],"expected_codex_homes":[{"path":"C:/ExampleUser/Other","alias":"First"}]}"#
    );
    assert!(send(&mut s, &d, yes_to("homes.alias")).is_empty());
    let done = send(&mut s, &d, Message::Reply("homes.write", golden("update")));
    assert!(matches!(done[0], Effect::Refresh));
    assert_eq!(sent(&done, "home-suggestion"), "");
    assert_eq!(
        sent(
            &send(&mut s, &d, Message::Press("homes.remove.0")),
            "update"
        ),
        r#"{"codex_homes":[],"expected_codex_homes":[{"path":"C:/ExampleUser/Other","alias":"Second"}]}"#
    );
    assert!(matches!(
        send(&mut s, &d, Message::Press("homes.suggest.add")).as_slice(),
        [Effect::Ask("homes.alias", _)]
    ));
    assert_eq!(s.homes.alias.as_ref().unwrap().1, "other-codex");
    assert!(send(&mut s, &d, no_to("homes.alias")).is_empty());
    assert_eq!(
        sent(
            &send(&mut s, &d, Message::Press("homes.dismiss")),
            "home-dismiss"
        ),
        r#"{"path":"<scratch>\\other-codex"}"#
    );
    send(
        &mut s,
        &d,
        Message::Reply("home-dismiss", golden("home-dismiss")),
    );
    assert!(send(&mut s, &d, Message::Press("homes.dismiss")).is_empty());
    assert_eq!(
        sent(
            &send(&mut s, &d, Message::Press("homes.suggest.switch")),
            "update"
        ),
        r#"{"home_suggestions":false}"#
    );
    assert_eq!(
        sent(
            &send(&mut s, &d, Message::Reply("homes.toggle", golden("update"))),
            "home-suggestion"
        ),
        ""
    );
    assert!(!s.dirty());
    assert_eq!(homes::alias(&"😀".repeat(17)), "😀".repeat(16));
}

#[test]
fn own_values_use_the_capability_and_wait_for_validation() {
    use own::{InputValue, Own};
    let d = data(0);
    let mut s = settings(&d);
    let w = Words {
        locale: "en",
        data: &d,
    };
    s.model.set("notify_needs_you", true.into());
    let initial = s.model.get("stall_after").to_owned();
    let mut o = Own::new(&s.model, &w, "setting.stall_after", "stall_after").unwrap();
    if let InputValue::Amount {
        ref mut count,
        ref units,
        ref mut selected,
        ..
    } = o.input
    {
        *count = 60;
        *selected = units.iter().position(|v| v == "m").unwrap()
    } else {
        panic!()
    }
    s.own = Some(o);
    assert_eq!(
        sent(&send(&mut s, &d, yes_to("own")), "check-setting"),
        r#"{"name":"stall_after","value":"m60"}"#
    );
    assert!(send(&mut s, &d, yes_to("own")).is_empty());
    assert_eq!(s.model.get("stall_after"), initial);
    send(
        &mut s,
        &d,
        Message::Reply("check-setting", golden("check-setting")),
    );
    assert_eq!(s.model.get("stall_after"), "h1");
    let custom = |n: &str| object(s.model.field(n).unwrap(), "custom").unwrap();
    assert_eq!(
        InputValue::read(custom("quiet_hours_days"), "weekdays").compose(),
        "mon,tue,wed,thu,fri"
    );
    assert_eq!(
        InputValue::read(custom("quiet_hours_start"), "09:03").compose(),
        "09:03"
    );
    let mut o = Own::new(&s.model, &w, "setting.retry_wait_2", "retry_wait_2").unwrap();
    o.input = InputValue::read(custom("retry_wait_2"), "m5");
    let old = s.model.get("retry_wait_2").to_owned();
    s.own = Some(o);
    assert_eq!(
        sent(&send(&mut s, &d, yes_to("own")), "check-setting"),
        r#"{"name":"retry_wait_2","value":"m5"}"#
    );
    assert!(matches!(
        send(
            &mut s,
            &d,
            Message::Reply("check-setting", case("check-setting", 3))
        )
        .as_slice(),
        [Effect::Ask("own", _)]
    ));
    let o = s.own.as_ref().unwrap();
    assert!(o.refused);
    assert_eq!(o.input.compose(), "m5");
    assert_eq!(s.model.get("retry_wait_2"), old);
    s.model.set("retry_timing", "custom".into());
    s.model.set("retry_wait_2", "m23".into());
    assert_eq!(advanced::waits(&s.model).unwrap()[1], 23 * 60);
}

#[test]
fn external_panel_edit_during_update_does_not_become_a_local_change() {
    let mut d = data(0);
    let mut s = settings(&d);
    s.model.set("reduce_motion", true.into());
    send(&mut s, &d, Message::Press("save"));
    let mut observed = d.settings.clone().unwrap();
    observed.insert("panel_theme".into(), "dark".into());
    d.observed = Some(observed);
    send(&mut s, &d, Message::Reply("save", golden("update")));
    assert_eq!(s.model.get("panel_theme"), "dark");
    assert!(!s.dirty())
}
#[test]
fn an_offer_withdrawn_during_the_question_is_not_armed() {
    let d = data(0);
    let mut s = settings(&d);
    s.power.pick(0, "hibernate");
    let question = send(&mut s, &d, Message::Press(power::SWITCH));
    assert!(matches!(
        question.as_slice(),
        [Effect::Ask("power.confirm", _)]
    ));
    send(
        &mut s,
        &d,
        Message::Reply("power-action", case("power-action", 1)),
    );
    assert!(send(&mut s, &d, yes_to("power.confirm")).is_empty())
}

#[test]
fn mend_failed_return_to_general_keeps_the_armed_view() {
    let mut d = data(0);
    let mut s = settings(&d);
    send(
        &mut s,
        &d,
        Message::Reply("power-action", case("power-action", 4)),
    );
    d.select_section("appearance");
    d.select_section("general");
    s.sync(&d);
    d.complete(Read::Power, Err(crate::bridge::Error::Lost), 1);
    assert!(d.results.contains_key(&Read::Power));
    assert_eq!(
        sent(
            &send(&mut s, &d, Message::Press(power::SWITCH)),
            "power-disarm"
        ),
        "{}"
    );
}
#[test]
fn mend_restore_after_initial_describe_failure() {
    let mut d = Data::new();
    d.load("settings", "general", 0, 0);
    d.complete(Read::Describe, Err(crate::bridge::Error::Lost), 0);
    d.drain();
    let mut book = crate::page::Book::default();
    let page = crate::pages::STANDARD
        .iter()
        .find(|p| p.name == "settings")
        .unwrap();
    book.page(*page);
    book.deliver("settings", Message::Press("restore"), &d);
    book.deliver("settings", yes_to("restore"), &d);
    book.flush(&mut d, 0);
    for (command, a) in [
        ("defaults", golden("defaults")),
        ("describe", golden("describe")),
    ] {
        let (Read::Page(id), call) = d.drain().pop().unwrap() else {
            panic!()
        };
        assert_eq!(call.command, command);
        book.reply(id, a, &mut d);
        book.flush(&mut d, 0);
    }
    assert_eq!(d.drain()[0].0, Read::Settings);
    d.complete(Read::Settings, golden("settings"), 0);
    assert!(!d.settings_failed);
}

#[path = "only_edit.rs"]
mod only_edit;
