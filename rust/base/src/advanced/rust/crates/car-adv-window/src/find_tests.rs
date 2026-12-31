//! Find a conversation and Follow through as they stand: one card (AdvancedFind.cs BuildFind, SoftDialog.Gather).
use super::*;
use crate::tests::{english, map};
use car_platform::ui::{
    Drawing, Point,
    text::{Reading, Typesetter},
};
use car_ui::{
    audit::Checks,
    layout::Flow,
    paint::Skin,
    theme::{Appearance, Design, Theme},
    tree::Room,
};

fn catalog() -> Catalog {
    Catalog {
        words: english(),
        locale: "en".into(),
        ..Default::default()
    }
}
fn found(c: &Catalog) -> Sheet {
    Sheet::find(
        c,
        &map(
            r#"{"done":true,"conversations":[{"thread_id":"one","name":"A"},{"thread_id":"two","name":"B"}]}"#,
        ),
    )
}
fn built(sheet: &Sheet, c: &Catalog, scale: f32, right_to_left: bool) -> (Dialog, Vec<String>) {
    let drawing = Drawing::new().unwrap();
    let (reading, flow) = if right_to_left {
        (Reading::RightToLeft, Flow::RightToLeft)
    } else {
        (Reading::LeftToRight, Flow::LeftToRight)
    };
    let setter = Typesetter::new(&drawing, "en", reading);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let room = Room {
        width: (1000. * scale) as i32,
        height: (800. * scale) as i32,
        scale,
        flow,
    };
    let m = car_window::page::measure(&setter, room);
    let Effect::Ask(_, Ask::Dialog(make)) = sheet.ask(c, "find") else {
        panic!()
    };
    let d = make(&setter, m, room, &skin).unwrap();
    let mut checks = Checks::new(scale, flow);
    let list = sheet.nodes.borrow().list.unwrap();
    checks.seated(&d.tree, &skin, list, d.card, &headings(&d, list));
    checks.dialog(&d, &setter, m.text);
    (d, checks.lines)
}
/// Where a screen reader finds the list's column headings.
fn headings(d: &Dialog, list: NodeId) -> Vec<car_ui::audit::Column> {
    use car_ui::list::providers::{Part, Providers};
    let mut providers = Providers::default();
    let clock = Clock::new(Motion::Nothing);
    let (nodes, _) = providers.read(&d.tree, &clock, "", None, d.room.flow);
    let heads = nodes.iter().filter(|n| {
        providers
            .target(n.key)
            .is_some_and(|(owner, part)| owner == list.key() && matches!(part, Part::Heading(_)))
    });
    heads
        .map(|n| car_ui::audit::Column {
            at: n.at,
            heading: 0,
        })
        .collect()
}
fn down(at: Point, twice: bool, press: Press) -> Event {
    Event::Pointer(Pointer::Down {
        at,
        press,
        twice,
        held: Default::default(),
    })
}

#[test]
fn the_search_the_line_the_list_and_the_buttons_stand_in_one_card() {
    let c = catalog();
    for scale in [1., 1.25, 1.5, 2.] {
        for mirrored in [false, true] {
            for (sheet, find) in [
                (found(&c), true),
                (Sheet::find(&c, &Map::new()), true),
                (c.follow(&Default::default(), &Map::new(), "A"), false),
            ] {
                let (d, lines) = built(&sheet, &c, scale, mirrored);
                assert!(lines.is_empty(), "{scale} {lines:?}");
                let ids = sheet.nodes.borrow();
                let (list, note) = (ids.list.unwrap(), ids.note.unwrap());
                let mut parts = vec![list, note];
                parts.extend(ids.search.into_iter().chain(d.accept).chain(d.cancel));
                assert_eq!(parts.len(), if find { 5 } else { 2 });
                for id in parts {
                    let mut up = d.tree.holder(id);
                    while up.is_some_and(|id| id != d.card) {
                        up = d.tree.holder(up.unwrap());
                    }
                    assert_eq!(up, Some(d.card), "in the one card");
                    assert!(d.tree.get::<car_window::header::Card>(id).is_none());
                }
                let px = |v: f32| (v * scale).round_ties_even() as i32;
                let (card, rows) = (d.tree.pixels(d.card), d.tree.pixels(list));
                // The list card's own padding, and the gaps SoftDialog.Seat gives the rows above and below it.
                assert_eq!(card.x, px(16.));
                assert_eq!(rows.x, card.x + px(8.));
                assert_eq!(rows.w, card.w - 2 * px(8.));
                let words = d.tree.pixels(note);
                if !sheet.note.is_empty() {
                    assert_eq!(rows.y, words.y + words.h + px(8.));
                }
                if let Some(search) = ids.search {
                    let search = d.tree.pixels(search);
                    assert_eq!(search.y, card.y + px(8.));
                    let above = if sheet.note.is_empty() {
                        search.y + search.h
                    } else {
                        assert_eq!(words.y, search.y + search.h + px(4.));
                        words.y + words.h - px(4.)
                    };
                    assert_eq!(rows.y, above + px(4.) + px(8.));
                    let button = d.tree.pixels(d.accept.unwrap());
                    assert_eq!(button.y, rows.y + rows.h + px(12.));
                    assert_eq!(button.y + button.h, card.y + card.h - px(8.));
                } else {
                    assert_eq!(rows.y + rows.h, card.y + card.h - px(8.));
                }
            }
        }
    }
}

