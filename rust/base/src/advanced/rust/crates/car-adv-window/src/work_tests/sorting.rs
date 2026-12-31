use super::{behavior::view, *};
use crate::frame::LIST;
use car_platform::ui::{
    Point,
    window::{Event, Pointer, Press},
};
use car_ui::{
    access::Act,
    layout::Flow,
    list::{
        List,
        providers::{Part, Providers},
    },
};
use car_window::page::View;

fn key(f: &mut Features, v: &mut View<'_>, code: u16, back: bool) -> bool {
    let mut k = car_platform::ui::window::Key {
        code,
        down: true,
        again: false,
        held: Default::default(),
    };
    k.held.shift = back;
    f.input(&Event::Key(k), Some(LIST), v, &mut vec![])
}

#[test]
fn headings_before_rows_follow_the_visible_direction() {
    for (locale, next) in [("en", 39), ("ar", 37)] {
        show(&mut sample(), locale, |f, v| {
            v.nodes.focused = v.nodes.id(LIST);
            assert!(key(f, v, 9, true));
            assert!(key(f, v, next, false));
            for (code, keys, arrow) in [
                (32, "cbda", Some((1, false))),
                (13, "abdc", Some((1, true))),
                (32, "abcd", None),
            ] {
                assert!(key(f, v, code, false));
                check(v, keys, arrow);
                let mut p = Providers::default();
                let (nodes, focused) = p.read(v.tree, v.clock, "", v.nodes.focused, v.room.flow);
                let n = nodes.iter().find(|n| Some(n.key) == focused).unwrap();
                assert_eq!(p.target(n.key).unwrap().1, &Part::Heading(1));
                let status = match arrow {
                    Some((_, false)) => "sort.ascending",
                    Some((_, true)) => "sort.descending",
                    None => "sort.default",
                };
                assert_eq!(
                    n.said.item_status,
                    car_words::l10n::text(status, locale, &[]).unwrap()
                );
            }
            assert!(key(f, v, 36, false));
            assert_eq!(list(v).heading_focus, Some(0));
            assert!(key(f, v, 35, false));
            assert_eq!(list(v).heading_focus, Some(1));
            assert!(key(f, v, 9, false));
            assert!(!key(f, v, 9, false));
            assert!(key(f, v, 9, true));
            assert!(key(f, v, 27, false));
            assert!(!key(f, v, 27, false));
        });
    }
}

