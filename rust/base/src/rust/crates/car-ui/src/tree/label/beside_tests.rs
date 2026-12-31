//! tests/test_edition_label.py QuietEditionTests, on the label itself. English words: their letters stand on the
//! baseline, and one that hangs below it would be the lowest ink.
use super::*;
use crate::{
    clock::{Clock, Motion},
    paint::Skin,
    theme::{Appearance, Design, Role, SystemColours, Theme},
    tree::{Label, Widget},
};
use car_platform::ui::{
    Colour, Drawing,
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter, Weight},
};

const VERSION: &str = "v0.6.29-beta.2";

fn system() -> Appearance {
    Appearance::Contrast(SystemColours {
        window: Colour::rgb(0, 0, 0),
        window_text: Colour::rgb(255, 255, 255),
        window_frame: Colour::rgb(120, 210, 120),
        control: Colour::rgb(1, 2, 3),
        grey_text: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(5, 5, 5),
    })
}

struct Picture {
    wide: usize,
    pixels: Vec<[i32; 3]>,
    ground: [i32; 3],
}

fn part(colour: Colour) -> [i32; 3] {
    [colour.r, colour.g, colour.b].map(i32::from)
}

fn far(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).map(|c| (a[c] - b[c]).abs()).sum()
}

impl Picture {
    fn column(&self, x: usize) -> impl Iterator<Item = (usize, [i32; 3])> {
        self.pixels[x..]
            .iter()
            .copied()
            .step_by(self.wide)
            .enumerate()
    }
    /// The lowest row with ink of `ink` in these columns, and the pixel farthest from the ground there.
    fn read(&self, columns: std::ops::Range<usize>, ink: Colour) -> (usize, [i32; 3]) {
        let least = far(part(ink), self.ground) / 2;
        let (mut low, mut most) = (0, self.ground);
        for (y, pixel) in columns.flat_map(|x| self.column(x)) {
            if far(pixel, self.ground) >= least {
                low = low.max(y);
            }
            if far(pixel, self.ground) > far(most, self.ground) {
                most = pixel;
            }
        }
        (low, most)
    }
}

struct Stage {
    drawing: Drawing,
    setter: Typesetter,
    flow: Flow,
    scale: f32,
    text: TextSize,
}

impl Stage {
    fn new(locale: &str, scale: f32, text: f32) -> Self {
        let (drawing, flow) = (Drawing::new().unwrap(), Flow::of(locale));
        let reading = match flow {
            Flow::LeftToRight => Reading::LeftToRight,
            Flow::RightToLeft => Reading::RightToLeft,
        };
        let setter = Typesetter::new(&drawing, locale, reading);
        setter.set_scale(scale);
        Self {
            drawing,
            setter,
            flow,
            scale,
            text: TextSize::new(text),
        }
    }
    fn measuring(&self) -> Measuring<'_> {
        Measuring {
            measure: &self.setter,
            text: self.text,
            scale: self.scale,
        }
    }
    fn draw(&self, label: &Label, theme: &Theme, width: f32) -> Picture {
        let skin = Skin::new(&self.drawing, theme.clone());
        let (w, h) = (
            to_pixels(width, self.scale),
            self.measuring().up(label.height(&self.measuring(), width)),
        );
        let ground = skin.colour(Token::Card);
        let clock = Clock::new(Motion::Nothing);
        let mut to = Bitmap::new(
            &self.drawing,
            w as u32,
            h as u32,
            self.scale,
            Ground::Opaque,
        )
        .unwrap();
        to.draw(|painter| {
            painter.clear(ground);
            label.paint(
                &Paint {
                    painter,
                    skin: &skin,
                    setter: &self.setter,
                    clock: &clock,
                    flow: self.flow,
                    text: self.text,
                    ground,
                },
                Rect::new(0., 0., width, to_dips(h, self.scale)),
            )
        })
        .unwrap();
        let bytes = to.pixels().unwrap();
        let each = bytes.as_chunks::<4>().0.iter();
        Picture {
            wide: w as usize,
            pixels: each.map(|&[b, g, r, _]| [r, g, b].map(i32::from)).collect(),
            ground: part(ground),
        }
    }
}

