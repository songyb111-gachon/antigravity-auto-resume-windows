//! Gate: what this crate draws is what the C# window draws (maintainer, 2026-12-23: the design a person sees stays as
//! it is). `tests/data/looks.txt` holds pictures the C# sources drew in memory (`src/rust/tools/record_looks.py`); here the
//! same things are drawn and compared pixel by pixel. What is let pass is written down where it is, with the reason.

use car_platform::ui::painter::{Bitmap, Ground, Painter};
use car_platform::ui::text::{Align, Fit, Reading, Setting, Typesetter};
use car_platform::ui::{Colour, Drawing, Point, Rect, to_dips, to_pixels};
use car_ui::layout::Flow;
use car_ui::measure::padding;
use car_ui::paint::{Body, Skin};
use car_ui::theme::{Appearance, Corner, Design, Recipe, Role, TextSize, Theme, Token};

const LOOKS: &str = include_str!("data/looks.txt");

/// The pixels of a run-length list: `BBGGRR` or `BGR`, `*n` after one that is repeated.
fn pixels(list: &str) -> Vec<[u8; 3]> {
    let read = |run: &str| {
        let (colour, count) = run.split_once('*').unwrap_or((run, "1"));
        let digits = colour.len() / 3;
        let channel = |at: usize| {
            let part = &colour[at * digits..(at + 1) * digits];
            u8::from_str_radix(part, 16).unwrap() * if digits == 1 { 17 } else { 1 }
        };
        let colour = [channel(0), channel(1), channel(2)];
        std::iter::repeat_n(colour, count.parse().unwrap())
    };
    list.split(' ').flat_map(read).collect()
}