fn sample() -> Features {
    let mut f = Features::default();
    f.c.words = map(r#"{"name.a":"Zulu","name.b":"apple","name.c":"Beta","name.d":"APPLE"}"#);
    f.c.adopt(map(r#"{"done":true,"capabilities":[
        {"id":"a","state":"off"},{"id":"b","state":"shadow"},
        {"id":"c","state":"armed"},{"id":"d","state":"shadow","requires_off":["a"]}]}"#));
    f
}
fn show(f: &mut Features, locale: &'static str, run: impl FnOnce(&mut Features, &mut View<'_>)) {
    view(&Data::default(), &Advanced::default(), |v| {
        v.locale = locale;
        v.room.flow = Flow::of(locale);
        v.room.height = 240;
        f.build(v);
        v.tree.arrange(v.room, v.measure);
        f.update(v);
        run(f, v)
    })
}
fn list<'a>(v: &'a View<'_>) -> &'a List {
    v.tree.get(v.nodes.id(LIST).unwrap()).unwrap()
}
fn visible(v: &View<'_>, part: Part) -> car_platform::ui::Pixels {
    let mut p = Providers::default();
    let (nodes, _) = p.read(v.tree, v.clock, "", None, v.room.flow);
    let owner = v.nodes.id(LIST).unwrap().key();
    let n = nodes
        .iter()
        .find(|n| p.target(n.key) == Some((owner, &part)))
        .unwrap();
    assert!(n.shown.h > 0 && n.shown.w > 0);
    assert_eq!(n.shown.h, n.at.h);
    n.shown
}
fn check(v: &View<'_>, keys: &str, arrow: Option<(usize, bool)>) {
    let l = list(v);
    assert_eq!(
        l.rows().iter().map(|r| r.key.as_str()).collect::<String>(),
        keys
    );
    for (i, col) in l.columns.iter().enumerate() {
        assert_eq!(col.descending, arrow.filter(|a| a.0 == i).map(|a| a.1));
    }
}
fn press(f: &mut Features, v: &mut View<'_>, i: usize) {
    let mut out = vec![];
    f.perform(
        Message::Virtual(LIST, Act::Press, Part::Heading(i)),
        v,
        &mut out,
    );
    assert!(out.is_empty());
}
#[test]
fn original_order_until_clicked_and_again_in_a_new_window() {
    for _ in 0..2 {
        show(&mut sample(), "en", |f, v| {
            check(v, "abcd", None);
            press(f, v, 0);
            check(v, "bdca", Some((0, false)));
        });
    }
}
#[test]
fn each_heading_cycles_and_switching_starts_over() {
    show(&mut sample(), "en", |f, v| {
        for (i, first, second) in [(0, "bdca", "acbd"), (1, "cbda", "abdc")] {
            press(f, v, i);
            check(v, first, Some((i, false)));
            press(f, v, i);
            check(v, second, Some((i, true)));
            press(f, v, i);
            check(v, "abcd", None);
            press(f, v, i);
            press(f, v, i);
        }
        press(f, v, 0);
        check(v, "bdca", Some((0, false)));
        assert_eq!(list(v).selected().unwrap().key, "a");
        assert_eq!(f.c.open, "a");
    });
}
#[test]
fn rtl_pointer_and_new_language_use_the_displayed_names() {
    let mut f = sample();
    f.c.words = map(r#"{"name.a":"ت","name.b":"ب","name.c":"ا","name.d":"ث"}"#);
    show(&mut f, "ar", |f, v| {
        let rect = visible(v, Part::Heading(0));
        let at = Point::new((rect.x + rect.w / 2) as f32, (rect.y + rect.h / 2) as f32);
        let press = Press::Left;
        for p in [
            Pointer::Down {
                at,
                press,
                twice: false,
                held: Default::default(),
            },
            Pointer::Up { at, press },
        ] {
            assert!(f.input(&Event::Pointer(p), None, v, &mut vec![]));
        }
        check(v, "cbad", Some((0, false)));
    });
    f.hidden();
    f.c.words = map(r#"{"name.a":"다","name.b":"가","name.c":"라","name.d":"나"}"#);
    show(&mut f, "ko", |_, v| {
        check(v, "bdac", Some((0, false)));
        assert_eq!(list(v).selected().unwrap().key, "a");
    });
}
#[test]
fn state_refresh_reveals_the_same_id_after_insert_remove_and_toggle() {
    let mut f = sample();
    let listing = |state: &str, last: &str| {
        let others = (0..28)
            .map(|n| format!(r#",{{"id":"r{n}","state":"shadow"}}"#))
            .collect::<String>();
        map(&format!(
            r#"{{"done":true,"capabilities":[{{"id":"a","state":"{state}"}}{others},{{"id":"{last}","state":"off"}}]}}"#
        ))
    };
    f.c.adopt(listing("off", "b"));
    show(&mut f, "en", |f, v| {
        press(f, v, 1);
        assert_eq!(list(v).rows()[28].key, "a");
        assert!(list(v).first_row() > 0);
        visible(v, Part::Row("a".into()));
    });
    for (state, last, index) in [("armed", "c", 0), ("off", "d", 28)] {
        f.c.adopt(listing(state, last));
        show(&mut f, "en", |f, v| {
            let l = list(v);
            assert_eq!(l.rows()[index].key, "a");
            assert_eq!(l.selected().unwrap().key, "a");
            assert_eq!(l.first_row() == 0, index == 0);
            assert_eq!(l.columns[1].descending, Some(false));
            assert_eq!(f.c.open, "a");
            visible(v, Part::Row("a".into()));
        });
    }
}
#[test]
fn a_refresh_leaves_a_sorted_list_where_the_person_scrolled_it() {
    let mut f = sample();
    let rows = (0..28)
        .map(|n| format!(r#",{{"id":"r{n}","state":"shadow"}}"#))
        .collect::<String>();
    f.c.adopt(map(&format!(
        r#"{{"done":true,"capabilities":[{{"id":"a","state":"armed"}}{rows}]}}"#
    )));
    for column in [None, Some(0), Some(1)] {
        show(&mut f, "en", |f, v| {
            if let Some(i) = column {
                press(f, v, i);
            }
        });
        // What a turn of the wheel leaves behind (frame.rs), away from the chosen feature.
        let far = if list_first(&mut f) == 0 { 12 } else { 0 };
        f.list_top = Some(far);
        for _ in 0..2 {
            assert_eq!(list_first(&mut f), far, "{column:?}");
        }
    }
}
#[test]
fn sorted_refresh_keeps_the_feature_at_the_scroll_position() {
    let mut f = sample();
    let listing = |state: &str| {
        let rows = (0..28)
            .map(|n| format!(r#",{{"id":"r{n}","state":"off"}}"#))
            .collect::<String>();
        map(&format!(
            r#"{{"done":true,"capabilities":[{{"id":"a","state":"armed"}}{rows},{{"id":"b","state":"{state}"}}]}}"#
        ))
    };
    f.c.adopt(listing("off"));
    let mut first = String::new();
    show(&mut f, "en", |f, v| {
        press(f, v, 1);
        f.list_access(Act::ScrollTo(0.5), None, v, &mut vec![]);
        let l = list(v);
        assert!(l.first_row() > 0);
        first = l.rows()[l.first_row() as usize].key.clone();
    });
    for state in ["armed", "off", "shadow"] {
        f.c.adopt(listing(state));
        show(&mut f, "en", |_, v| {
            let l = list(v);
            assert_eq!(l.rows()[l.first_row() as usize].key, first);
            assert_eq!(l.selected().unwrap().key, "a");
        });
    }
    show(&mut f, "en", |f, v| {
        f.list_access(Act::ScrollTo(0.), None, v, &mut vec![]);
    });
    f.c.adopt(listing("off"));
    assert_eq!(list_first(&mut f), 0);
}

fn list_first(f: &mut Features) -> i32 {
    let mut first = 0;
    show(f, "en", |_, v| first = list(v).first_row());
    first
}
#[test]
fn a_language_replacement_keeps_the_choice_and_reorders_new_words() {
    let old = Advanced::default();
    let mut f = sample();
    view(&Data::default(), &old, |v| {
        f.build(v);
        press(&mut f, v, 0);
        f.perform(
            Message::Virtual(LIST, Act::Choose, Part::Row("c".into())),
            v,
            &mut vec![],
        );
    });
    let next = Advanced::default();
    assert!(next.replacement_state().is_none());
    if let Some(state) = old.replacement_state() {
        next.restore_view(&state);
    }
    let mut fresh = Features::default();
    fresh.c.words = map(r#"{"name.a":"다","name.b":"가","name.c":"라","name.d":"나"}"#);
    view(&Data::default(), &next, |v| {
        v.locale = "ko";
        fresh.build(v);
    });
    fresh.c.adopt(sample().c.list);
    view(&Data::default(), &next, |v| {
        v.locale = "ko";
        fresh.build(v);
        check(v, "bdac", Some((0, false)));
        assert_eq!(list(v).selected().unwrap().key, "c");
    });
}
#[test]
fn links_letters_and_dependencies_use_ids_in_display_order() {
    let mut f = sample();
    show(&mut f, "en", |f, v| {
        press(f, v, 0);
        v.nodes.focused = v.nodes.id(LIST);
        assert!(f.input(&Event::Text('a'), None, v, &mut vec![]));
        assert_eq!(f.c.open, "b");
    });
    f.c.requested = Some("d".into());
    f.c.open.clear();
    f.c.adopt(sample().c.list);
    show(&mut f, "en", |f, v| {
        check(v, "bdca", Some((0, false)));
        assert_eq!(list(v).selected().unwrap().key, "d");
        let arm = crate::arm::Arm::new(&f.c, "armed", false);
        assert_eq!(arm.id, "d");
        assert_eq!(arm.needs(&f.c), ["a"]);
        f.perform(
            Message::Virtual(LIST, Act::Choose, Part::Row("c".into())),
            v,
            &mut vec![],
        );
        assert_eq!(f.c.open, "c");
    });
}
