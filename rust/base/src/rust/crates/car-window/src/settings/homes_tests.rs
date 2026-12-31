//! The Codex homes card beside the calls it does not wait for.
use super::{
    tests::{case, data, reply},
    *,
};
use crate::data::tests::golden;

fn settings(d: &Data) -> Settings {
    let mut s = Settings {
        locale: "en".into(),
        ..Settings::default()
    };
    s.sync(d);
    s.continuation.as_mut().unwrap().pending = false;
    s
}
fn send(s: &mut Settings, d: &Data, m: Message) -> Vec<String> {
    let mut out = vec![];
    s.receive(m, d, &mut out);
    out.into_iter()
        .filter_map(|e| match e {
            Effect::Call(_, call, work) => {
                assert!(
                    work != Work::Action,
                    "refused while an action is on its way"
                );
                Some(call.argument)
            }
            _ => None,
        })
        .collect()
}
const TWO: &str = r#"{"ok":true,"status":{"codex_homes":{"homes":[{"key":"","path":"C:/ExampleUser/Default"},{"key":"a","alias":"First","path":"C:/ExampleUser/Other"}]}}}"#;

#[test]
fn a_dismissed_home_is_not_offered_again_by_a_read_that_fails() {
    let mut d = data(0);
    d.select_section("advanced");
    d.complete(Read::Homes, case("home-suggestion", 1), 0);
    let mut s = settings(&d);
    assert_eq!(send(&mut s, &d, Message::Press("homes.dismiss")).len(), 1);
    send(
        &mut s,
        &d,
        Message::Reply("home-dismiss", golden("home-dismiss")),
    );
    d.select_section("general");
    d.select_section("advanced");
    s.sync(&d);
    d.complete(Read::Homes, Err(crate::bridge::Error::Lost), 1);
    s.sync(&d);
    assert!(send(&mut s, &d, Message::Press("homes.dismiss")).is_empty());
    // An answer that came is newer, also where it is the same again.
    d.complete(Read::Homes, case("home-suggestion", 1), 2);
    s.sync(&d);
    assert_eq!(send(&mut s, &d, Message::Press("homes.dismiss")).len(), 1);
}

#[test]
fn the_card_works_through_an_action_and_sends_what_was_asked_last() {
    let mut d = data(0);
    d.complete(Read::Status, reply(TWO), 0);
    let mut s = settings(&d);
    d.busy.change(false, true);
    let off = r#"{"home_suggestions":false}"#;
    let switch = || Message::Press("homes.suggest.switch");
    assert_eq!(send(&mut s, &d, switch()), [off]);
    assert!(send(&mut s, &d, switch()).is_empty());
    let answer = || Message::Reply("homes.toggle", golden("update"));
    assert_eq!(
        send(&mut s, &d, answer())[0],
        r#"{"home_suggestions":true}"#
    );
    assert_eq!(
        send(&mut s, &d, answer()),
        [""],
        "the suggestion read again"
    );
    let none = r#"{"codex_homes":[],"expected_codex_homes":[{"path":"C:/ExampleUser/Other","alias":"First"}]}"#;
    assert_eq!(send(&mut s, &d, Message::Press("homes.remove.0")), [none]);
    assert!(send(&mut s, &d, Message::Press("homes.remove.0")).is_empty());
    let answer = Message::Reply("homes.write", golden("update"));
    assert_eq!(
        send(&mut s, &d, answer)[0],
        r#"{"codex_homes":[],"expected_codex_homes":[]}"#
    );
}

#[test]
fn first_hour_failed_last_suggestion_returns_to_confirmed_state() {
    for first_ok in [false, true] {
        let d = data(0);
        let mut s = settings(&d);
        let switch = || Message::Press("homes.suggest.switch");
        let failed = || Message::Reply("homes.toggle", Err(crate::bridge::Error::Lost));
        send(&mut s, &d, switch());
        send(&mut s, &d, failed());
        assert_eq!(s.homes.suggesting, Some(true));
        send(&mut s, &d, switch());
        send(&mut s, &d, switch());
        send(
            &mut s,
            &d,
            if first_ok {
                Message::Reply("homes.toggle", golden("update"))
            } else {
                failed()
            },
        );
        send(&mut s, &d, failed());
        assert_eq!(s.homes.suggesting, Some(!first_ok));
    }
}

#[test]
fn first_hour_home_buttons_belong_to_the_displayed_path() {
    let mut d = data(0);
    d.select_section("advanced");
    d.complete(Read::Status, reply(TWO), 0);
    interaction::page(&d, |_, v, _, _| {
        for name in ["homes.rename.0", "homes.remove.0"] {
            let id = v.nodes.id(name).unwrap();
            assert!(
                v.tree
                    .whose(id)
                    .contains(&"C:/ExampleUser/Other".to_string())
            );
        }
    });
}
