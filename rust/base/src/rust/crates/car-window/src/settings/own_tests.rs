//! tests/test_gui_own_values.py on the Settings page: SettingsOwn.cs OwnAmount, OwnLabel, OwnHint, ChoiceCombo, TakeOwn.
use super::{
    interaction::page,
    tests::{data, reply},
    *,
};

/// tests/test_own_values.py TAKEN, as each is stored, and the number it stands for.
const TAKEN: [(&str, &str, Option<i64>); 14] = [
    ("quiet_hours_start", "07:05", None),
    ("quiet_hours_end", "23:59", None),
    ("quiet_hours_days", "mon,fri", None),
    ("retry_wait_1", "s90", Some(90)),
    ("retry_wait_2", "m45", Some(2700)),
    ("retry_wait_3", "h1", Some(3600)),
    ("retry_wait_4", "m30", Some(1800)),
    ("retry_wait_5", "h5", Some(18000)),
    ("chain_time_ceiling", "m90", Some(5400)),
    ("context_guard", "above_300k", Some(300000)),
    ("stall_after", "h1", Some(3600)),
    ("ask_after_sleep_minutes", "h36", Some(129600)),
    ("keep_awake_hours", "m45", Some(2700)),
    ("memory_guard_limit", "mb1280", Some(1280)),
];

fn model(d: &Data) -> Model {
    Model::load(d.schema.as_ref().unwrap(), d.settings.as_ref().unwrap())
}
fn spec<'a>(m: &'a Model, name: &str) -> &'a Map {
    object(m.field(name).unwrap(), "custom").unwrap()
}

#[test]
fn it_reads_a_value_of_the_persons_own_as_the_rule_does() {
    let d = data(0);
    let m = model(&d);
    let all = m.fields().filter(|(_, f)| object(f, "custom").is_some());
    let names: std::collections::HashSet<_> = all.map(|(n, _)| n.to_owned()).collect();
    assert_eq!(names, TAKEN.iter().map(|t| t.0.to_owned()).collect());
    for (name, stored, number) in TAKEN {
        let c = spec(&m, name);
        assert_eq!(own::amount(c, stored), number, "{name}");
        for wrong in [
            "", "m", "x5", "45", "m4x", "m-5", "m+5", "7:0x", "한5", "above_", "mb", "mbk",
        ] {
            // A count with no prefix of its own would take a bare number; every one here has one.
            assert_eq!(own::amount(c, wrong), None, "{name} {wrong}");
        }
        assert_eq!(own::amount(c, "h99999999999999999999"), None);
        assert_eq!(own::amount(c, "h9223372036854775807"), None);
    }
    assert_eq!(
        own::amount(spec(&m, "context_guard"), "above_2m"),
        Some(2_000_000)
    );
}

#[test]
fn it_says_each_value_and_each_range_in_the_catalogs_words() {
    let d = data(0);
    let m = model(&d);
    for (locale, labels, hints) in [
        (
            "en",
            [
                ("keep_awake_hours", "45m"),
                ("ask_after_sleep_minutes", "36h"),
                ("quiet_hours_days", "Mon, Fri"),
                ("quiet_hours_start", "07:05"),
                ("memory_guard_limit", "1280 MB"),
                ("context_guard", "Hold above 300,000"),
            ],
            [
                ("keep_awake_hours", "From 15m to 7d."),
                ("retry_wait_1", "From 5s to 2h."),
                ("retry_wait_2", "From 15m to 6h."),
                ("memory_guard_limit", "From 128 MB to 16384 MB."),
                ("context_guard", "From 10,000 to 10,000,000."),
                ("quiet_hours_days", "Choose at least one day."),
            ],
        ),
        (
            "ko",
            [
                ("keep_awake_hours", "45분"),
                ("ask_after_sleep_minutes", "36시간"),
                ("quiet_hours_days", "월·금"),
                ("quiet_hours_start", "07:05"),
                ("memory_guard_limit", "1280MB"),
                ("context_guard", "300,000 넘으면 보류"),
            ],
            [
                ("keep_awake_hours", "15분부터 7일까지 입력할 수 있습니다."),
                ("retry_wait_1", "5초부터 2시간까지 입력할 수 있습니다."),
                ("retry_wait_2", "15분부터 6시간까지 입력할 수 있습니다."),
                (
                    "memory_guard_limit",
                    "128MB부터 16384MB까지 입력할 수 있습니다.",
                ),
                (
                    "context_guard",
                    "10,000부터 10,000,000까지 입력할 수 있습니다.",
                ),
                ("quiet_hours_days", "요일을 하나 이상 고르세요."),
            ],
        ),
    ] {
        let w = Words { locale, data: &d };
        for (name, said) in labels {
            let stored = TAKEN.iter().find(|t| t.0 == name).unwrap().1;
            let shown = own::label(&w, spec(&m, name), stored, locale);
            assert_eq!(shown, said, "{locale} {name}");
        }
        for (name, said) in hints {
            let shown = own::hint(&w, spec(&m, name), locale);
            assert_eq!(shown, said, "{locale} {name}");
        }
    }
}

