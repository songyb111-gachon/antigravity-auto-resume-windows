//! The edition is heard but only changes the ink of the number.
use super::*;
use crate::{paint::Skin, theme::Design};
use car_platform::ui::{
    Drawing,
    painter::{Bitmap, Ground},
    text::Reading,
};

#[test]
fn the_number_alone_is_centred_on_the_same_card_in_both_editions() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    for (appearance, accent) in [
        (Appearance::Light, Colour::rgb(63, 104, 176)),
        (Appearance::Dark, Colour::rgb(154, 184, 238)),
    ] {
        let skin = Skin::new(&drawing, Theme::new(appearance, Design::Soft, None));
        let ground = skin.colour(Token::Card);
        for scale in [1., 1.5, 2.] {
            setter.set_scale(scale);
            let m = Measuring {
                measure: &setter,
                text: TextSize::default(),
                scale,
            };
            let mut edge = None;
            for (edition, name, colour) in [
                (None, "0.6.24", skin.colour(Token::Secondary)),
                (Some("Advanced"), "0.6.24 Advanced", accent),
            ] {
                let pill = Pill::new("0.6.24", edition);
                assert_eq!(pill.version.text(), "0.6.24");
                assert_eq!(pill.name(), name);
                assert_eq!(pill.ink(skin.theme()), colour);
                let w = m.up(pill.widths(&m).ideal) as usize;
                let h = m.up(pill.height(&m, 0.)) as usize;
                let mut target =
                    Bitmap::new(&drawing, w as u32, h as u32, scale, Ground::Opaque).unwrap();
                target
                    .draw(|painter| {
                        painter.clear(skin.colour(Token::Canvas));
                        let with = Paint {
                            skin: &skin,
                            painter,
                            clock: &clock,
                            flow: Flow::LeftToRight,
                            setter: &setter,
                            text: m.text,
                            ground,
                        };
                        pill.paint(&with, Rect::new(0., 0., w as f32 / scale, h as f32 / scale));
                    })
                    .unwrap();
                let pixels = target.pixels().unwrap();
                let at = |x, y| {
                    let i: usize = 4 * (y * w + x);
                    Colour::rgb(pixels[i + 2], pixels[i + 1], pixels[i])
                };
                assert_eq!(
                    *edge.get_or_insert((w, h, at(w / 2, 0))),
                    (w, h, at(w / 2, 0))
                );
                assert_eq!(at(w / 2, h / 4), ground);
                let margin = (4. * scale) as usize;
                let rows = (margin..h - margin)
                    .filter(|&y| {
                        (w / 5..w - w / 5).any(|x| {
                            let p = at(x, y);
                            p.r.abs_diff(ground.r)
                                .max(p.g.abs_diff(ground.g))
                                .max(p.b.abs_diff(ground.b))
                                > 30
                        })
                    })
                    .collect::<Vec<_>>();
                assert!(!rows.is_empty());
                assert!(
                    rows[0].abs_diff(h - 1 - rows.last().unwrap()) <= 1,
                    "{scale} {name}: {rows:?} of {h}"
                );
            }
        }
    }
}
