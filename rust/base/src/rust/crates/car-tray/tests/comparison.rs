//! Comparison A. SurfaceJob.menu and .tip in test_surface_parity supply
//! the plans and the only allowed measure, ink and font metric answers.
//! The row fixture is a waiting task with the synthetic ids k1 and t1.
use car_machine::json::{Str, Value};
use car_platform::ui::Rect;
use car_tray::{access, menu, plan::*, tip, wire::*, words};
use car_ui::{
    access::Act,
    clock::{Clock, Motion},
    controls::{Input, Key, Where},
    menu::{Menu, Reply},
};
use std::collections::HashMap;
#[test]
fn popup_and_card_every_recorded_view() {
    let mut tables = HashMap::new();
    let mut seen = 0;
    let mut cards = 0;
    for row in include_str!("popup.jsonl").lines().map(decode) {
        if !text(&row, "name").is_empty() {
            tables.insert(text(&row, "name").to_owned(), get(&row, "table").clone());
            continue;
        }
        if text(&row, "surface") == "card" {
            let got = car_tray::card::layout(
                get(&row, "vm"),
                number(get(&row, "scale")).unwrap(),
                &Table(&tables[text(&row, "table")]),
            )
            .unwrap();
            assert_eq!(
                &got,
                get(get(&row, "expected"), "plan"),
                "{}",
                text(&row, "id")
            );
            cards += 1;
            continue;
        }
        if text(&row, "surface") != "popup" {
            continue;
        }
        let vm = car_surface::wire::PopupView::read(get(&row, "vm").clone()).unwrap();
        let got = car_tray::popup::layout::layout(
            &vm,
            number(get(&row, "scale")).unwrap(),
            text(&row, "locale"),
            &Table(&tables[text(&row, "table")]),
        )
        .json();
        let want = get(&row, "expected");
        for (i, (a, b)) in list(get(&got, "items"))
            .iter()
            .zip(list(get(want, "items")))
            .enumerate()
        {
            assert_eq!(a, b, "{} item {i}", text(&row, "id"))
        }
        assert_eq!(&got, want, "{}", text(&row, "id"));
        seen += 1;
    }
    assert_eq!((seen, cards), (120, 120))
}
struct Table<'a>(&'a Value);
fn s(v: &Value) -> &str {
    if let Value::Str(s) = v {
        s.as_str().unwrap()
    } else {
        panic!("not a string")
    }
}
fn n(v: &Value) -> i32 {
    number(v).unwrap() as i32
}
impl Measure for Table<'_> {
    fn size(&self, role: &str, words: &str, width: i32, wrap: bool) -> (i32, i32) {
        for v in list(get(self.0, "measure")) {
            let a = list(v);
            if (s(&a[0]), s(&a[1]), n(&a[2]), n(&a[3]) & 16 != 0) == (role, words, width, wrap) {
                return (n(&a[4]), n(&a[5]));
            }
        }
        panic!("unrecorded measure {role} {words:?} {width} {wrap}")
    }
    fn metrics(&self, role: &str) -> (f64, f64) {
        let a = list(get(get(self.0, "metrics"), role));
        (number(&a[0]).unwrap(), number(&a[1]).unwrap())
    }
    fn ink(&self, role: &str, words: &str) -> (i32, i32) {
        let a = list(&list(get(self.0, "ink"))[0]);
        assert_eq!((s(&a[0]), s(&a[1])), (role, words));
        (n(&a[2]), n(&a[3]))
    }
}
fn catalog(locale: &str) -> Value {
    Value::Object(
        car_words::l10n::catalog(locale)
            .into_iter()
            .map(|(k, v)| (Str::new(&k), v.into()))
            .collect(),
    )
}
#[test]
fn shell_and_full_card_in_every_catalog() {
    let mut lines = include_str!("plans.jsonl").lines().map(decode);
    let first = lines.next().unwrap();
    let now = number(get(&first, "now")).unwrap();
    let snapshots = get(&first, "snapshots");
    let mut locales = vec![];
    for c in lines.take_while(|c| !list(get(c, "words")).is_empty()) {
        let locale = text(&c, "locale");
        locales.push(locale.to_owned());
        let catalog = catalog(locale);
        for case in list(get(&c, "words")) {
            let [name, edition, shell, full] = list(case) else {
                panic!("incomplete case")
            };
            let parts = words::parts(get(snapshots, s(name)), &catalog, now, s(edition));
            assert_eq!(parts.joined(), s(full), "{locale} {name:?} {edition:?}");
            assert_eq!(parts.tooltip(), s(shell), "{locale} {name:?} {edition:?}");
        }
    }
    locales.sort();
    let mut all = car_words::l10n::LOCALES.to_vec();
    all.sort();
    assert_eq!(locales, all)
}
fn check_access(plan: &Plan, catalog: &Value, case: &Value) {
    use car_platform::ui::access::{Checked, Focus, Ready, Role};
    let origin = (-1920, 50);
    let press = text(catalog, "popup.a11y_press");
    let title = text(catalog, "tray.title");
    let (tree, focus) = access::menu(plan, title, press, origin, Some(2), None);
    let expected = list(get(case, "accessible"));
    assert_eq!(tree.len(), 1 + expected.len());
    assert_eq!(tree[0].said.name, title);
    for (node, want) in tree[1..].iter().zip(expected) {
        let said = &node.said;
        assert_eq!(node.parent, Some(access::ROOT));
        assert_eq!(said.name, text(want, "name"));
        let role = match said.role {
            Role::Separator => "separator",
            Role::MenuItem => "menuitem",
            _ => panic!("unexpected role"),
        };
        assert_eq!(role, text(want, "role"));
        let mut r = pixels(rect(want, "rect"));
        r.x += origin.0;
        r.y += origin.1;
        assert_eq!(node.at, r);
        assert_eq!(node.shown, r);
        let states = list(get(want, "states"));
        let has = |name: &str| states.iter().any(|v| s(v) == name);
        assert_eq!(said.focus == Focus::Can, has("focusable"));
        assert_eq!(said.ready == Ready::No, has("unavailable"));
        assert_eq!(said.checked == Some(Checked::On), has("checked"));
        assert_eq!(said.opened.is_some(), has("haspopup"));
        assert_eq!(Some(node.key) == focus, has("focused"));
        assert_eq!(Some(node.key) == focus, has("hot"));
        assert_eq!(said.help, text(want, "action"));
        let target = said.press.and_then(|_| access::index(node.key));
        assert_eq!(target, number(get(want, "target")).map(|n| n as usize));
    }
}
fn check_menu(control: &mut Menu, p: &Plan, case: &Value) {
    // The same car-ui rows are painted and hit. Check their physical
    // rectangles against MenuPlan as well as the positions of the cards.
    let scale = p.scale as f32;
    let card = car_tray::paint::dips(p.card, scale);
    for (row, item) in control.rows(card, scale).zip(&p.items) {
        if text(item, "kind") == "item" {
            let got = [row.x, row.y, row.end_x(), row.end_y()]
                .map(|n| (n * scale).round_ties_even() as i32);
            assert_eq!(got, rect(item, "rect"), "{}", text(case, "id"))
        }
    }
    for ((x, y, work), expected) in [
        (100, 100, [0, 0, 1920, 1080]),
        (1900, 1070, [0, 0, 1920, 1040]),
        (-500, 20, [-1920, 0, 0, 1080]),
        (10, 10, [0, 0, 100, 100]),
    ]
    .into_iter()
    .zip(list(get(case, "places")))
    {
        let (u, v) = menu::place(control, p, work, [x, y, x, y], false);
        assert_eq!(&array([u, v]), expected)
    }
    for ((r, work), expected) in [
        ([100, 100, 300, 130], [0, 0, 1920, 1080]),
        ([1700, 500, 1900, 530], [0, 0, 1920, 1080]),
        ([0, 0, 50, 20], [0, 0, 60, 60]),
    ]
    .into_iter()
    .zip(list(get(case, "besides")))
    {
        let (u, v) = menu::place(control, p, work, r, true);
        assert_eq!(&array([u, v]), expected)
    }
    let clock = Clock::new(Motion::Nothing);
    let at = || Where {
        clock: &clock,
        rect: Rect::default(),
        scale: p.scale as f32,
        flow: menu::flow(p),
    };
    let select = |menu: &mut Menu, i: Option<usize>| {
        menu.show(&clock, false);
        if let Some(i) = i {
            menu.perform(&clock, i, Act::Focus);
        }
    };
    for (i, row) in [None, Some(0), Some(2), Some(5), Some(99)]
        .into_iter()
        .zip(list(get(case, "steps")))
    {
        for (key, want) in [Key::Down, Key::Up].into_iter().zip(list(row)) {
            select(control, i);
            control.handle(at(), Input::KeyDown(key));
            assert_eq!(control.current(), Some(n(want) as usize))
        }
    }
    for (key, want) in [Key::Home, Key::End]
        .into_iter()
        .zip(list(get(case, "ends")))
    {
        select(control, None);
        control.handle(at(), Input::KeyDown(key));
        assert_eq!(control.current(), Some(n(want) as usize))
    }
    let first = control
        .items()
        .iter()
        .find(|v| v.usable())
        .unwrap()
        .label
        .chars()
        .next()
        .unwrap();
    for ((i, ch), result) in [
        (None, first),
        (Some(2), first.to_uppercase().next().unwrap()),
        (None, ' '),
        (None, 'ß'),
        (Some(3), 'Z'),
    ]
    .into_iter()
    .zip(list(get(case, "letters")))
    {
        select(control, i);
        let (found, chosen) = menu::letter(control, i, ch);
        let a = list(result);
        assert_eq!(a[1], Value::Bool(chosen));
        assert_eq!(found, number(&a[0]).map(|x| x as usize));
        if i.is_none_or(|i| control.items()[i].usable()) {
            let r = control.mnemonic(&clock, ch);
            assert_eq!(chosen, matches!(r, Reply::Child(_) | Reply::Run(_)));
            assert_eq!(control.current(), found);
        }
    }
}
#[test]
fn comparison_a() {
    let mut lines = include_str!("plans.jsonl").lines().map(decode);
    let first = lines.next().unwrap();
    let now = number(get(&first, "now")).unwrap();
    let snapshots = get(&first, "snapshots");
    let mut tables = HashMap::new();
    let mut catalogs = HashMap::new();
    let mut count = [0, 0];
    for c in lines {
        let id = text(&c, "id");
        if !list(get(&c, "words")).is_empty() {
            continue;
        }
        if id.is_empty() {
            tables.insert(text(&c, "name").to_owned(), get(&c, "table").clone());
            continue;
        }
        let fields: Vec<_> = id.split('/').collect();
        let [surface, state, locale, scale] = fields[..] else {
            panic!("{id}")
        };
        let m = Table(&tables[&format!("{locale}@{scale}")]);
        let scale: f64 = scale.parse().unwrap();
        let catalog = catalogs
            .entry(locale.to_owned())
            .or_insert_with(|| catalog(locale));
        let snapshot = get(snapshots, state);
        let plan = if surface == "menu" {
            count[0] += 1;
            let entries = match state {
                "icon" => menu::items(
                    &decode(
                        r#"{"enabled":true,"waiting":2,"running":1,"next_at":1800000200,"power_armed":{"action":"hibernate"}}"#,
                    ),
                    catalog,
                    now,
                    true,
                    true,
                ),
                "paused" => menu::items(snapshot, catalog, now, false, false),
                "row" => {
                    let mut actions = vec![];
                    let rows =
                        menu::numbered(list(&tables[&format!("row/{locale}")]), &mut actions);
                    assert_eq!(rows, list(get(&c, "numbered")));
                    let expected = list(get(&c, "actions"));
                    assert_eq!(actions.len(), expected.len());
                    for (i, (a, want)) in actions.iter().zip(expected).enumerate() {
                        let pair = list(want);
                        assert_eq!(i + 1, n(&pair[0]) as usize);
                        assert_eq!(a, &pair[1])
                    }
                    rows
                }
                _ => panic!("{id}"),
            };
            let p = menu::layout(
                &entries,
                scale,
                locale,
                &m,
                (state == "paused").then_some(round(300. * scale)),
            );
            check_access(&p, catalog, &c);
            check_menu(&mut menu::control(&entries, "", &m, scale), &p, &c);
            p
        } else {
            count[1] += 1;
            let day = text(&c, "day");
            let edition = if matches!(state, "metered" | "failed") {
                "advanced"
            } else {
                "standard"
            };
            let parts = words::parts(snapshot, catalog, now, edition);
            let p = tip::layout(
                &parts,
                words::light(snapshot, now, false),
                scale,
                locale,
                (!day.is_empty()).then_some(day),
                &m,
            );
            assert_eq!(tip::tip_text(&p), text(&c, "text"), "{id}");
            p
        };
        let got = plan.json(surface == "tip");
        let Value::Object(expected) = get(&c, "plan") else {
            panic!("{id}")
        };
        for (k, v) in expected {
            let key = k.as_str().unwrap();
            assert_eq!(get(&got, key), v, "{id} {key}");
        }
        assert_eq!(&got, get(&c, "plan"), "{id}")
    }
    assert_eq!(count, [60, 120]);
}
