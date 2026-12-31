use super::*;

/// Card choices are immediate actions, not settings. Even a Save while the
/// card is being read cannot write them or touch a previously unknown startup entry.
#[test]
fn only_a_settings_edit_goes_to_save_and_an_untouched_startup_entry_is_left_alone() {
    let mut d = data(0);
    d.status = None;
    let mut s = settings(&d);
    assert!(s.model.registered.is_none());
    for (field, value) in ["shut_down", "any_end", "always", "30"]
        .into_iter()
        .enumerate()
    {
        s.power.pick(field, value);
    }
    assert_eq!(s.power.selected, ["shut_down", "any_end", "always", "30"]);
    assert!(!s.dirty());
    s.model.set("reduce_motion", true.into());
    d.ask(Read::Power);
    assert!(d.busy.reading_card() && !d.busy.waiting());
    let out = send(&mut s, &d, Message::Press("save"));
    assert_eq!(out.len(), 1);
    assert_eq!(sent(&out, "update"), r#"{"reduce_motion":true}"#);
    let answer = send(&mut s, &d, Message::Reply("save", golden("update")));
    assert!(matches!(
        answer.as_slice(),
        [Effect::Started(Some("settings.saved"))]
    ));
    assert_eq!(s.model.registered, None);
    assert!(!s.dirty());
}

#[test]
fn a_click_during_a_card_read_waits_then_asks_and_arms_only_once() {
    let mut d = data(0);
    let mut s = settings(&d);
    d.ask(Read::Power);
    assert!(s.power.can_switch());
    assert!(send(&mut s, &d, Message::Press(power::SWITCH)).is_empty());
    d.complete(Read::Power, case("power-action", 1), 0);
    assert!(matches!(
        send(&mut s, &d, Message::Shown).as_slice(),
        [Effect::Ask("power.confirm", _)]
    ));
    assert!(send(&mut s, &d, Message::Shown).is_empty());
    let out = send(&mut s, &d, yes_to("power.confirm"));
    assert_eq!(out.len(), 1);
    assert_eq!(
        sent(&out, "power-arm"),
        r#"{"action":"sleep","after":"all_recovered","repeat":"once","grace_minutes":5}"#
    );
    assert!(send(&mut s, &d, yes_to("power.confirm")).is_empty());
}