fn labels(word: &str) -> (Label, Label) {
    let plain = Label::new(VERSION, Role::Body, Token::Ink);
    let mut both = plain.clone();
    assert_eq!(both.set_beside(VERSION, Some(word)), Some(Change::Size));
    (plain, both)
}

#[test]
fn the_word_is_small_quiet_and_on_the_numbers_baseline_and_the_number_is_as_it_was() {
    for (scale, text) in [(1., 1.), (1.25, 1.), (1.5, 1.), (2., 1.), (1., 2.25)] {
        for locale in ["en", "ar"] {
            let stage = Stage::new(locale, scale, text);
            let m = stage.measuring();
            for word in ["Advanced", "Advanced - not loaded"] {
                let (plain, both) = labels(word);
                let at = both.arranged(m.measure, m.text, scale).unwrap();
                let (small, body) = (both.aside(m.text), Role::Body.style(m.text));
                assert_eq!(small.size, (body.size * 0.5625).max(9. * m.text.factor()));
                assert!(small.size < body.size && small.weight == Weight::Regular);
                let width = to_dips(m.up(both.widths(&m).ideal), scale);
                assert!((width - at.side_by_side()).abs() < 1.01 / scale);
                assert_eq!(both.height(&m, width), plain.height(&m, width));
                for design in Design::ALL {
                    for appearance in [Appearance::Light, Appearance::Dark, system()] {
                        let theme = Theme::new(appearance, design, None);
                        let told = format!("{scale} {text} {locale} {word} {theme:?}");
                        let drawn = stage.draw(&both, &theme, width);
                        let before = stage.draw(&plain, &theme, width);
                        let edge = to_pixels(at.from, scale) as usize;
                        // The number's columns, and the word's with the space between them.
                        let (number, small) = match stage.flow {
                            Flow::LeftToRight => (0..edge, edge..drawn.wide),
                            Flow::RightToLeft => (
                                drawn.wide - edge..drawn.wide,
                                0..drawn.wide - to_pixels(at.whole, scale) as usize,
                            ),
                        };
                        for x in number.clone() {
                            assert!(drawn.column(x).eq(before.column(x)), "{told}: {x}");
                        }
                        let ink = theme.colour(Token::Ink);
                        let quiet = theme.colour(Token::Secondary);
                        let (low, _) = drawn.read(number, ink);
                        let (line, tone) = drawn.read(small, quiet);
                        assert_eq!(line, low, "{told}");
                        assert!(far(tone, part(quiet)) <= 24, "{told}: {tone:?} {quiet:?}");
                        if ink != quiet {
                            assert!(far(tone, part(ink)) > far(tone, part(quiet)), "{told}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn one_line_is_read_and_a_new_text_is_the_label_it_was() {
    let (plain, mut both) = labels("Advanced");
    assert_eq!(both.name(), "v0.6.29-beta.2 Advanced");
    assert_eq!(both.runs(), Some((VERSION, "Advanced")));
    assert_eq!(both.set_beside(VERSION, Some("Advanced")), None);
    for none in [None, Some("")] {
        let mut alone = both.clone();
        assert_eq!(alone.set_beside(VERSION, none), Some(Change::Size));
        assert_eq!(alone, plain);
        assert_eq!(alone.set_text(VERSION), None);
    }
    let whole = both.name().to_owned();
    assert_eq!(both.set_text(&whole), Some(Change::Size));
    assert_eq!(both, Label::new(whole, Role::Body, Token::Ink));
}

#[test]
fn a_word_with_no_room_beside_the_number_goes_on_under_it() {
    for locale in ["en", "ar"] {
        let stage = Stage::new(locale, 1.5, 1.);
        let m = stage.measuring();
        let (plain, both) = labels("Advanced - not loaded");
        let one = plain.height(&m, 1000.);
        let widths = both.widths(&m);
        assert!(widths.least < widths.ideal);
        assert_eq!(both.height(&m, widths.ideal), one);
        let least = to_dips(m.up(widths.least), 1.5);
        assert!(both.height(&m, least) > one);
        let theme = Theme::new(Appearance::Light, Design::Soft, None);
        let drawn = stage.draw(&both, &theme, least);
        let (low, _) = drawn.read(0..drawn.wide, theme.colour(Token::Secondary));
        assert!(low > to_pixels(one, 1.5) as usize, "{locale}");
    }
}
