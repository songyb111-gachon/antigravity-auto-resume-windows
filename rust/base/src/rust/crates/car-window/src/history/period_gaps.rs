//! What tests/test_history_range.py held of the C# window's Custom period (ledger LED4, the history_range rows).
use super::super::tests::record;
use super::super::{FILTERS, History};
use super::*;
use crate::{
    actions::tests::*,
    data::Data,
    page::{Book, DialogAction},
};
use car_platform::ui::window;
use car_surface::wire::Part;
use car_ui::{access::Act, combo::Event as Pick};

fn open(
    w: &Words<'_>,
    f: &Filter,
    setter: &car_platform::ui::text::Typesetter,
    layout: &crate::header::Layout<'_>,
    skin: &car_ui::paint::Skin,
) -> (State, Dialog) {
    let (state, Effect::Ask(_, Ask::Dialog(make))) = ask(w, f) else {
        panic!()
    };
    let dialog = make(setter, layout.measure, layout.room, skin).unwrap();
    (state, dialog)
}
/// What a person reads in the dialog: its title, the two lines, the two buttons; the four inputs' names; the units.
fn words(p: &Editor, q: &Dialog) -> (Vec<String>, Vec<String>, Vec<String>) {
    let choice = |i: usize| q.tree.get::<Choice>(p.cards[i].1).unwrap().name();
    let button = |id: Option<NodeId>| q.tree.get::<AnswerButton>(id.unwrap()).unwrap().name();
    let said = [
        q.name(),
        choice(0),
        choice(1),
        button(q.accept),
        button(q.cancel),
    ];
    let names = [
        q.tree.get::<Spin>(p.number).unwrap().name().to_owned(),
        p.fields.combo(0).name().to_owned(),
        p.fields.combo(1).name().to_owned(),
        p.fields.combo(2).name().to_owned(),
    ];
    let units = p.fields.combo(0).items().to_vec();
    (said.map(str::to_owned).to_vec(), names.to_vec(), units)
}
fn lines(p: &Editor) -> [bool; 2] {
    [0, 1].map(|i| p.group.chosen() == Some(i))
}
/// English, or one language: the matrix's first layout of it.
fn spoken(
    locale: &str,
    mut run: impl FnMut(
        &crate::header::Layout<'_>,
        &car_platform::ui::text::Typesetter,
        &car_ui::paint::Skin,
    ),
) {
    let mut done = false;
    matrix(true, |layout, setter, skin| {
        if layout.locale == locale && !done {
            done = true;
            run(layout, setter, skin)
        }
    });
    assert!(done)
}

#[test]
fn the_dialog_says_its_words_names_every_input_and_keeps_the_number_in_range() {
    matrix(false, |layout, setter, skin| {
        let d = data("history");
        let w = Words {
            locale: "en",
            data: &d,
        };
        let (state, mut q) = open(&w, &Filter::default(), setter, layout, skin);
        let mut editor = state.borrow_mut();
        let p = editor.as_mut().unwrap();
        let (said, names, units) = words(p, &q);
        assert_eq!(
            said,
            ["Custom period", "Last", "Date range", "Apply", "Cancel"]
        );
        assert_eq!(names, ["How many", "Unit", "First day", "Last day"]);
        assert_eq!(units, ["hours", "days"]);
        for (asked, kept) in [(5000., 999), (0., 1), (999., 999)] {
            let number = p.number;
            assert!(p.access_on(
                &mut q,
                &DialogAction {
                    id: number,
                    act: Act::Set(asked),
                    part: None
                }
            ));
            assert!(matches!(p.valid(), Some(Period::Last { count, .. }) if count == kept));
            assert_eq!(q.tree.get::<Spin>(number).unwrap().0.now(), kept);
        }
        let number = p.number;
        let act = Act::Write("7".into());
        let part = None;
        let id = number;
        assert!(p.access_on(&mut q, &DialogAction { id, act, part }));
        assert!(matches!(p.valid(), Some(Period::Last { count: 7, .. })));
        // What is typed into the box is held to the same range.
        q.tree.change::<Spin>(p.number, |Spin(n)| n.set(5000));
        assert_eq!(q.tree.get::<Spin>(p.number).unwrap().0.now(), 999);
        q.tree.change::<Spin>(p.number, |Spin(n)| n.set(-3));
        assert_eq!(q.tree.get::<Spin>(p.number).unwrap().0.now(), 1);
    })
}

