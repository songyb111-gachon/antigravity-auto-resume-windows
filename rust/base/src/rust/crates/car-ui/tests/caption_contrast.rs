//! Check the ink on each caption glyph over the pixels the scene actually paints.
use car_platform::ui::{
    Colour, Drawing, Pixels, Rect,
    dpi::Dpi,
    frame::Button,
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter},
};
use car_ui::{
    chrome::{CaptionButton, header, under_glyph},
    clock::{Clock, Motion},
    days::{Frame, Scene},
    layout::Flow,
    paint::Skin,
    theme::{Appearance, Day, Design, TextSize, Theme, Token},
    tree::Paint,
};

fn contrast(ink: Colour, ground: Colour) -> f64 {
    let hex = |c: Colour| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    car_brand::colour::contrast(&hex(ink), &hex(ground)).unwrap()
}

#[test]
fn caption_glyphs_stay_readable_on_every_scene() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    let mut bitmap = Bitmap::new(&drawing, 640, 120, 1., Ground::Clear).unwrap();
    let mut sampled = 0;
    for day in Day::ALL {
        let theme = Theme::new(Appearance::Light, Design::Soft, Some(day));
        let muted = theme.colour(Token::Muted);
        let skin = Skin::new(&drawing, theme.clone());
        let frame = Frame::window(day, 0., true);
        for flow in [Flow::LeftToRight, Flow::RightToLeft] {
            let rtl = flow == Flow::RightToLeft;
            let area = Pixels::new(20, 20, 600, 66);
            let caption = header(area, Dpi::PLAIN, flow, [20, 16]).caption;
            bitmap
                .draw(|painter| {
                    let p = Paint {
                        painter,
                        clock: &clock,
                        flow,
                        skin: &skin,
                        setter: &setter,
                        text: TextSize::default(),
                        ground: skin.colour(Token::Card),
                    };
                    let band = Rect::new(20., 20., 600., 66.);
                    let scene = Scene {
                        band,
                        rtl,
                        unit: 1.,
                        shown: true,
                        keep: 128.,
                        surface: false,
                        ground: p.ground,
                        fade: if rtl { [618., 522.] } else { [22., 118.] },
                    };
                    for (button, place) in [
                        (Button::Minimise, caption.minimise),
                        (Button::Maximise, caption.maximise),
                        (Button::Close, caption.close),
                    ] {
                        let at = place.unwrap().at;
                        let rect = Rect::new(at.x as f32, at.y as f32, at.w as f32, at.h as f32);
                        let patch = scene.sample(&p, &frame, band, 12., rect).unwrap();
                        let under = under_glyph(&patch, Dpi::PLAIN).unwrap();
                        let mut key = CaptionButton::new(button, "command", &theme);
                        key.scene(&theme, Some(&patch), Dpi::PLAIN);
                        let ink = key.face(&clock).ink;
                        assert!(contrast(ink, under) >= 3., "{day:?} {button:?} {flow:?}");
                        if contrast(muted, under) >= 3. {
                            assert_eq!(ink, muted);
                        }
                        sampled += 1;
                    }
                })
                .unwrap();
        }
    }
    assert_eq!(sampled, Day::ALL.len() * 6);
}
