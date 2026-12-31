use super::*;
use crate::ui::edge::rim::tests::Brand;
use crate::ui::painter::{Bitmap, Ground};

const ALL: [Button; 3] = [Button::Minimise, Button::Maximise, Button::Close];

fn tints() -> Tints {
    Tints {
        muted: Colour::rgb(90, 100, 110),
        ink: Colour::rgb(20, 24, 30),
        inset: Colour::rgb(226, 230, 236),
        line: Colour::rgb(200, 205, 212),
        danger: Colour::rgb(200, 40, 50),
        on_accent: Colour::rgb(255, 255, 255),
        contrast: None,
    }
}

#[test]
fn the_buttons_have_the_brands_measures() {
    let of = |name: &str| car_brand::scale::LAYOUT.at(name).f() as f32;
    let brand = [
        "caption_button_w",
        "caption_button_h",
        "caption_gap",
        "caption_inset_top",
        "caption_inset_end",
        "caption_glyph",
        "caption_glyph_corner",
    ]
    .map(of);
    let ours = [WIDTH, HEIGHT, GAP, INSET.0, INSET.1, GLYPH, GLYPH_CORNER];
    assert_eq!(ours, brand);
    assert_eq!(STROKE, car_brand::scale::CAPTION_STROKE.f() as f32);
}

/// The C# rounds a half to the even number: at 125 % a button is 42 by 32 pixels, 12 in from its card, not 43, 33 and 13.
#[test]
fn the_buttons_stand_where_todays_do() {
    let card = Pixels::new(20, 20, 1210, 95);
    let at = |mirrored, dots| {
        places(&ALL, card, mirrored, Dpi::new(dots))
            .into_iter()
            .map(|(_, at)| at)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        at(false, 120),
        [1082, 1129, 1176].map(|x| Pixels::new(x, 32, 42, 32))
    );
    assert_eq!(
        at(true, 120),
        [126, 79, 32].map(|x| Pixels::new(x, 32, 42, 32))
    );
    assert_eq!(
        at(false, 144),
        [1050, 1107, 1164].map(|x| Pixels::new(x, 35, 51, 39))
    );
    let close = places(&[Button::Close], card, false, Dpi::new(120));
    assert_eq!(close, [(Button::Close, Pixels::new(1176, 32, 42, 32))]);
}

#[test]
fn a_button_has_a_body_only_under_the_pointer_and_close_is_red() {
    let tints = tints();
    let face = |button, look| Face::of(button, look, true, &tints);
    for button in ALL {
        let rest = face(button, Look::Rest);
        assert_eq!(
            (rest.fill.a, rest.line.a, rest.ink, rest.well),
            (0, 0, tints.muted, false)
        );
        let off = Face::of(button, Look::Down, false, &tints);
        assert_eq!((off.fill.a, off.ink), (0, tints.muted.at(0.43)));
    }
    let under = face(Button::Maximise, Look::Under);
    assert_eq!(
        (under.fill, under.line, under.ink, under.well),
        (tints.inset, tints.inset, tints.ink, true)
    );
    assert_eq!(face(Button::Maximise, Look::Down).line, tints.line);
    let red = face(Button::Close, Look::Under);
    assert_eq!(
        (red.fill, red.ink, red.well),
        (tints.danger, tints.on_accent, false)
    );
    // 15 % of the way to ink: 200 to 20, 40 to 24, 50 to 30.
    assert_eq!(
        face(Button::Close, Look::Down).fill,
        Colour::rgb(173, 38, 47)
    );
}

#[test]
fn in_high_contrast_a_button_is_in_the_persons_colours() {
    let own = Contrast {
        text: Colour::rgb(255, 255, 255),
        grey: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(0, 0, 0),
    };
    let tints = Tints {
        contrast: Some(own),
        ..tints()
    };
    let close = Face::of(Button::Close, Look::Down, true, &tints);
    assert_eq!(
        (close.fill, close.ink, close.well),
        (own.highlight, own.highlight_text, false)
    );
    assert_eq!(
        Face::of(Button::Close, Look::Rest, true, &tints).ink,
        own.text
    );
    assert_eq!(
        Face::of(Button::Minimise, Look::Rest, false, &tints).ink,
        own.grey
    );
}

/// Each glyph's ink: how far it reaches in the button, and in which of its pixels there is none.
#[test]
fn the_glyphs_are_drawn_where_todays_are() {
    let drawing = Drawing::new().unwrap();
    for dots in [96, 120, 144, 192] {
        let dpi = Dpi::new(dots);
        let (w, h) = (dpi.pixels(WIDTH), dpi.pixels(HEIGHT));
        let ink = |button, restores| {
            let at = Pixels::new(0, 0, w, h);
            let glyph = Glyph::new(&drawing, button, restores, at, dpi, &Brand(0.6)).unwrap();
            let mut bitmap =
                Bitmap::new(&drawing, w as u32, h as u32, dpi.scale(), Ground::Clear).unwrap();
            bitmap
                .draw(|paint| {
                    paint.clear(Colour::default());
                    glyph.draw(paint, Colour::rgb(0, 0, 0));
                })
                .unwrap();
            let pixels = bitmap.pixels().unwrap();
            move |x: f32, y: f32| {
                // The box starts on the pixel the C# starts it on.
                let start =
                    |length: i32| ((length as f32 - 10.0 * dpi.scale()) / 2.0).round_ties_even();
                let (x, y) = (start(w) + x * dpi.scale(), start(h) + y * dpi.scale());
                pixels[((y as i32 * w + x as i32) * 4 + 3) as usize]
            }
        };
        let minimise = ink(Button::Minimise, false);
        assert!(minimise(5.0, 5.5) > 150 && minimise(5.0, 3.0) == 0 && minimise(5.0, 8.0) == 0);
        let close = ink(Button::Close, false);
        assert!(close(5.0, 5.0) > 150 && close(5.0, 1.5) == 0 && close(1.5, 5.0) == 0);
        let whole = ink(Button::Maximise, false);
        assert!(whole(5.0, 0.7) > 60 && whole(0.7, 5.0) > 60 && whole(5.0, 5.0) == 0);
        assert!(
            whole(0.2, 0.2) < whole(5.0, 0.7),
            "its corners are round at {dots}"
        );
        let two = ink(Button::Maximise, true);
        assert!(
            two(4.0, 5.0) == 0 && two(6.0, 0.7) > 60 && two(9.3, 4.0) > 60 && two(4.0, 2.4) > 60
        );
    }
}