#[test]
fn using_an_input_chooses_its_line_and_tab_does_not() {
    matrix(false, |layout, setter, skin| {
        let d = data("history");
        let w = Words {
            locale: "en",
            data: &d,
        };
        let (state, mut q) = open(&w, &Filter::default(), setter, layout, skin);
        let mut editor = state.borrow_mut();
        let p = editor.as_mut().unwrap();
        let clock = p.clock.clone();
        assert_eq!(lines(p), [true, false]);
        // The keyboard passing over a first day chooses nothing; opening its list does.
        q.focus(&clock, p.fields.id(1), By::Keyboard);
        p.route_on(&mut q, None, None);
        assert_eq!(lines(p), [true, false]);
        let key = |code| {
            Event::Key(window::Key {
                code,
                held: Default::default(),
                down: true,
                again: false,
            })
        };
        p.route_on(&mut q, Some(&key(115)), None);
        assert_eq!(lines(p), [false, true]);
        p.route_on(&mut q, Some(&key(115)), None);
        // An arrow on the number goes back to the Last line.
        q.focus(&clock, p.number, By::Keyboard);
        p.route_on(&mut q, None, None);
        assert_eq!(lines(p), [false, true]);
        p.route_on(&mut q, Some(&key(38)), None);
        assert_eq!(lines(p), [true, false]);
        assert!(matches!(p.valid(), Some(Period::Last { count: 4, .. })));
        // So does a click in the number, from the other line.
        p.choose(&mut q, 1);
        let r = q.tree.pixels(p.number);
        let at = car_platform::ui::Point::new(
            r.x as f32 + r.w as f32 / 3.,
            r.y as f32 + r.h as f32 / 2.,
        );
        p.route_on(
            &mut q,
            Some(&Event::Pointer(Pointer::Down {
                at,
                press: Press::Left,
                twice: false,
                held: Default::default(),
            })),
            None,
        );
        assert_eq!(lines(p), [true, false]);
        // And a screen reader's act on a day's drop-down or the unit.
        for (field, line) in [(2, [false, true]), (0, [true, false])] {
            let id = p.fields.id(field);
            p.access_on(
                &mut q,
                &DialogAction {
                    id,
                    act: Act::Open,
                    part: None,
                },
            );
            assert_eq!(lines(p), line, "{field}");
        }
    })
}

/// History with a recovery a minute, an hour, two days and ten days old.
fn four() -> Data {
    let mut d = data("history");
    let now = d.now as i64;
    d.snapshot.as_mut().unwrap().history = Part::Got(Vec::from(
        [("e", 60), ("a", 3000), ("c", 172800), ("b", 864000)]
            .map(|(key, age)| record(key, now - age, false).0),
    ));
    d
}