#[test]
fn a_double_click_on_a_conversation_uses_it_and_one_elsewhere_does_not() {
    let c = catalog();
    let mut sheet = found(&c);
    let (mut d, _) = built(&sheet, &c, 1., false);
    let list = d.tree.rect(sheet.nodes.borrow().list.unwrap());
    let head = List::header_height(&car_window::page::measure(
        &Typesetter::new(&Drawing::new().unwrap(), "en", Reading::LeftToRight),
        d.room,
    ));
    let row = |n: f32| Point::new(list.x + 20., list.y + head + 8. + 34. * n);
    let up = |at| {
        Event::Pointer(Pointer::Up {
            at,
            press: Press::Left,
        })
    };
    // Use this conversation is off until one is chosen, and Enter does nothing.
    let able = |d: &Dialog| {
        let b = d.tree.get::<Spoken<Button>>(d.accept.unwrap()).unwrap();
        b.0.touch().ability()
    };
    assert_eq!(sheet.pass(&mut d, None), None);
    assert!(sheet.chosen.is_none() && d.default.is_none());
    assert_eq!(able(&d), Ability::Off);
    // Once chooses, and the button is what uses it.
    assert_eq!(
        sheet.pass(&mut d, Some(&down(row(0.), false, Press::Left))),
        None
    );
    assert_eq!(sheet.pass(&mut d, Some(&up(row(0.)))), None);
    assert_eq!(sheet.chosen.as_deref(), Some("one"));
    assert_eq!((able(&d), d.default), (Ability::Ready, d.accept));
    // Typing lists anew, with none chosen.
    let search = sheet.nodes.borrow().search.unwrap();
    for (typed, left) in [("A", 1), ("", 2)] {
        d.tree.change::<Editor>(search, |e| {
            e.load(typed);
            None
        });
        sheet.pass(&mut d, None);
        let list = d
            .tree
            .get::<List>(sheet.nodes.borrow().list.unwrap())
            .unwrap();
        assert_eq!(list.rows().len(), left);
        assert!(sheet.chosen.is_none() && able(&d) == Ability::Off);
    }
    for at in [
        Point::new(list.x + 20., list.y + 4.),
        Point::new(list.x + 20., list.end_y() - 4.),
    ] {
        assert_eq!(sheet.pass(&mut d, Some(&down(at, true, Press::Left))), None);
        sheet.pass(&mut d, Some(&up(at)));
    }
    assert_eq!(
        sheet.pass(&mut d, Some(&down(row(1.), true, Press::Right))),
        None
    );
    let used = sheet.pass(&mut d, Some(&down(row(1.), true, Press::Left)));
    assert!(used.is_some() && used == d.accept);
    assert_eq!(sheet.picked(), Some(("two".into(), "B".into())));

    // What Follow through lists is only read.
    let mut sheet = c.follow(
        &Default::default(),
        &map(r#"{"done":true,"end":"finished"}"#),
        "A",
    );
    let (mut d, _) = built(&sheet, &c, 1., false);
    let list = d.tree.rect(sheet.nodes.borrow().list.unwrap());
    let at = Point::new(list.x + 20., list.y + head + 8.);
    assert_eq!(sheet.pass(&mut d, Some(&down(at, true, Press::Left))), None);
}
