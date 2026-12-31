//! Exercise the page contract without opening a window, a picker or a clipboard.
use super::*;
use crate::{
    page::{Nodes, measure},
    plug::NoPlug,
};
use car_platform::ui::{
    Drawing,
    text::{Reading, Typesetter},
    window::Key as Stroke,
};
use car_ui::{
    audit,
    clock::Motion,
    layout::Flow,
    paint::Skin,
    render_job::{Answers, Json, Misses, window::Frame},
    theme::{Appearance, Design, Theme},
    tree::{Room, Tree},
};
use tests::{case, data};
pub(super) fn key(code: u16, down: bool) -> Event {
    Event::Key(Stroke {
        code,
        down,
        again: false,
        held: Default::default(),
    })
}
pub(super) fn page(d: &Data, run: impl FnOnce(&mut Settings, &mut View<'_>, &Skin, &Typesetter)) {
    localized(d, "en", run)
}
fn localized(
    d: &Data,
    locale: &str,
    run: impl FnOnce(&mut Settings, &mut View<'_>, &Skin, &Typesetter),
) {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, locale, Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let clock = Clock::new(Motion::Nothing);
    let room = Room {
        width: 967,
        height: 340,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let m = measure(&setter, room);
    let mut tree = Tree::new(Style::default(), None);
    let host = tree.root();
    let mut nodes = Nodes::default();
    let mut v = View {
        tree: &mut tree,
        host,
        nodes: &mut nodes,
        data: d,
        locale,
        clock: &clock,
        theme: skin.theme(),
        room,
        measure: m,
        plug: &NoPlug,
    };
    let mut s = Settings::default();
    s.build(&mut v);
    s.update(&mut v);
    v.tree.arrange(room, m);
    s.receive(Message::Shown, d, &mut vec![]);
    run(&mut s, &mut v, &skin, &setter)
}
#[path = "power_off_tests.rs"]
mod power_off_tests;
#[test]
fn section_keys_pointer_capture_and_fresh_scroll() {
    let d = data(0);
    let mut next = data(0);
    next.section = "recovery".into();
    page(&d, |s, v, _, _| {
        let scroll = v.nodes.scroll.unwrap();
        v.tree.scroll(scroll, |p| p.jump(400));
        assert_eq!(v.tree.page(scroll).unwrap().target(), 400);
        let mut out = vec![];
        assert!(s.input(&key(40, true), Some(NAV[0]), v, &mut out));
        assert!(matches!(
            out.as_slice(),
            [
                Effect::Section("recovery"),
                Effect::Focus("section.recovery")
            ]
        ));
        let mut view = View {
            tree: &mut *v.tree,
            nodes: &mut *v.nodes,
            data: &next,
            ..*v
        };
        s.update(&mut view);
        let v = &mut view;
        v.tree.arrange(v.room, v.measure);
        assert_eq!(v.tree.page(scroll).unwrap().target(), 0);
        assert!(v.nodes.id(power::SWITCH).is_none());
        let k = "setting.recover_usage_limit";
        let id = v.nodes.id(k).unwrap();
        let at = v.tree.rect(id).centre();
        let before = s.model.on("recover_usage_limit");
        out.clear();
        s.input(
            &Event::Pointer(Pointer::Down {
                at,
                press: Press::Left,
                twice: false,
                held: Default::default(),
            }),
            Some(k),
            v,
            &mut out,
        );
        assert!(matches!(
            out.as_slice(),
            [Effect::Focus(_), Effect::Capture(true)]
        ));
        s.input(
            &Event::Pointer(Pointer::Up {
                at,
                press: Press::Left,
            }),
            None,
            v,
            &mut out,
        );
        assert!(matches!(out.last(), Some(Effect::Capture(false))));
        assert_ne!(before, s.model.on("recover_usage_limit"));
        assert!(s.dirty());
        s.receive(Message::Access(k, Act::Toggle), &next, &mut out);
        assert!(!s.dirty());
        assert!(v.nodes.stops.iter().all(|&id| v.tree.holds(id)));
    })
}
#[test]
fn preview_replaces_only_its_words_and_the_audit_notices_a_clipped_line() {
    let mut d = data(0);
    d.section = "continuation".into();
    let m = d.settings.as_mut().unwrap();
    m.insert("continuation_style".into(), "custom".into());
    m.insert("custom_message_mode".into(), "per_reason".into());
    let mut later = data(0);
    later.section = d.section.clone();
    later.complete(Read::Preview(0), case("preview-continuation", 2), 0);
    page(&d, |s, v, skin, _| {
        let id = v.nodes.id(LOCAL).unwrap();
        v.nodes.focused = Some(id);
        s.update(v);
        let mut out = vec![];
        assert!(s.input(&Event::Text('한'), Some(LOCAL), v, &mut out));
        assert!(matches!(out.as_slice(), [Effect::Preview(_)]));
        let mut next = View {
            tree: &mut *v.tree,
            nodes: &mut *v.nodes,
            data: &later,
            ..*v
        };
        s.update(&mut next);
        let v = &mut next;
        v.tree.arrange(v.room, v.measure);
        assert_eq!(v.nodes.id(LOCAL), Some(id));
        assert_eq!(v.tree.get::<Editor>(id).unwrap().value(), "한");
        let refusal = v.nodes.id("preview.refusal").unwrap();
        assert!(!v.tree.get::<Label>(refusal).unwrap().name().is_empty());
        let audit =
            |v: &View<'_>| audit::audit("continuation", v.tree, skin, v.measure, v.room.flow);
        assert!(audit(v).is_empty());
        let quote = v.nodes.id("preview.text").unwrap();
        v.tree
            .change::<Label>(quote, |l| l.set_text(&"clipped quote\n".repeat(80)));
        assert!(
            audit(v)
                .iter()
                .any(|line| line.contains("clipped quote") && line.contains("high, has"))
        );
        out.clear();
        s.receive(Message::Press("clear.reason"), v.data, &mut out);
        assert!(matches!(
            out.as_slice(),
            [Effect::Preview(_), Effect::Focus(LOCAL)]
        ));
        assert_eq!(s.model.values["custom_message_usage_limit"], Value::Null);
    })
}
#[test]
fn keyboard_opens_chooses_and_cancels_and_render_restores_the_unsaved_choice() {
    let mut d = data(0);
    d.section = "appearance".into();
    page(&d, |s, v, _, _| {
        let k = "setting.theme";
        let id = v.nodes.id(k).unwrap();
        v.nodes.focused = Some(id);
        s.update(v);
        let initial = s.model.get("theme").to_owned();
        let mut out = vec![];
        for code in [115, 40, 27] {
            s.input(&key(code, true), Some(k), v, &mut out);
            if code == 115 {
                assert_eq!(s.rows.layer.open(), Some(id))
            }
        }
        assert_eq!(s.rows.layer.open(), None);
        assert_eq!(s.model.get("theme"), initial);
        for code in [115, 40, 13] {
            s.input(&key(code, true), Some(k), v, &mut out);
        }
        assert_ne!(s.model.get("theme"), initial);
        let chosen = s.model.get("theme").to_owned();
        assert!(s.dirty() && out.is_empty());
        let misses = Misses::default();
        let a = Answers::read(&Json::Null, &misses);
        let mut notes = vec![];
        let mut f: Json = r#"{"droplist":{"field":"theme","hover":"dark","appear_ms":70}}"#
            .parse()
            .unwrap();
        s.render(Frame(&f), v, &a, &mut notes);
        assert_eq!(s.rows.layer.open(), Some(id));
        let alpha = s.rows.layer.pinned().unwrap().0;
        assert!(alpha > 0 && alpha < 255);
        f["droplist"]["close_ms"] = 0.into();
        f["combo"]["theme"] = initial.clone().into();
        s.render(Frame(&f), v, &a, &mut notes);
        assert!(s.rows.layer.open().is_none());
        assert_eq!(s.rows.layer.pinned().unwrap().0, alpha);
        f["droplist"]["close_ms"] = 80.into();
        s.render(Frame(&f), v, &a, &mut notes);
        assert_eq!(s.rows.layer.pinned().unwrap().0, 0);
        assert_eq!(s.model.get("theme"), initial);
        s.render(Frame(&Json::Null), v, &a, &mut notes);
        assert_eq!(s.model.get("theme"), chosen);
        assert!(misses.all().is_empty() && notes.is_empty())
    })
}
#[test]
fn alias_and_weekday_dialog_edit_through_their_real_controls() {
    page(&data(0), |s, v, skin, setter| {
        let build = |effect| {
            let Effect::Ask(_, Ask::Dialog(make)) = effect else {
                panic!()
            };
            make(setter, v.measure, v.room, skin).unwrap()
        };
        let w = words(v);
        let mut d = build(dialogs::alias(&w, String::new()));
        s.homes.alias = Some(("D:/ExampleUser/Other".into(), String::new()));
        s.dialog_input("homes.alias", &mut d, None, v.clock);
        assert!(d.accept.is_none());
        for c in "Home".chars() {
            s.dialog_input("homes.alias", &mut d, Some(&Event::Text(c)), v.clock)
        }
        assert_eq!(s.homes.alias.as_ref().unwrap().1, "Home");
        assert!(d.accept.is_some());
        let own =
            own::Own::new(&s.model, &w, "setting.quiet_hours_days", "quiet_hours_days").unwrap();
        let mut d = build(dialogs::own(&w, &own));
        let before = own.input.compose();
        s.own = Some(own);
        s.routing = dialogs::Routing::default();
        for down in [true, false] {
            s.dialog_input("own", &mut d, Some(&key(32, down)), v.clock)
        }
        assert_ne!(s.own.as_ref().unwrap().input.compose(), before);
    })
}

#[test]
fn power_is_last_spoken_by_title_and_status_never_arms_it() {
    use car_ui::access::{Checked, Ready};
    let mut d = data(0);
    d.results.remove(&Read::Power);
    for index in [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)] {
        if let Some(i) = index {
            d.complete(Read::Power, case("power-action", i), 0)
        }
        page(&d, |s, v, _, _| {
            let card = v.nodes.id("power.title").unwrap();
            let notices = v.nodes.id("group.notifications").unwrap();
            assert!(v.tree.rect(card).y >= v.tree.rect(notices).end_y());
            let id = v.nodes.id(power::SWITCH).unwrap();
            let said = v.tree.get::<power::PowerSwitch>(id).unwrap().said();
            assert_eq!(said.name, v.word("power.title"));
            let armed = matches!(index, Some(4 | 5));
            let ready = matches!(index, Some(0 | 1 | 4 | 5));
            assert_eq!(said.checked == Some(Checked::On), armed);
            assert_eq!(said.ready == Ready::Yes, ready);
            assert_eq!(v.nodes.stops.contains(&id), ready);
            if !armed {
                assert_eq!(said.help, v.word("power.state.off"))
            }
            if index == Some(5) {
                assert_eq!(said.help, v.word("power.state.tasks.sleep"))
            }
            let options = &s.rows.combos[power::FIELDS[0]];
            if index == Some(1) {
                assert_eq!(options, &["sleep", "shut_down"])
            }
            if index == Some(2) {
                assert!(options.is_empty())
            }
            for &k in &power::FIELDS {
                assert!(!s.rows.names.contains_key(k));
                assert_eq!(
                    v.nodes.stops.contains(&v.nodes.id(k).unwrap()),
                    ready && !armed
                );
            }
            let mut out = vec![];
            s.receive(Message::Tick, &d, &mut out);
            assert!(out.is_empty() && !s.dirty());
        })
    }
}
#[test]
fn schema_fields_their_help_and_their_policy_stay_with_their_section() {
    use std::collections::HashSet;
    for policy in [0, 1] {
        let mut d = data(policy);
        let m = d.settings.as_mut().unwrap();
        m.insert("continuation_style".into(), "custom".into());
        m.insert("custom_message_mode".into(), "per_reason".into());
        let mut all = HashSet::new();
        for section in SECTIONS {
            d.section = section.into();
            page(&d, |s, v, _, _| {
                let mut labels = HashSet::new();
                v.tree.walk(|seen| {
                    if let Some(label) = v.tree.get::<Label>(seen.id) {
                        labels.insert(label.name().to_owned());
                    }
                });
                for (key, n) in &s.rows.names {
                    assert!(all.insert(n.clone()), "duplicate {n}");
                    if let Some(help) = v.data.lookup("en", &format!("help.{n}")) {
                        assert!(labels.contains(&help), "missing {n} help")
                    }
                    let f = s.model.field(n).unwrap();
                    if held(f) {
                        assert!(labels.contains(&v.word("settings.managed")));
                        if let Some(id) = v.nodes.id(key) {
                            assert!(!v.nodes.stops.contains(&id))
                        }
                    }
                    if object(f, "custom").is_some() {
                        assert_eq!(s.rows.combos[key].last().unwrap(), own::CUSTOM)
                    }
                }
                if section == "continuation" {
                    assert_eq!(s.rows.styles.len(), 4);
                    for k in [GLOBAL, LOCAL, continuation::REASON, continuation::PREVIEW] {
                        assert!(v.nodes.id(k).is_some())
                    }
                }
            })
        }
        let m = Model::load(d.schema.as_ref().unwrap(), d.settings.as_ref().unwrap());
        for (n, _) in m.fields() {
            if n != "continuation_style" && !n.starts_with("custom_message") {
                assert!(all.contains(n), "no editor for {n}");
            }
        }
        let w = Words {
            locale: "en",
            data: &d,
        };
        assert_ne!(
            m.label(&w, "theme", "system"),
            m.label(&w, "panel_theme", "system")
        );
    }
}
#[test]
fn a_render_job_gets_the_recorded_preview_and_does_not_send_an_edit() {
    let mut d = data(0);
    d.section = "continuation".into();
    page(&d, |s, v, _, _| {
        let mut answer = Json::Null;
        answer["command"] = "preview-continuation".into();
        let payload = s.continuation.as_ref().unwrap().payload(&s.model).unwrap();
        answer["argument"] = payload.into();
        answer["reply"] = encode(&Value::Object(
            ok(&case("preview-continuation", 0)).unwrap().clone(),
        ))
        .parse()
        .unwrap();
        let expected = answer["reply"]["result"]["text"]
            .as_str()
            .unwrap()
            .to_owned();
        let misses = Misses::default();
        let a = Answers::read(&Json::Array(vec![answer]), &misses);
        let mut notes = vec![];
        s.render(Frame(&Json::Null), v, &a, &mut notes);
        let id = v.nodes.id("preview.text").unwrap();
        assert_eq!(v.tree.get::<Label>(id).unwrap().name(), expected);
        assert!(!s.dirty() && notes.is_empty() && misses.all().is_empty())
    })
}

#[test]
fn short_window_scrolls_the_five_full_size_tabs_independently() {
    page(&data(0), |s, v, _, _| {
        let nav = v.nodes.id("settings.sections").unwrap();
        let page = v.nodes.scroll.unwrap();
        let last = v.nodes.id(NAV[4]).unwrap();
        assert!(v.tree.track(nav).is_none());
        let x = v.tree.pixels(v.nodes.id("group.windows").unwrap()).x;
        assert_eq!(x, 14 + 244 + 16);
        v.room.height = 160;
        v.tree.arrange(v.room, v.measure);
        assert!(v.tree.track(nav).is_some());
        assert_eq!(v.tree.pixels(last).h, 40);
        assert_eq!(v.tree.pixels(last).w, 230);
        let wheel = Event::Pointer(Pointer::Wheel {
            at: v.tree.rect(nav).centre(),
            notches: -1.,
            across: false,
            held: Default::default(),
        });
        assert!(s.input(&wheel, None, v, &mut vec![]));
        v.tree.settle(v.clock);
        assert_eq!(v.tree.page(page).unwrap().target(), 0);
        assert_eq!(v.tree.page(nav).unwrap().target(), 2 + 208 - 160);
        assert!(v.tree.rect(last).end_y() <= v.tree.rect(nav).end_y());
        assert_eq!(v.tree.pixels(v.nodes.id("group.windows").unwrap()).x, x);
    })
}

#[test]
fn mend_clear_recovers_after_entering_during_save() {
    let mut d = data(0);
    d.section = "continuation".into();
    d.settings
        .as_mut()
        .unwrap()
        .insert("continuation_style".into(), "custom".into());
    d.busy.change(false, true);
    let mut idle = data(0);
    idle.section = d.section.clone();
    page(&d, |s, v, _, _| {
        let mut next = View {
            tree: &mut *v.tree,
            nodes: &mut *v.nodes,
            data: &idle,
            ..*v
        };
        s.update(&mut next);
        let id = next.nodes.id("clear.global").unwrap();
        assert_eq!(
            next.tree
                .get::<car_ui::chrome::Spoken<car_ui::controls::button::Button>>(id)
                .unwrap()
                .said()
                .ready,
            car_ui::access::Ready::Yes
        );
    })
}
#[test]
fn mend_every_notice_kind_has_a_switch() {
    let mut d = data(0);
    let schema = d.schema.as_mut().unwrap();
    let f = schema
        .iter_mut()
        .find(|v| map(v).and_then(|f| text(f, "name")) == Some("notices_stay"))
        .unwrap();
    let Value::Object(f) = f else { panic!() };
    f.insert(
        "kinds".into(),
        Value::Array((0..47).map(|i| Value::from(format!("kind{i}"))).collect()),
    );
    page(&d, |s, v, _, _| {
        let mut names = vec![];
        v.tree.walk(|n| {
            if let Some(c) = n.widget
                && c.name().starts_with("kind")
            {
                names.push(c.name().to_owned())
            }
        });
        assert_eq!(names.len(), 47);
        let id = *s
            .rows
            .stays
            .iter()
            .find(|(_, k)| k.as_str() == "kind46")
            .unwrap()
            .0;
        let k = v.nodes.aim(id).unwrap();
        s.perform(Message::Access(k, Act::Toggle), v, &mut vec![]);
        assert!(list(&s.model.values, "notices_stay").contains(&"kind46"));
        s.route(&key(32, true), Some(k), v, &mut vec![]);
        s.route(&key(32, false), Some(k), v, &mut vec![]);
        assert!(!list(&s.model.values, "notices_stay").contains(&"kind46"));
    });
}

#[test]
fn cards_made_again_keep_the_caret_in_their_number() {
    use car_ui::controls::number::Number;
    let mut d = data(0);
    d.section = "advanced".into();
    page(&d, |s, v, _, _| {
        let ids = |v: &View<'_>| -> Vec<Id> {
            let all = v.nodes.named.iter().map(|&(_, id)| id);
            all.filter(|&id| v.tree.get::<Number>(id).is_some())
                .collect()
        };
        let first = ids(v)[0];
        let key = v.nodes.key(first).unwrap();
        v.tree.change::<Number>(first, |n| {
            n.editor().select(1, 1);
            None
        });
        s.rebuild = true;
        s.update(v);
        let next = v.nodes.id(key).unwrap();
        assert_ne!(first, next);
        v.tree.change::<Number>(next, |n| {
            assert_eq!(n.editor().selection().caret, 1);
            None
        });
    })
}
#[test]
fn a_value_of_ones_own_is_asked_for_beside_an_action_and_can_be_left_meanwhile() {
    use super::tests::{data, sent, settings};
    let mut d = data(0);
    d.busy.change(false, true);
    let mut s = settings(&d);
    let own = |s: &Settings, name: &str| {
        let w = Words {
            locale: "en",
            data: &d,
        };
        own::Own::new(&s.model, &w, "setting.stall_after", name).unwrap()
    };
    let before = s.model.get("stall_after").to_owned();
    s.own = Some(own(&s, "stall_after"));
    let mut out = vec![];
    s.check_own(true, &mut out);
    let Some(Effect::Call("check-setting", _, work)) = out.pop() else {
        panic!("asked at once, whatever else is in flight")
    };
    assert!(work == Work::Beside);
    // Closed while the bridge looks at it, and another opened and answered: the first answer is not the second's.
    s.receive(
        Message::Answered("own", ResultOf::Dialog(Outcome::Cancel, None)),
        &d,
        &mut out,
    );
    assert!(s.own.is_none());
    s.own = Some(own(&s, "retry_wait_2"));
    s.check_own(true, &mut out);
    let check = |out: &[Effect]| {
        out.iter()
            .any(|e| matches!(e, Effect::Call("check-setting", ..)))
    };
    assert!(!check(&out), "one at a time on the bridge");
    let answer = || crate::data::tests::golden("check-setting");
    s.receive(Message::Reply("check-setting", answer()), &d, &mut out);
    assert!(s.own.is_some() && s.model.get("stall_after") == before);
    s.check_own(false, &mut out);
    assert!(sent(&out, "check-setting").contains("retry_wait_2"));
    s.receive(Message::Reply("check-setting", answer()), &d, &mut out);
    assert!(s.own.is_none());
}

#[test]
fn first_hour_restore_ignores_accessible_writes() {
    let mut d = data(0);
    d.select_section("continuation");
    d.settings
        .as_mut()
        .unwrap()
        .insert("continuation_style".into(), "custom".into());
    page(&d, |s, v, _, _| {
        let id = v.nodes.id(GLOBAL).unwrap();
        let before = v.tree.get::<Editor>(id).unwrap().value().to_owned();
        s.restoring = true;
        s.perform(
            Message::Access(GLOBAL, Act::Write("lost".into())),
            v,
            &mut vec![],
        );
        assert_eq!(v.tree.get::<Editor>(id).unwrap().value(), before);
    });
}