#[test]
fn a_period_filters_is_said_in_words_and_custom_again_opens_on_it() {
    matrix(false, |layout, setter, skin| {
        let d = four();
        let mut h = History::default();
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        let mut v = view(&mut s, &d, layout);
        let host = v.tree.add(v.host, table::column(), None).unwrap();
        v.host = host;
        let mut nodes = crate::page::Nodes::default();
        v.nodes = &mut nodes;
        h.build(&mut v);
        h.update(&mut v);
        let clear = v.nodes.id("history.filters_clear").unwrap();
        let ready = |v: &crate::page::View<'_>| {
            v.tree
                .get::<car_ui::chrome::Spoken<car_ui::controls::button::Button>>(clear)
                .unwrap()
                .0
                .touch()
                .is_ready()
        };
        let keys = |h: &History| {
            h.list
                .rows
                .iter()
                .map(|r| r.1.key.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(&h), ["e", "a", "c", "b"]);
        assert!(!ready(&v));
        // Takes Custom... from the open list and answers the dialog with these inputs.
        let mut effects = vec![];
        let asked = |h: &mut History, v: &mut crate::page::View<'_>, effects: &mut Vec<Effect>| {
            let custom = h.fields.combo(3).items().len() - 1;
            h.pick(v, 3, Pick::Picked(custom), effects);
            let Some(Effect::Ask("period", Ask::Dialog(make))) = effects.pop() else {
                panic!()
            };
            make(setter, layout.measure, layout.room, skin).unwrap()
        };
        let answer = |h: &mut History, v: &mut crate::page::View<'_>, accept| {
            let mut out = vec![];
            let outcome = if accept {
                Outcome::Accept
            } else {
                Outcome::Cancel
            };
            h.receive(
                Message::Answered("period", ResultOf::Dialog(outcome, None)),
                &d,
                &mut out,
            );
            h.update(v);
            // The keyboard goes back to the date filter, however it was answered.
            assert!(
                matches!(out.as_slice(), [Effect::Focus(k)] if *k == FILTERS[3]),
                "{accept}"
            );
        };
        // Cancel before anything is applied leaves the list as it was.
        let _q = asked(&mut h, &mut v, &mut effects);
        answer(&mut h, &mut v, false);
        assert_eq!(keys(&h), ["e", "a", "c", "b"]);
        assert_eq!(h.fields.combo(3).value(), "All time");
        for (count, unit, said, shown) in [
            (3, 1, "Last 3 days", &["e", "a", "c"][..]),
            (12, 0, "Last 12 hours", &["e", "a"]),
            (1, 0, "Last 1 hour", &["e", "a"]),
            (1, 1, "Last 1 day", &["e", "a"]),
        ] {
            let _q = asked(&mut h, &mut v, &mut effects);
            {
                let mut editor = h.period.as_ref().unwrap().borrow_mut();
                let p = editor.as_mut().unwrap();
                p.count = count;
                p.fields.combo(0).select(Some(unit));
            }
            answer(&mut h, &mut v, true);
            assert_eq!(h.fields.combo(3).value(), said);
            assert_eq!(keys(&h), shown, "{said}");
            assert_eq!(
                h.fields.combo(3).items(),
                [
                    "All time",
                    "Last 24 hours",
                    "Last 7 days",
                    "Last 30 days",
                    said,
                    "Custom..."
                ],
                "one period, never two"
            );
            assert!(ready(&v));
        }
        // Custom again opens on what is applied, ready in the number.
        let q = asked(&mut h, &mut v, &mut effects);
        {
            let editor = h.period.as_ref().unwrap().borrow();
            let p = editor.as_ref().unwrap();
            assert_eq!(lines(p), [true, false]);
            assert!(matches!(
                p.valid(),
                Some(Period::Last {
                    count: 1,
                    hours: false
                })
            ));
            assert_eq!(q.focus, Some(p.number));
        }
        answer(&mut h, &mut v, false);
        // A range is opened again on both its days, with the keyboard on the first.
        let days = model::days(
            &Words {
                locale: "en",
                data: &d,
            },
            None,
        );
        let (first, last) = (days[days.len() - 4].clone(), days[days.len() - 2].clone());
        let _q = asked(&mut h, &mut v, &mut effects);
        {
            let mut editor = h.period.as_ref().unwrap().borrow_mut();
            let p = editor.as_mut().unwrap();
            let mut q = _q;
            for (field, day) in [(1, &first), (2, &last)] {
                let at = p.fields.combo(field).items().iter().position(|d| d == day);
                p.fields.combo(field).select(at);
            }
            p.choose(&mut q, 1);
        }
        answer(&mut h, &mut v, true);
        assert_eq!(h.fields.combo(3).value(), format!("{first} – {last}"));
        let q = asked(&mut h, &mut v, &mut effects);
        {
            let editor = h.period.as_ref().unwrap().borrow();
            let p = editor.as_ref().unwrap();
            assert_eq!(lines(p), [false, true]);
            assert_eq!(p.fields.combo(1).value(), first);
            assert_eq!(p.fields.combo(2).value(), last);
            assert_eq!(q.focus, Some(p.fields.id(1)));
        }
        answer(&mut h, &mut v, false);
        // Another date filter takes the period away, and Custom then opens on the defaults.
        h.fields.combo(3).select(Some(3));
        h.pick(&mut v, 3, Pick::Changed(3), &mut effects);
        h.update(&mut v);
        assert_eq!(h.fields.combo(3).value(), "Last 30 days");
        assert_eq!(h.fields.combo(3).items().len(), 5, "the period is gone");
        let q = asked(&mut h, &mut v, &mut effects);
        {
            let editor = h.period.as_ref().unwrap().borrow();
            let p = editor.as_ref().unwrap();
            assert_eq!(lines(p), [true, false]);
            assert!(matches!(
                p.valid(),
                Some(Period::Last {
                    count: 3,
                    hours: false
                })
            ));
            assert_eq!(p.fields.combo(1).value(), days[days.len() - 7]);
            assert_eq!(p.fields.combo(2).value(), days[days.len() - 1]);
            assert_eq!(q.focus, Some(p.number));
        }
    })
}

