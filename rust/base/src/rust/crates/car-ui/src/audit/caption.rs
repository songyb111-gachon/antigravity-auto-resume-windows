//! SoftChrome.cs 1578-1592, 1716-1727, 1774-1819. Use the same row,
//! column and antialiasing allowance as tests/controls/reference.rs.
use crate::{
    chrome::CaptionButton,
    clock::{Clock, Motion},
    controls::{Ability, Control},
    layout::Flow,
    paint::Skin,
    theme::{Appearance, Design, SystemColours, TextSize, Theme, Token},
    tree::{Paint, Widget},
};
use car_platform::ui::{
    Colour, Drawing, Rect,
    frame::{Button, Look, Stance},
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter},
};

fn line(s: &str) -> Vec<[u8; 3]> {
    s.split_whitespace()
        .flat_map(|run| {
            let (rgb, n) = run.split_once('*').unwrap_or((run, "1"));
            let [_, r, g, b] = u32::from_str_radix(rgb, 16).unwrap().to_be_bytes();
            std::iter::repeat_n([r, g, b], n.parse().unwrap())
        })
        .collect()
}
fn compare(name: &str, expected: &str, get: impl Fn(usize) -> [u8; 3]) {
    let pixels = line(expected);
    let edge = if name.starts_with("icon-close") {
        0.47_f32
    } else {
        0.43
    };
    for (i, want) in pixels.iter().enumerate() {
        let near = &pixels[i.saturating_sub(4)..(i + 5).min(pixels.len())];
        let step = (0..3)
            .map(|channel| {
                let a = near.iter().map(|p| p[channel]);
                a.clone().max().unwrap() - a.min().unwrap()
            })
            .max()
            .unwrap();
        let got = get(i);
        let limit = 3 + (step as f32 * edge) as u8;
        assert!(
            got.iter().zip(want).all(|(x, y)| x.abs_diff(*y) <= limit),
            "{name} pixel {i} expected {want:?} got {got:?}, limit {limit}"
        );
    }
}
#[test]
fn caption_matches_recorded_cross_sections() {
    let reference = include_str!("../../tests/data/controls-of-the-c-sharp-window.txt");
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    let mut samples = 0;
    for row in reference.lines() {
        let f: Vec<_> = row.split('\t').collect();
        if !f[1].starts_with("icon-") {
            continue;
        }
        let view: Vec<_> = f[0].split('-').collect();
        let appearance = match view[1] {
            "light" => Appearance::Light,
            "dark" => Appearance::Dark,
            "contrast" => Appearance::Contrast(SystemColours {
                window: Colour::rgb(255, 255, 255),
                window_text: Colour::rgb(0, 0, 0),
                window_frame: Colour::rgb(100, 100, 100),
                control: Colour::rgb(240, 240, 240),
                grey_text: Colour::rgb(109, 109, 109),
                highlight: Colour::rgb(0, 120, 212),
                highlight_text: Colour::rgb(255, 255, 255),
            }),
            _ => panic!("unexpected view"),
        };
        let scale = view[2].parse::<f32>().unwrap() / 100.;
        let skin = Skin::new(
            &drawing,
            Theme::new(appearance, Design::named(view[0]).unwrap(), None),
        );
        let mut case = f[1].split('-').skip(1);
        let command = case.next().unwrap();
        let key = match command {
            "minimise" => Button::Minimise,
            "maximise" | "restore" => Button::Maximise,
            "close" => Button::Close,
            _ => panic!("unexpected command"),
        };
        let mut button = CaptionButton::new(key, command, skin.theme());
        if command == "restore" {
            button.stance(Stance::Maximised);
        }
        match case.next().unwrap() {
            "rest" => None,
            "hot" => button.non_client(&clock, Look::Under),
            "down" => button.non_client(&clock, Look::Down),
            "off" => button.set_ability(&clock, Ability::Off),
            _ => panic!("unexpected state"),
        };
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let pad = (12. * scale) as usize;
        let (width, height) = (n(2) + 2 * pad, n(3) + 2 * pad);
        let mut bitmap =
            Bitmap::new(&drawing, width as u32, height as u32, scale, Ground::Opaque).unwrap();
        setter.set_scale(scale);
        let m = crate::layout::Measuring {
            measure: &setter,
            text: TextSize::default(),
            scale,
        };
        let w = button.widths(&m).ideal;
        let h = button.height(&m, w);
        assert_eq!(
            ((w * scale).round() as usize, (h * scale).round() as usize),
            (n(2), n(3))
        );
        bitmap
            .draw(|painter| {
                let ground = skin.colour(Token::Card);
                painter.clear(ground);
                let p = Paint {
                    painter,
                    skin: &skin,
                    setter: &setter,
                    clock: &clock,
                    flow: Flow::default(),
                    text: m.text,
                    ground,
                };
                button.paint(&p, Rect::new(12., 12., w, h));
            })
            .unwrap();
        let bytes = bitmap.pixels().unwrap();
        let rgb = |x, y| {
            let p: usize = 4 * (y * width + x);
            [bytes[p + 2], bytes[p + 1], bytes[p]]
        };
        compare(f[1], f[6], |i| rgb(pad + n(4), i));
        compare(f[1], f[7], |i| rgb(i, pad + n(5)));
        samples += 1;
    }
    assert!(samples >= 9 * 4 * 4);
}
