//! OutcomeChart.Faces. Probe solid ink, the rounded ends and the lift on
//! a WIC target. The face coordinates come from the C# 150% statistics frame.
use super::{Bar, Chart, Group};
use car_platform::ui::{
    Colour, Drawing, Rect,
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter},
};
use car_ui::{
    clock::{Clock, Motion},
    layout::Flow,
    paint::Skin,
    theme::{Appearance, Design, SystemColours, TextSize, Theme, Token},
    tree::{Paint, Widget},
};

#[test]
fn chart_uses_the_group_colour_rounded_ends_and_only_soft_lifts() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    setter.set_scale(1.5);
    let contrast = Appearance::Contrast(SystemColours {
        window: Colour::rgb(0, 0, 0),
        window_text: Colour::rgb(255, 255, 255),
        window_frame: Colour::rgb(120, 210, 120),
        control: Colour::rgb(1, 2, 3),
        grey_text: Colour::rgb(185, 185, 185),
        highlight: Colour::rgb(240, 230, 40),
        highlight_text: Colour::rgb(5, 5, 5),
    });
    let mut chart = Chart::new("Outcomes".into(), Group::default());
    chart.write(
        &clock,
        [
            ("recovered", 4, Token::Accent),
            ("finished without progress", 1, Token::Warning),
            ("stopped by you", 1, Token::Paused),
        ]
        .map(|(label, value, colour)| Bar {
            label: label.into(),
            value,
            colour,
        })
        .into(),
        String::new(),
    );
    for design in Design::ALL {
        for appearance in [Appearance::Light, Appearance::Dark, contrast] {
            let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
            let ground = skin.colour(Token::Card);
            let mut target = Bitmap::new(&drawing, 660, 140, 1.5, Ground::Opaque).unwrap();
            target
                .draw(|painter| {
                    painter.clear(ground);
                    chart.paint(
                        &Paint {
                            painter,
                            skin: &skin,
                            setter: &setter,
                            clock: &clock,
                            flow: Flow::default(),
                            text: TextSize::default(),
                            ground,
                        },
                        Rect::new(0., 0., 660. / 1.5, 140. / 1.5),
                    )
                })
                .unwrap();
            let bytes = target.pixels().unwrap();
            let pixel = |x: usize, y: usize| {
                let at = 4 * (660 * y + x);
                Colour::rgb(bytes[at + 2], bytes[at + 1], bytes[at])
            };
            for (y, length, tone) in [
                (8, 359, Token::Accent),
                (50, 90, Token::Warning),
                (92, 90, Token::Paused),
            ] {
                let ink = skin.colour(tone);
                assert_eq!(pixel(232 + length / 2, y + 10), ink);
                assert_eq!(pixel(234, y + 10), ink);
                assert_eq!(pixel(232 + length - 3, y + 10), ink);
                assert_ne!(pixel(232, y), ink);
                assert_ne!(pixel(232 + length - 1, y + 20), ink);
                assert_ne!(pixel(232 + length + 2, y + 10), ink);
                assert_eq!(
                    pixel(232 + length / 2, y + 24) != ground,
                    design == Design::Soft && !skin.theme().is_contrast()
                );
            }
        }
    }
}