#[test]
fn the_period_speaks_korean() {
    spoken("ko", |layout, setter, skin| {
        let d = data("history");
        let w = Words {
            locale: "ko",
            data: &d,
        };
        let filter = Filter::default();
        assert_eq!(
            super::super::dates(&w, &filter)
                .items()
                .last()
                .map(String::as_str),
            Some("사용자 지정...")
        );
        let (state, mut q) = open(&w, &filter, setter, layout, skin);
        let mut editor = state.borrow_mut();
        let p = editor.as_mut().unwrap();
        let (said, names, _) = words(p, &q);
        assert_eq!(
            said,
            ["기간 사용자 지정", "최근", "날짜 범위", "적용", "취소"]
        );
        assert_eq!(names, ["숫자", "단위", "시작일", "종료일"]);
        p.fields.combo(1).select(Some(30));
        p.fields.combo(2).select(Some(0));
        p.choose(&mut q, 1);
        assert_eq!(
            q.tree.get::<Refusal>(p.refusal).unwrap().name(),
            "시작일이 종료일보다 늦습니다."
        );
        for (count, hours, text) in [(3, false, "최근 3일"), (12, true, "최근 12시간")] {
            assert_eq!(Period::Last { count, hours }.label(&w), text);
        }
    })
}

#[test]
fn the_period_speaks_arabic_with_its_numbers_kept_in_order() {
    spoken("ar", |layout, setter, skin| {
        let d = data("history");
        let w = Words {
            locale: "ar",
            data: &d,
        };
        let catalog = |key: &str| d.word("ar", key);
        let filter = Filter::default();
        assert_eq!(
            super::super::dates(&w, &filter).items().last(),
            Some(&catalog("history.filter.custom"))
        );
        let (state, mut q) = open(&w, &filter, setter, layout, skin);
        let mut editor = state.borrow_mut();
        let p = editor.as_mut().unwrap();
        let (said, names, units) = words(p, &q);
        assert_eq!(
            said,
            [
                "history.filter.period",
                "history.filter.last",
                "history.filter.range",
                "history.filter.apply",
                "action.cancel"
            ]
            .map(catalog)
        );
        assert_eq!(
            names,
            [
                "history.filter.count",
                "own.unit",
                "history.filter.from",
                "history.filter.to"
            ]
            .map(catalog)
        );
        assert_eq!(units, ["own.unit.h", "history.filter.days"].map(catalog));
        p.fields.combo(1).select(Some(30));
        p.fields.combo(2).select(Some(0));
        p.choose(&mut q, 1);
        assert_eq!(
            q.tree.get::<Refusal>(p.refusal).unwrap().name(),
            catalog("history.filter.range_refused")
        );
        for (count, hours, key) in [
            (3, false, "history.filter.last_days"),
            (12, true, "history.filter.last_hours"),
        ] {
            assert_eq!(
                Period::Last { count, hours }.label(&w),
                catalog(key).replace("{n}", &format!("\u{202a}{count}\u{202c}"))
            );
        }
    })
}
