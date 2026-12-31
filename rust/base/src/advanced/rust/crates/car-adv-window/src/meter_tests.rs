//! test_advanced_meter_glide and test_advanced_page_account_meters: how an account's meters move and what they are drawn in.
use super::*;
use crate::{Advanced, tests::map, work_tests::view};
use car_platform::ui::{
    Colour, Drawing,
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter},
};
use car_ui::{
    clock::{Clock, Motion},
    paint::Skin,
    theme::{Appearance, Design, TextSize, Theme},
    tree::Tree,
};
use car_window::data::Data;

/// The meters of one account drawn anew by `clock`: each one's share left, whether it is low, and its words' colour.
fn drawn(shares: &Shares, clock: &Clock, card: &str, run: impl FnOnce(&Tree, Vec<NodeId>)) {
    let c = Catalog {
        words: crate::tests::english(),
        locale: "en".into(),
        ..Default::default()
    };
    view(&Data::default(), &Advanced::default(), |v| {
        let mut v = View {
            tree: v.tree,
            host: v.host,
            nodes: v.nodes,
            data: v.data,
            locale: v.locale,
            theme: v.theme,
            clock,
            room: v.room,
            measure: v.measure,
            plug: v.plug,
        };
        let host = v.host;
        shares.draw(&c, &mut v, host, &map(card));
        let mut found = vec![];
        v.tree.walk(|n| {
            if v.tree.get::<Meter>(n.id).is_some() {
                found.push(n.id)
            }
        });
        run(v.tree, found)
    })
}
fn five(used: f64) -> String {
    format!(r#"{{"id":"p1","five_hour":{{"used":{used}}}}}"#)
}

/// From what it showed to what is left now over the brand's transition, wherever motion is on; and at once where it is not,
/// or where nothing was known before.
#[test]
fn a_meter_glides_from_what_it_showed() {
    for (motion, glides) in [(Motion::All, true), (Motion::Nothing, false)] {
        let shares = Shares::default();
        let clock = Clock::new(motion);
        let value = |card: &str| {
            let mut share = (0., 0., 0.);
            let start = clock.now();
            drawn(&shares, &clock, card, |tree, meters| {
                let m = |i: usize| tree.get::<Meter>(meters[i]).unwrap().share;
                share.0 = m(0).value(&clock);
                clock.tick(start + TRANSITION / 2);
                share.1 = m(0).value(&clock);
                clock.tick(start + TRANSITION * 2);
                share.2 = m(0).value(&clock);
                assert_eq!(m(1).value(&clock), -1., "never read");
            });
            share
        };
        assert_eq!(
            value(&five(20.)),
            (80., 80., 80.),
            "the first time it stands there"
        );
        let moved = value(&five(80.));
        assert_eq!(moved.2, 20.);
        if glides {
            assert_eq!(moved.0, 80.);
            assert!(moved.1 > 20. && moved.1 < 80.);
        } else {
            assert_eq!((moved.0, moved.1), (20., 20.));
        }
        assert_eq!(value(&five(80.)), (20., 20., 20.), "the same again");
        assert_eq!(
            value(r#"{"id":"p1"}"#),
            (-1., -1., -1.),
            "read no more: nothing is drawn"
        );
        // One account's never starts from another's.
        let other = value(&five(50.).replace("p1", "p2"));
        assert_eq!(other, (50., 50., 50.));
        shares.retain(&map(r#"{"profiles":[{"id":"p2"}]}"#));
        assert!(shares.0.borrow().keys().all(|k| k.starts_with("p2/")));
    }
}

/// From 90 % used the bar, its groove's edge and its words are in the warning's colour, and not a tenth before.
#[test]
fn it_warns_from_ninety_percent_used() {
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let skin = Skin::new(&Drawing::new().unwrap(), theme);
    for (used, low) in [(0., false), (89.9, false), (90., true), (100., true)] {
        drawn(
            &Shares::default(),
            &Clock::new(Motion::Nothing),
            &five(used),
            |tree, meters| {
                assert_eq!(tree.get::<Meter>(meters[0]).unwrap().low, low, "{used}");
                assert!(!tree.get::<Meter>(meters[1]).unwrap().low);
                let row = tree.holder(meters[0]).unwrap();
                let mut inks = vec![];
                tree.walk(|n| {
                    if tree.holder(n.id) == Some(row) && tree.get::<Label>(n.id).is_some() {
                        inks.push(n.widget.unwrap().ink(&skin))
                    }
                });
                let ink = |t| Some(skin.colour(t));
                let words = if low {
                    Token::Warning
                } else {
                    Token::Secondary
                };
                assert_eq!(inks, [ink(Token::Secondary), ink(words)], "{used}");
            },
        );
    }
}

/// The groove is the design's own well in the theme's colours, in every design, light and dark.
#[test]
fn the_groove_and_the_bar_are_in_the_themes_colours() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    for design in Design::ALL {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
            for (low, tone) in [(false, Token::Accent), (true, Token::Warning)] {
                let meter = Meter {
                    label: String::new(),
                    share: Glide::at(40.),
                    low,
                };
                let mut to = Bitmap::new(&drawing, 400, 48, 4., Ground::Opaque).unwrap();
                to.draw(|painter| {
                    let with = Paint {
                        skin: &skin,
                        painter,
                        clock: &clock,
                        flow: Flow::LeftToRight,
                        setter: &setter,
                        text: TextSize::default(),
                        ground: skin.colour(Token::Card),
                    };
                    painter.fill(Rect::new(0., 0., 100., 12.), skin.colour(Token::Card));
                    meter.paint(&with, Rect::new(0., 0., 100., 8.))
                })
                .unwrap();
                let pixels = to.pixels().unwrap();
                let near = |x: usize, y: usize, c: Colour| {
                    let p = &pixels[(y * 400 + x) * 4..][..3];
                    let of = [c.b, c.g, c.r];
                    p.iter().zip(of).all(|(a, b)| a.abs_diff(b) <= 12)
                };
                // In the middle of what is left, and of the groove past it.
                assert!(
                    near(80, 16, skin.colour(tone)),
                    "{design:?} {appearance:?} {low}"
                );
                assert!(
                    near(300, 18, skin.colour(Token::Inset)),
                    "{design:?} {appearance:?}"
                );
                assert!(!near(300, 18, skin.colour(tone)));
            }
        }
    }
}
