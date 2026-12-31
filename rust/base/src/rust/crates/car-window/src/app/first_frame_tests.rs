use super::super::Action;
use super::*;
use crate::{
    data::{Read, tests::golden},
    drawn::Drawn,
};
use car_platform::ui::frame::Bounds;
use car_platform::ui::window::{Event, Held, Pointer, Press};
use car_ui::list::List;

/// LED1. A switch paints the list on the first pass, including a switch
/// before the Dashboard reply. No second timer or pointer event is sent.
#[test]
fn the_first_frame_after_each_tab_press_has_a_whole_list() {
    for (appearance, lang) in [
        (Appearance::Light, "en"),
        (Appearance::Dark, "en"),
        (Appearance::Light, "ar"),
    ] {
        with_settings_scene(|surface, s, d| {
            let drawing = Drawing::new().unwrap();
            surface.locale = lang;
            surface.room.flow = Flow::of(lang);
            surface.setter = Typesetter::new(
                &drawing,
                lang,
                if lang == "ar" {
                    Reading::RightToLeft
                } else {
                    Reading::LeftToRight
                },
            );
            surface.skin = Skin::new(&drawing, Theme::new(appearance, Design::Soft, None));
            d.show("overview", 0);
            surface.rebuild(s, d, Hero::read(lang, d, d.now));
            surface.contents(s, d);
            for (step, (index, page)) in [
                (2, "history"),
                (1, "pending"),
                (2, "history"),
                (1, "pending"),
                (2, "history"),
                (1, "pending"),
                (2, "history"),
                (1, "pending"),
                (2, "history"),
            ]
            .into_iter()
            .enumerate()
            {
                if step == 3 {
                    d.complete(Read::Dashboard, golden("dashboard"), 1);
                }
                let at = s.shell.tree.rect(s.shell.tabs[index]).centre();
                let press = Press::Left;
                assert_eq!(
                    s.input(
                        Event::Pointer(Pointer::Down {
                            at,
                            press,
                            twice: false,
                            held: Held::default()
                        }),
                        &d.page
                    ),
                    None
                );
                assert_eq!(
                    s.input(Event::Pointer(Pointer::Up { at, press }), &d.page),
                    Some(Action::Page(page))
                );
                d.show(page, step as u64 + 2);
                surface.rebuild(s, d, Hero::read(lang, d, d.now));
                surface.contents(s, d);
                let tree = &mut s.shell.tree;
                let first = Drawn::of(tree, &surface.skin, &surface.setter, &s.clock, surface.room);
                let mut lists = 0;
                let mut rows = 0;
                tree.walk(|node| {
                    let Some(list) = tree.get::<List>(node.id) else {
                        return;
                    };
                    let at = tree.pixels(node.id);
                    if at.w <= 0 || at.h <= 0 {
                        return;
                    }
                    lists += 1;
                    if step < 3 {
                        assert!(list.rows().is_empty())
                    }
                    rows += list.rows().len();
                    let top = at.y + (list.header * surface.room.scale).round() as i32;
                    assert!(top > at.y && top < at.bottom());
                    let mut colours = std::collections::HashMap::new();
                    for y in at.y..top - 1 {
                        for x in at.x..at.right() {
                            *colours.entry(first.at(x, y)).or_insert(0_i32) += 1;
                        }
                    }
                    let total = (top - at.y) * at.w;
                    assert!(
                        colours.get(&[0; 3]).copied().unwrap_or_default() * 20 < total,
                        "{page} {step} black header"
                    );
                    let ground = colours.iter().max_by_key(|(_, n)| **n).unwrap().0;
                    let ink: i32 = colours
                        .iter()
                        .filter(|(pixel, _)| {
                            (0..3)
                                .map(|c| i32::from(pixel[c].abs_diff(ground[c])))
                                .sum::<i32>()
                                > 60
                        })
                        .map(|(_, n)| n)
                        .sum();
                    assert!(
                        ink * 1000 > total * 3,
                        "{page} {step} empty headings: {ink} of {total}"
                    );
                    let mut black = 0;
                    for y in top..at.bottom() {
                        for x in at.x..at.right() {
                            if first.at(x, y) == [0; 3] {
                                black += 1;
                            }
                        }
                    }
                    assert!(
                        black * 20 < at.w * (at.bottom() - top),
                        "{page} {step}: {black} black pixels in {at:?}"
                    );
                });
                assert!(lists > 0, "no list on {page} at {step}");
                if step >= 3 {
                    assert!(rows > 0, "no rows on {page} at {step}")
                }
                let settled =
                    Drawn::of(tree, &surface.skin, &surface.setter, &s.clock, surface.room);
                assert!(
                    first.changed(&settled).is_empty(),
                    "{page} {step} changed on a second paint"
                );
            }
        });
    }
}

#[test]
fn first_paint_includes_the_light_headline_and_detail() {
    with_settings_scene(|surface, s, d| {
        d.show("overview", 0);
        let mut hero = Hero::read("en", d, d.now);
        hero.detail = crate::hero::word("en", "status.pending_none");
        surface.rebuild(s, d, hero);
        surface.contents(s, d);
        let shell = &mut s.shell;
        let first = Drawn::of(
            &mut shell.tree,
            &surface.skin,
            &surface.setter,
            &s.clock,
            surface.room,
        );
        for id in [shell.light, shell.labels[0], shell.labels[1]] {
            let rect = shell.tree.pixels(id);
            let mut visible = false;
            for y in rect.y..rect.bottom() {
                for x in rect.x..rect.right() {
                    if first
                        .at(x, y)
                        .iter()
                        .zip(first.at(rect.x, rect.y))
                        .any(|(a, b)| a.abs_diff(b) > 30)
                    {
                        visible = true;
                    }
                }
            }
            assert!(visible, "empty header element at {rect:?}");
        }
        let settled = Drawn::of(
            &mut shell.tree,
            &surface.skin,
            &surface.setter,
            &s.clock,
            surface.room,
        );
        assert!(first.changed(&settled).is_empty());
    });
}