/// A page of the section that has `name`, with `value` stored for it.
fn stored(name: &str, value: &str) -> Data {
    let mut d = data(0);
    for section in SECTIONS {
        d.section = section.into();
        let mut here = false;
        page(&d, |s, _, _, _| {
            here = s.rows.names.values().any(|n| n == name)
        });
        if here {
            break;
        }
    }
    d.settings
        .as_mut()
        .unwrap()
        .insert(name.into(), value.into());
    d
}
fn field_key(s: &Settings, name: &str) -> Key {
    s.rows.names.iter().find(|(_, n)| *n == name).unwrap().0
}

#[test]
fn custom_is_last_and_a_value_of_the_persons_own_is_the_item_before_it() {
    for (name, value) in [
        ("keep_awake_hours", "m45"),
        ("keep_awake_hours", "unlimited"),
        ("quiet_hours_days", "mon,fri"),
        ("stall_after", "m30"),
        ("context_guard", "above_300k"),
        ("retry_wait_2", "m23"),
    ] {
        page(&stored(name, value), |s, v, _, _| {
            let mut expected: Vec<String> = list(s.model.field(name).unwrap(), "choices")
                .into_iter()
                .map(String::from)
                .collect();
            if !expected.iter().any(|c| c == value) {
                expected.push(value.into())
            }
            expected.push(own::CUSTOM.into());
            let key = field_key(s, name);
            assert_eq!(s.rows.combos[key], expected, "{name}={value}");
            let id = v.nodes.id(key).unwrap();
            let combo = v.tree.get::<dropdown::Field>(id).unwrap().combo.borrow();
            let at = expected.iter().position(|c| c == value);
            assert_eq!(combo.selected(), at, "{name}={value}");
            let items = combo.items();
            assert_eq!(items.len(), expected.len());
            assert_eq!(
                items[items.len() - 1].as_str(),
                v.word("choice.custom_value")
            );
        })
    }
}

#[test]
fn a_value_taken_is_as_wide_as_the_window_opened_with_it() {
    let wide = |s: &Settings, v: &mut View<'_>, name| {
        v.tree.arrange(v.room, v.measure);
        let id = v.nodes.id(field_key(s, name)).unwrap();
        let count = s.rows.combos[field_key(s, name)].len();
        (v.tree.pixels(id).w, count)
    };
    for (name, from, take) in [
        ("quiet_hours_days", "every_day", "mon,tue,wed,thu,sat,sun"),
        ("quiet_hours_days", "mon,fri", "mon,tue,wed,thu,sat,sun"),
        ("keep_awake_hours", "h1", "m10079"),
    ] {
        let mut opened = (0, 0);
        page(&stored(name, take), |s, v, _, _| opened = wide(s, v, name));
        page(&stored(name, from), |s, v, _, _| {
            let built = wide(s, v, name);
            let w = words(v);
            s.own = own::Own::new(&s.model, &w, field_key(s, name), name);
            s.check_own(true, &mut vec![]);
            assert!(s.own.as_ref().is_some_and(|own| own.checking));
            let answer = format!(r#"{{"ok":true,"result":{{"name":"{name}","value":"{take}"}}}}"#);
            s.receive(
                Message::Reply("check-setting", reply(&answer)),
                v.data,
                &mut vec![],
            );
            assert_eq!(s.model.get(name), take);
            s.update(v);
            assert_eq!(wide(s, v, name), opened, "{name} from {from}");
            if from == "every_day" {
                assert!(opened.0 > built.0, "longer than any item it was built with")
            }
        })
    }
}

#[test]
fn first_hour_observed_custom_time_is_selectable() {
    let d = super::tests::data(0);
    let mut s = super::tests::settings(&d);
    let mut map = d.settings.clone().unwrap();
    for time in ["07:13", "13:47"] {
        map.insert("quiet_hours_start".into(), time.into());
        assert!(s.model.observe(&map, None));
        assert_eq!(
            s.model
                .previous
                .get("quiet_hours_start")
                .map(String::as_str),
            Some(time)
        );
    }
}

#[test]
fn custom_dialog_starts_with_the_stored_units_and_weekdays() {
    use own::InputValue;
    let d = data(0);
    let m = model(&d);
    let read = |name: &str, current: &str| InputValue::read(spec(&m, name), current);
    for (name, value, n, units, selected) in [
        ("keep_awake_hours", "h36", 36, &["m", "h"][..], 1),
        ("retry_wait_1", "s90", 90, &["s", "m", "h"][..], 0),
        ("memory_guard_limit", "mb1280", 1280, &[][..], 0),
        ("context_guard", "off", 10000, &[][..], 0),
    ] {
        let InputValue::Amount {
            count,
            units: choices,
            selected: index,
            ..
        } = read(name, value)
        else {
            panic!("{name}")
        };
        assert_eq!(count, n, "{name}");
        assert_eq!(choices, units, "{name}");
        assert_eq!(index, selected, "{name}");
    }
    assert_eq!(read("quiet_hours_start", "07:05"), InputValue::Time(7, 5));
    let InputValue::Days(days, _) = read("quiet_hours_days", "mon,fri") else {
        panic!()
    };
    assert_eq!(
        days.iter()
            .map(|(k, v)| (k.as_str(), *v))
            .collect::<Vec<_>>(),
        [
            ("mon", true),
            ("tue", false),
            ("wed", false),
            ("thu", false),
            ("fri", true),
            ("sat", false),
            ("sun", false)
        ]
    );
}
