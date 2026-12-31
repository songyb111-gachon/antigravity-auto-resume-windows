//! A card over a new snapshot and a rebuild: what changed changes, the open list, the keyboard and the rest stay.
use super::{behavior::view, controls::spoken, *};
use car_ui::{access::Act, list::providers::Part, tree::NodeId};
use car_window::page::View;

const LIST: &str = "advanced.list";

fn pending(ids: &[&str]) -> Data {
    called(&ids.iter().map(|id| (*id, *id)).collect::<Vec<_>>())
}
fn called(rows: &[(&str, &str)]) -> Data {
    let rows = rows.iter().map(|(s, name)| {
        format!(
            r#"{{"interruption_id":"{s}","thread_id":"{s}","name":"{name}","code":"scheduled"}}"#
        )
    });
    data(&format!(
        r#"{{"ok":true,"status":{{}},"pending":[{}],"history":[],"week":{{}}}}"#,
        rows.collect::<Vec<_>>().join(",")
    ))
}
fn rebuilds(p: &mut dyn Page, d: &mut Data) -> bool {
    d.snapshot_revision += 1;
    send(p, d, Message::Tick)
        .iter()
        .any(|e| matches!(e, Effect::Rebuild))
}
fn combo(v: &View<'_>, k: &str) -> car_ui::combo::Shared {
    let id = v.nodes.id(k).unwrap();
    let field = v.tree.get::<crate::dropdown::Field>(id).unwrap();
    field.combo.clone()
}
fn choices(values: &str) -> Map {
    map(&format!(
        r#"{{"done":true,"generation":8,"global_hourly":4,"global_hourly_default":10,"capabilities":[{{"id":"example","options":[{{"key":"attempts","value":1,"choices":[{values}]}}]}}]}}"#
    ))
}