fn drawn(
    drawing: &Drawing,
    size: (u32, u32),
    scale: f32,
    draw: impl Fn(&Painter<'_>),
) -> Vec<[u8; 3]> {
    let mut made = Bitmap::new(drawing, size.0, size.1, scale, Ground::Opaque).unwrap();
    made.draw(|painter| draw(painter)).unwrap();
    let pixels = made.pixels().unwrap();
    let each = pixels.as_chunks::<4>().0.iter();
    each.map(|&[b, g, r, _]| [b, g, r]).collect()
}

/// How far two pictures are apart: the most steps of any channel, where, and how many pixels are further than `far`.
#[derive(Debug)]
struct Apart {
    most: u8,
    at: usize,
    ours: [u8; 3],
    theirs: [u8; 3],
    far: usize,
}

fn apart(ours: &[[u8; 3]], theirs: &[[u8; 3]], far: u8) -> Apart {
    assert_eq!(ours.len(), theirs.len());
    let mut found = Apart {
        most: 0,
        at: 0,
        ours: ours[0],
        theirs: theirs[0],
        far: 0,
    };
    for (at, (one, other)) in ours.iter().zip(theirs).enumerate() {
        let steps = (0..3).map(|c| one[c].abs_diff(other[c])).max().unwrap();
        found.far += usize::from(steps > far);
        if steps > found.most {
            (found.most, found.at, found.ours, found.theirs) = (steps, at, *one, *other);
        }
    }
    found
}

fn thing(skin: &Skin, painter: &Painter<'_>, what: &str, rect: Rect) {
    let body = |corner, fill, depth| Body {
        corner,
        fill: skin.colour(fill),
        edge: skin.colour(Token::Line),
        depth,
    };
    match what {
        "card" => skin.card(painter, rect),
        "control" => {
            let control = body(Corner::Control, Token::Raised, Some(Recipe::Control));
            skin.body(painter, rect, control);
        }
        "inset" | "well" => skin.well(painter, rect, Corner::Control, false),
        "field" => skin.well(painter, rect, Corner::Control, true),
        "ring" => skin.ring(painter, rect, Corner::Control),
        "bar" | "bar-mirrored" => {
            skin.body(painter, rect, body(Corner::Card, Token::Card, None));
            let flow = match what {
                "bar" => Flow::LeftToRight,
                _ => Flow::RightToLeft,
            };
            let accent = skin.colour(Token::Accent);
            skin.accent_bar(painter, rect, Corner::Card, accent, flow);
        }
        other => panic!("{other}"),
    }
}

#[test]
fn shadows_wells_corners_and_edges_are_the_c_sharp_windows() {
    let drawing = Drawing::new().unwrap();
    let mut wrong = Vec::new();
    for line in LOOKS.lines() {
        let w: Vec<&str> = line.split('\t').collect();
        if w[0] == "words" {
            continue;
        }
        let appearance = match w[1] {
            "dark" => Appearance::Dark,
            _ => Appearance::Light,
        };
        let design = match w[2] {
            "classic" => Design::Classic,
            "plain" => Design::Plain,
            _ => Design::Soft,
        };
        let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
        let scale: f32 = w[4].parse().unwrap();
        let [width, height, margin] = [w[5], w[6], w[7]].map(|n| n.parse::<i32>().unwrap());
        let size = ((width + 2 * margin) as u32, (height + 2 * margin) as u32);
        let dips = |at| to_dips(at, scale);
        let rect = Rect::new(dips(margin), dips(margin), dips(width), dips(height));
        let ground = match w[3] {
            "card" => Token::Canvas,
            _ => Token::Card,
        };
        let ours = drawn(&drawing, size, scale, |painter| {
            painter.clear(skin.colour(ground));
            thing(&skin, painter, w[3], rect);
        });
        let theirs = pixels(w[8]);
        let found = apart(&ours, &theirs, 2);
        println!("{}: {found:?} across {}", w[..8].join(" "), size.0);
        // Where a corner is cut, the pixels its line goes through: GDI+ looks at 32 places of one, Direct2D at 64, and
        // no line of theirs falls quite the same. A few dozen pixels, none further off than this.
        if found.most > 48 {
            wrong.push(format!("{}: {found:?}", w[..8].join(" ")));
        }
        // Everything else - the faces, the straight edges, every shadow - is theirs to two steps.
        let reach = to_pixels(skin.theme().radius(Corner::Card, 1e3) * 2.0, scale);
        for (at, (one, other)) in ours.iter().zip(&theirs).enumerate() {
            let (x, y) = (at as i32 % size.0 as i32, at as i32 / size.0 as i32);
            let from = |at: i32, length: i32| (at - margin).min(margin + length - 1 - at);
            let (across, down) = (from(x, width), from(y, height));
            let cut = (-6..reach).contains(&across) && (-6..reach).contains(&down);
            let steps = (0..3).map(|c| one[c].abs_diff(other[c])).max().unwrap();
            if !cut && steps > 2 {
                let case = w[..8].join(" ");
                wrong.push(format!(
                    "{case} at {across}, {down}: {one:?}, not {other:?}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn colour(hex: &str) -> Colour {
    let value = u32::from_str_radix(&hex[1..], 16).unwrap();
    let [_, r, g, b] = value.to_be_bytes();
    Colour::rgb(r, g, b)
}

/// Whether this Windows has the Leelawadee UI the Thai pictures were drawn in, by the length of its two files. Windows
/// Server, which GitHub's machines run, draws other Thai letters, and there is no C# picture of those to hold ours to.
/// Every other language is compared on every machine.
fn has_the_recorded_thai() -> bool {
    let fonts = std::path::Path::new(&std::env::var_os("WINDIR").unwrap()).join("Fonts");
    [("LeelawUI.ttf", 390_004), ("LeelaUIb.ttf", 324_708)]
        .into_iter()
        .all(|(name, recorded)| {
            let found = std::fs::metadata(fonts.join(name)).map(|file| file.len());
            println!("{name}: {found:?}, {recorded} where the pictures were drawn");
            found.is_ok_and(|length| length == recorded)
        })
}

#[test]
fn letters_are_the_c_sharp_windows() {
    let drawing = Drawing::new().unwrap();
    let thai = has_the_recorded_thai();
    let mut wrong = Vec::new();
    for line in LOOKS.lines() {
        let w: Vec<&str> = line.split('\t').collect();
        if w[0] != "words" || (w[1] == "th" && !thai) {
            continue;
        }
        let case = w[..5].join(" ");
        let (language, scale) = (w[1], w[3].parse::<f32>().unwrap());
        let role = match w[2] {
            "title" => Role::Title,
            _ => Role::Body,
        };
        let [room, wide, high, _ascent, width, height] =
            [w[4], w[9], w[10], w[11], w[12], w[13]].map(|n| n.parse::<i32>().unwrap());
        let reading = match language {
            "ar" => Reading::RightToLeft,
            _ => Reading::LeftToRight,
        };
        let setter = Typesetter::new(&drawing, language, reading);
        setter.set_scale(scale);
        let style = role.style(TextSize::default());
        let setting = |fit, room: i32, around: f32| Setting {
            style,
            fit,
            align: Align::Start,
            room: to_dips(room, scale) - around,
        };
        let line = setter.paragraph(w[8], &Setting::line(style)).unwrap();
        let (before, after) = padding(line.extent().line(), scale);
        let around = before + after;
        // A line stands in the room C# measured for it, a page in the one it was given.
        let words = match room {
            0 => setting(Fit::Line, wide, around),
            _ => setting(Fit::Words, room, around),
        };
        let words = setter.paragraph(w[8], &words).unwrap();
        let extent = words.extent();
        let size = (
            to_pixels(extent.width + around, scale),
            to_pixels(extent.height, scale),
        );
        // C# counts the space a line was broken at; the label is as wide as its room either way.
        let space = to_pixels(
            setter
                .paragraph("n n", &Setting::line(style))
                .unwrap()
                .extent()
                .width,
            scale,
        ) - to_pixels(
            setter
                .paragraph("nn", &Setting::line(style))
                .unwrap()
                .extent()
                .width,
            scale,
        );
        let spare = wide - size.0;
        if size.1 != high || !(spare == 0 || room != 0 && spare == space) {
            wrong.push(format!("{case}: {size:?}, not {:?}", (wide, high)));
        }
        let at = Point::new(to_dips(4, scale) + before, to_dips(2, scale));
        let ours = drawn(&drawing, (width as u32, height as u32), scale, |painter| {
            painter.clear(colour(w[7]));
            painter.text(&words, at, colour(w[6]));
        });
        let found = apart(&ours, &pixels(w[14]), 40);
        // The hinted letters GDI smooths both ways (Segoe UI's titles) are hinted a little otherwise by DirectWrite: up
        // to one pixel in twenty is off by more than 40 steps, at the letters' edges. All others are theirs.
        println!(
            "{case}: {size:?} {found:?} of {} across {width}",
            ours.len()
        );
        if found.far * 100 > ours.len() * 5 {
            wrong.push(format!("{case}: {found:?} of {}", ours.len()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