#[test]
fn a_drop_down_and_a_number_answer_a_screen_reader() {
    let mut f = feature("example", "unused", "{}");
    f.c.adopt(choices("1,3,5"));
    view(&Data::default(), &Advanced::default(), |v| {
        f.build(v);
        v.tree.arrange(v.room, v.measure);
        let mut ask = |f: &mut Features, m| {
            let mut out = vec![];
            f.perform(m, v, &mut out);
            (combo(v, "choice.0").borrow().is_open(), out)
        };
        let field = |act| Message::Access("choice.0", act);
        let item = |act, i| Message::Virtual("choice.0", act, Part::Choice(i));
        assert!(ask(&mut f, field(Act::Open)).0);
        assert!(!ask(&mut f, field(Act::Close)).0);
        assert!(ask(&mut f, field(Act::Press)).0);
        let (open, out) = ask(&mut f, item(Act::Choose, 1));
        assert!(open && calls(out).is_empty());
        let (open, out) = ask(&mut f, item(Act::Press, 2));
        assert!(!open);
        assert_eq!(int(&map(&calls(out)[0].1), "value"), 5);
        ask(&mut f, Message::Access("hourly", Act::Write("7".into())));
        assert_eq!(f.fields.hourly.unwrap().0, 7);
        ask(&mut f, Message::Access("hourly", Act::Write("x".into())));
        assert_eq!(f.fields.hourly.unwrap().0, 7);
    });
}
#[test]
fn chats_conversation_can_be_chosen_by_a_screen_reader() {
    let mut p = chat();
    let plug = Advanced::default();
    {
        let mut s = plug.lists.shared.borrow_mut();
        s.c.list = p.warm.c.list.clone();
        s.names = vec![("a".into(), "A".into()), ("b".into(), "B".into())];
    }
    p.thread = Some("a".into());
    let mut d = Data::default();
    d.page = "chat".into();
    view(&d, &plug, |v| {
        p.build(v);
        v.tree.arrange(v.room, v.measure);
        let mut out = vec![];
        let k = "chat.conversation";
        p.perform(Message::Access(k, Act::Open), v, &mut out);
        p.perform(
            Message::Virtual(k, Act::Press, Part::Choice(1)),
            v,
            &mut out,
        );
        assert_eq!(p.thread.as_deref(), Some("b"));
        assert_eq!(calls(out)[0].0, "advanced-chat-read");
    });
}
#[test]
fn only_what_a_card_shows_of_the_snapshot_builds_it_again() {
    for (cap, cmd, raw) in [
        ("keep_going", "advanced-keep-going", "{}"),
        ("reset_message", "advanced-resets", "{}"),
        ("reset_credit", "advanced-resets", "{}"),
        ("send_now", "unused", "{}"),
        (
            "power_after_tasks",
            "advanced-power-tasks",
            r#"{"running":[{"thread_id":"a"}]}"#,
        ),
        ("usage_pause", "unused", "{}"),
    ] {
        let mut f = feature(cap, cmd, raw);
        let plug = Advanced::default();
        let mut d = pending(&["a"]);
        plug.snapshot(d.snapshot.as_ref());
        view(&d, &plug, |v| f.build(v));
        assert!(!rebuilds(&mut f, &mut d), "{cap}: the same again");
        let revision = d.snapshot_revision;
        d = pending(&["a", "b"]);
        d.snapshot_revision = revision;
        plug.snapshot(d.snapshot.as_ref());
        assert_eq!(rebuilds(&mut f, &mut d), cap != "usage_pause", "{cap}");
    }
}
#[test]
fn chat_offers_a_conversation_the_next_snapshot_brings() {
    let mut p = chat();
    let plug = Advanced::default();
    plug.lists.shared.borrow_mut().c.list = p.warm.c.list.clone();
    let mut d = Data::default();
    d.page = "chat".into();
    view(&d, &plug, |v| p.build(v));
    assert!(!rebuilds(&mut p, &mut d));
    let names = vec![("a".into(), "A".into())];
    plug.lists.shared.borrow_mut().names = names;
    assert!(rebuilds(&mut p, &mut d));
}
#[test]
fn an_open_list_stays_open_over_a_rebuild() {
    let d = Data::default();
    for (next, marked) in [("1,3,5", 1), ("1,2,3,5", 2)] {
        let mut f = feature("example", "unused", "{}");
        f.c.adopt(choices("1,3,5"));
        view(&d, &Advanced::default(), |v| {
            f.build(v);
            v.tree.arrange(v.room, v.measure);
            for code in [115, 40] {
                let e = car_platform::ui::window::Event::Key(key(code));
                f.field_input(&e, Some("choice.0"), v, &mut vec![]);
            }
            assert_eq!(combo(v, "choice.0").borrow().highlight(), 1);
        });
        f.c.adopt(choices(next));
        view(&d, &Advanced::default(), |v| {
            f.build(v);
            f.update(v);
            v.tree.arrange(v.room, v.measure);
            f.update(v);
            let list = combo(v, "choice.0");
            assert!(list.borrow().is_open() && list.borrow().position().is_some());
            assert_eq!(list.borrow().highlight(), marked, "{next}");
            assert_eq!(f.fields.layer.open(), v.nodes.id("choice.0"));
            // It takes the keys as before.
            let mut out = vec![];
            let enter = car_platform::ui::window::Event::Key(key(13));
            f.field_input(&enter, None, v, &mut out);
            assert_eq!(int(&map(&calls(out)[0].1), "value"), 3);
        });
        f.hidden();
        view(&d, &Advanced::default(), |v| {
            f.build(v);
            assert!(!combo(v, "choice.0").borrow().is_open());
        });
    }
}
#[test]
fn the_keyboard_stays_with_its_row_and_goes_to_the_list_with_it() {
    let mut f = feature("send_now", "unused", "{}");
    let plug = Advanced::default();
    let stop = |v: &View<'_>, k: &str| v.nodes.id(k).filter(|id| v.nodes.stops.contains(id));
    // As the host does: nothing has the keyboard while it is built, then the page's tab.
    let tab = NodeId::of(car_ui::access::Key(u64::MAX >> 1));
    let mut turn = |ids: &[&str], check: &mut dyn FnMut(&mut Features, &mut View<'_>)| {
        view(&pending(ids), &plug, |v| {
            f.build(v);
            f.update(v);
            v.nodes.focused = Some(tab);
            f.update(v);
            check(&mut f, v)
        })
    };
    turn(&["a", "b"], &mut |f, v| {
        assert_eq!(v.nodes.focused, Some(tab));
        v.nodes.focused = stop(v, "send.now.1");
        assert!(v.nodes.focused.is_some());
        f.update(v);
    });
    turn(&["b", "c"], &mut |f, v| {
        assert_eq!(f.c.target("send.now.1").as_deref(), Some("b"));
        assert_eq!(f.c.target("send.now.2").as_deref(), Some("c"));
        assert_eq!(f.c.target("send.now.0"), None);
        assert_eq!(
            v.nodes.focused,
            Some(tab),
            "its button is there: the host puts it back"
        );
        v.nodes.focused = stop(v, "send.now.1");
        f.update(v);
    });
    turn(&["c"], &mut |_, v| {
        assert_eq!(v.nodes.focused, v.nodes.id(LIST));
    });
}
#[test]
fn the_countdown_to_read_usage_is_said_without_a_rebuild() {
    let mut f = feature(
        "account_switch",
        "advanced-accounts",
        r#"{"store":"usable","read_next_at":1060,"profiles":[{"id":"a","state":"ready"}]}"#,
    );
    let mut d = Data::default();
    let mut said = |now: f64| {
        d.now = now;
        let out = send(&mut f, &d, Message::Tick);
        assert!(out.iter().all(|e| !matches!(e, Effect::Rebuild)));
        let mut name = String::new();
        view(&d, &Advanced::default(), |v| {
            f.build(v);
            f.update(v);
            name = spoken(v, "accounts.read")
        });
        name
    };
    let words = catalog();
    assert_ne!(said(1000.), words.w("accounts.read"));
    assert_eq!(said(1061.), words.w("accounts.read"));
}
/// The only button of its kind, and another row's now: what a reader holds is still the first row's.
#[test]
fn a_kept_button_never_goes_on_to_another_row() {
    let mut f = feature("send_now", "unused", "{}");
    let mut readers = car_ui::list::providers::Providers::default();
    let mut told = |f: &mut Features, id: &str, name: &str| {
        let mut found = vec![];
        view(&called(&[(id, name)]), &Advanced::default(), |v| {
            f.build(v);
            v.tree.arrange(v.room, v.measure);
            readers.page = Some((v.host, "advanced".into()));
            let (nodes, _) = readers.read(v.tree, v.clock, "", None, v.room.flow);
            let send = catalog().w("send_now.button");
            for n in nodes.iter().filter(|n| n.said.name.starts_with(&send)) {
                found.push((n.key, n.said.name.to_string()))
            }
        });
        assert_eq!(found.len(), 1);
        found.remove(0)
    };
    let a = told(&mut f, "a", "a");
    assert!(a.1.ends_with(" a"));
    assert_eq!(
        told(&mut f, "a", "a"),
        a,
        "made anew, it is the same button"
    );
    let b = told(&mut f, "b", "b");
    assert!(b.1.ends_with(" b"));
    assert_ne!(a.0, b.0);
    // And where the other conversation is called the same.
    let c = told(&mut f, "c", "b");
    assert_eq!(c.1, b.1);
    assert_ne!(c.0, b.0);
}
#[test]
fn tab_takes_the_row_and_ctrl_tab_leaves_it() {
    for (control, shift, taken) in [(false, false, 1), (false, true, 1), (true, false, 0)] {
        let mut f = feature("example", "unused", "{}");
        f.c.adopt(choices("1,3,5"));
        view(&Data::default(), &Advanced::default(), |v| {
            f.build(v);
            v.tree.arrange(v.room, v.measure);
            v.nodes.focused = v.nodes.id("choice.0");
            let mut out = vec![];
            for code in [115, 40, 9] {
                let mut k = key(code);
                k.held.control = control && code == 9;
                k.held.shift = shift && code == 9;
                let e = car_platform::ui::window::Event::Key(k);
                let used = f.input(&e, Some("choice.0"), v, &mut out);
                assert_eq!(used, code != 9, "the window moves on");
            }
            assert_eq!(calls(out).len(), taken);
        });
    }
}
