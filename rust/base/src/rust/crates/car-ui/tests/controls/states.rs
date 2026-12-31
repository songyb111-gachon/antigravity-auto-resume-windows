//! Every state of every control in every design, theme, scale and letter size, read either way.

use car_platform::ui::painter::{Bitmap, Ground};
use car_platform::ui::{Pixels, Point, Rect, to_dips};
use car_ui::clock::Pace;
use car_ui::layout::Flow;
use car_ui::paint::Body;
use car_ui::theme::{Appearance, Corner, Design, TextSize, Theme, Token};
use std::collections::BTreeMap;

use crate::common::SYSTEM;
use crate::stage::{Kit, Picture, View, cases, draw};

const THEMES: [Appearance; 3] = [
    Appearance::Light,
    Appearance::Dark,
    Appearance::Contrast(SYSTEM),
];

fn all_of(kit: &Kit, view: &View, of: impl Fn(&str) -> bool) -> BTreeMap<String, Picture> {
    let (setter, skin) = (kit.setter(view.language), kit.skin(view));
    cases(view, &setter)
        .into_iter()
        .filter(|(name, _)| of(name))
        .map(|(name, mut scene)| {
            let picture = draw(kit, view, &setter, &skin, &mut scene);
            (name, picture)
        })
        .collect()
}

/// How large the pixels and the letters are, and which way the page is read.
type Room = (f32, f32, &'static str);

/// What every run draws: each design and each theme in one of these, and all three in each.
const SOME: [Room; 3] = [(1.0, 1.0, "ko"), (1.5, 2.25, "ar"), (2.0, 1.0, "ar")];

/// Each with each.
fn all() -> Vec<Room> {
    let mut rooms = Vec::new();
    for scale in [1.0, 1.5, 2.0] {
        for text in [1.0, 2.25] {
            rooms.extend(["ko", "ar"].map(|language| (scale, text, language)));
        }
    }
    rooms
}

/// A design's pictures, one after another: a kit belongs to the thread that made it.
fn every_view(design: Design, rooms: impl Fn(usize) -> Vec<Room>) {
    let kit = Kit::new();
    for (at, appearance) in THEMES.into_iter().enumerate() {
        for (scale, text, language) in rooms(at) {
            let view = View {
                theme: Theme::new(appearance, design, None),
                scale,
                text: TextSize::new(text),
                language,
            };
            check(&kit, &view);
        }
    }
}

/// How far past itself anything draws: the widest shadow of a control.
const PAST: f32 = 15.0;

/// A light that is on, and the version's hint; in high contrast neither.
fn breathes(name: &str, view: &View) -> bool {
    let contrast = matches!(view.theme.appearance(), Appearance::Contrast(_));
    let on = !name.contains("paused") && !name.contains("idle");
    !contrast && ((name.starts_with("light") && on) || name == "pill-nudged")
}

/// Which states of a control the C# window draws alike: with depth, without it, and in high contrast, as its own code
/// drew them at 150 %. States between two `|` look the same, and no other two do.
const ALIKE: [(&str, [&str; 3]); 11] = [
    (
        "button-plain-s button-danger-s",
        [
            "rest|hot|down|off|ring",
            "rest hot|down|off|ring",
            "rest hot down|off|ring",
        ],
    ),
    (
        "button-primary-s",
        [
            "rest|hot|down|off|ring",
            "rest|hot|down|off|ring",
            "rest hot down|off|ring",
        ],
    ),
    (
        "switch-off",
        [
            "rest|hot|down|off|ring|half",
            "rest|hot|down|off|ring|half",
            "rest hot|down|off|ring",
        ],
    ),
    (
        "switch-on",
        [
            "rest|hot|down|off|ring",
            "rest|hot|down|off|ring",
            "rest hot|down|off|ring",
        ],
    ),
    (
        "check-off check-on",
        [
            "rest|hot|down|off|ring",
            "rest|hot|down|off|ring",
            "rest hot down|off|ring",
        ],
    ),
    (
        "link tab-off section-off",
        [
            "rest|hot|down|ring",
            "rest|hot|down|ring",
            "rest|hot down|ring",
        ],
    ),
    (
        "choice-off",
        ["rest|hot|ring", "rest hot|ring", "rest hot|ring"],
    ),
    (
        "choice-on",
        ["rest hot|ring", "rest hot|ring", "rest hot|ring"],
    ),
    (
        "icon-close icon-restore",
        [
            "rest|hot|down|off",
            "rest|hot|down|off",
            "rest|hot down|off",
        ],
    ),
    (
        "number",
        [
            "rest|more-hot|more-down|less-hot|less-down|off|ring",
            "rest|more-hot more-down|less-hot less-down|off|ring",
            "rest more-hot more-down less-hot less-down|off|ring",
        ],
    ),
    (
        "tab-on section-on",
        [
            "rest hot down|ring",
            "rest hot down|ring",
            "rest hot down|ring",
        ],
    ),
];

fn check(kit: &Kit, view: &View) {
    let pictures = all_of(kit, view, |_| true);
    let again = all_of(kit, view, |_| true);
    let what = format!(
        "{:?} {:?} {} text {:?} {}",
        view.theme.design(),
        view.theme.appearance(),
        view.scale,
        view.text,
        view.language
    );
    let past = (PAST * view.scale).ceil() as i32;
    for (name, picture) in &pictures {
        assert!(
            picture.pixels == again[name].pixels,
            "{what} {name}: two runs differ"
        );
        // Only a light that breathes, and the sweep and the glide a case stands in the middle of, want another frame.
        let wanted = if name.ends_with("half") || name.starts_with("sweep") {
            Pace::Frame
        } else if breathes(name, view) {
            Pace::Breath
        } else {
            Pace::Still
        };
        assert_eq!(picture.pace, wanted, "{what} {name}");
        let Pixels { x, y, w, h } = picture.control;
        let around = |at: i32, size: i32, most: usize| {
            (at - past).max(0) as usize..((at + size + past) as usize).min(most)
        };
        let (columns, rows) = (around(x, w, picture.width), around(y, h, picture.height()));
        let bare = picture.pixels[..4].repeat(picture.width);
        let mut drawn = false;
        for (row, line) in picture.pixels.chunks_exact(bare.len()).enumerate() {
            if line == bare {
                continue;
            }
            drawn = true;
            let beside = columns.start * 4..columns.end * 4;
            assert!(
                rows.contains(&row)
                    && line[..beside.start] == bare[..beside.start]
                    && line[beside.end..] == bare[beside.end..],
                "{what} {name}: drawn in row {row}, outside itself"
            );
        }
        assert!(drawn, "{what} {name}: nothing is drawn");
    }
    let kind = match (view.theme.appearance(), view.theme.design()) {
        (Appearance::Contrast(_), _) => 2,
        (_, Design::Soft) => 0,
        _ => 1,
    };
    for (families, looks) in ALIKE {
        // Which look each state has: states that share one are drawn alike, and no other two are.
        let looks: Vec<(usize, &str)> = looks[kind]
            .split('|')
            .enumerate()
            .flat_map(|(look, states)| states.split(' ').map(move |state| (look, state)))
            .collect();
        for family in families.split(' ') {
            let of = |state: &str| &pictures[&format!("{family}-{state}")].pixels;
            for (at, (look, one)) in looks.iter().enumerate() {
                for (other_look, other) in &looks[at + 1..] {
                    assert_eq!(
                        of(one) == of(other),
                        look == other_look,
                        "{what} {family}: {one} and {other}"
                    );
                }
            }
        }
    }
    for name in pictures.keys().filter(|name| name.ends_with("-busy")) {
        let off = name.replace("-busy", "-off");
        assert!(
            pictures[name].pixels == pictures[&off].pixels,
            "{what} {name}: a call that lasts is not drawn as off"
        );
    }
}

#[test]
fn every_state_is_one_picture_in_the_soft_design() {
    every_view(Design::Soft, |at| vec![SOME[at]]);
}

#[test]
fn every_state_is_one_picture_in_the_classic_design() {
    every_view(Design::Classic, |at| vec![SOME[(at + 1) % SOME.len()]]);
}

#[test]
fn every_state_is_one_picture_in_the_plain_design() {
    every_view(Design::Plain, |at| vec![SOME[(at + 2) % SOME.len()]]);
}

/// The whole of it, seven minutes long: `cargo test -p car-ui --test controls -- --ignored every_room`.
#[test]
#[ignore = "minutes long: every design and theme at every scale and letter size, read both ways"]
fn every_state_is_one_picture_in_every_room() {
    std::thread::scope(|threads| {
        for design in [Design::Soft, Design::Classic, Design::Plain] {
            threads.spawn(move || every_view(design, |_| all()));
        }
    });
}

/// How far a pixel of an edge may be from the one across: it is anti-aliased from the left, an eighth of a step at most.
const TURNED: u8 = 32;

/// What is looked at from the other side.
const MIRRORED: [&str; 11] = [
    "bar-1",
    "bar-40",
    "check-on-rest",
    "choice-off-rest",
    "choice-on-rest",
    "meter-55",
    "section-off-hot",
    "section-on-rest",
    "switch-off-down",
    "switch-off-rest",
    "switch-on-rest",
];

/// `rect` of a picture, its columns from the right if `turned`.
fn cut(picture: &Picture, rect: Pixels, turned: bool) -> Vec<[u8; 3]> {
    let mut cut = Vec::new();
    for y in rect.y..rect.y + rect.h {
        for x in 0..rect.w {
            let x = if turned { rect.w - 1 - x } else { x };
            cut.push(picture.at(rect.x + x, y));
        }
    }
    cut
}

/// Soft.SwitchLive moves the knob inside the track. Neither the track nor its anti-aliased edge is
/// reflected. Draw the C# on-state geometry independently, at the two positions Mirror.X gives it.
fn on_track(kit: &Kit, view: &View, area: Pixels, mirrored: bool) -> Vec<[u8; 3]> {
    let skin = kit.skin(view);
    let scale = view.scale;
    let mut bitmap = Bitmap::new(
        &kit.drawing,
        (area.x + area.w + 1) as u32,
        (area.y + area.h + 1) as u32,
        scale,
        Ground::Opaque,
    )
    .unwrap();
    bitmap
        .draw(|painter| {
            painter.clear(skin.colour(Token::Card));
            let height = (22.0 * scale).round_ties_even() as i32;
            let track = Pixels::new(area.x, area.y + (area.h - height) / 2, area.w, height);
            let accent = skin.colour(Token::Accent);
            skin.body(
                painter,
                Rect::new(
                    to_dips(track.x, scale),
                    to_dips(track.y, scale),
                    to_dips(track.w, scale),
                    to_dips(track.h, scale),
                ),
                Body {
                    corner: Corner::Round,
                    fill: accent,
                    edge: accent,
                    depth: None,
                },
            );
            // 16 DIP knob, 3 DIP inset at the on end.
            let x = to_dips(area.x, scale)
                + if mirrored {
                    11.0
                } else {
                    to_dips(area.w, scale) - 11.0
                };
            let y = to_dips(track.y, scale) + to_dips(height, scale) / 2.0;
            painter.fill_circle(Point::new(x, y), 8.0, skin.colour(Token::OnAccent));
        })
        .unwrap();
    let picture = Picture {
        width: bitmap.size().0 as usize,
        pixels: bitmap.pixels().unwrap(),
        control: area,
        pace: Pace::Still,
    };
    cut(&picture, area, false)
}

#[test]
fn read_from_the_right_a_control_is_its_mirror_image() {
    // Without depth: a shadow falls to the lower right whichever way the page is read.
    let kit = Kit::new();
    let mut found = Vec::new();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let view = |language| View {
            theme: Theme::new(Appearance::Light, Design::Plain, None),
            scale,
            text: TextSize::new(1.0),
            language,
        };
        let [left, right] = ["en", "ar"]
            .map(|language| all_of(&kit, &view(language), |name| MIRRORED.contains(&name)));
        assert_eq!(Flow::of("ar"), Flow::RightToLeft);
        // The case, and how much of it from its start has no words in it.
        for (name, wide) in [
            ("switch-off-rest", 40.0),
            ("switch-on-rest", 40.0),
            ("switch-off-down", 40.0),
            ("choice-off-rest", 11.0),
            ("choice-on-rest", 11.0),
            ("meter-55", 119.0),
            ("section-on-rest", 14.0),
            ("section-off-hot", 14.0),
        ] {
            let (one, other) = (&left[name], &right[name]);
            assert_eq!(one.control.w, other.control.w);
            let wide = (wide * scale) as i32;
            let mut from = one.control;
            from.w = wide;
            let mut to = other.control;
            if name.starts_with("meter") {
                // Its last pixel each way is free, on the right in both.
                to.w -= 1;
                from.w = to.w;
            }
            to.x += to.w - from.w;
            to.w = from.w;
            // Mirror.Box moves the radio mark (checked below), leaving the card itself where it
            // was. Compare both edges in their original direction, including every corner pixel.
            if name.starts_with("choice") {
                for offset in [0, one.control.w - wide] {
                    let edge = |picture: &Picture| {
                        let mut area = picture.control;
                        area.x += offset;
                        area.w = wide;
                        cut(picture, area, false)
                    };
                    assert!(edge(one) == edge(other), "{name} edge {offset} at {scale}");
                }
                continue;
            }
            if name == "switch-on-rest" {
                for (picture, area, mirrored) in [(one, from, false), (other, to, true)] {
                    let expected = on_track(&kit, &view("en"), area, mirrored);
                    assert!(
                        cut(picture, area, false) == expected,
                        "{name} at {scale}, mirrored {mirrored}"
                    );
                }
                continue;
            }
            let apart = cut(one, from, false)
                .into_iter()
                .zip(cut(other, to, true))
                .filter(|(a, b)| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > TURNED))
                .collect::<Vec<_>>();
            if !apart.is_empty() {
                found.push(format!("{name} at {scale}: {apart:?}"));
            }
        }
        // What the C# window draws half a pixel right is so on both sides: it is a mirror image a pixel over.
        for (name, wide, from, tall) in [
            ("choice-off-rest", 21.0, 11.5, 34.0),
            ("choice-on-rest", 21.0, 11.5, 34.0),
            ("bar-40", 184.0, 8.0, 10.0),
            ("bar-1", 184.0, 8.0, 10.0),
        ] {
            let (one, other) = (&left[name], &right[name]);
            let long = |length: f32| (length * scale).round() as i32;
            let (Pixels { x, y, .. }, to) = (one.control, other.control);
            let (wide, from) = (long(wide), long(from));
            let one = cut(one, Pixels::new(x + from, y, wide, long(tall)), false);
            let end = to.x + to.w - from - wide + 1;
            let other = cut(other, Pixels::new(end, to.y, wide, long(tall)), true);
            let apart = one
                .into_iter()
                .zip(other)
                .filter(|(a, b)| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > TURNED))
                .collect::<Vec<_>>();
            if !apart.is_empty() {
                found.push(format!("{name} at {scale}: {apart:?}"));
            }
        }
        // A tick is a letter: it is not turned round.
        let box_of = |picture: &Picture, at_end: bool| {
            let side = (18.0 * scale).round_ties_even() as i32;
            let Pixels { x, y, w, h } = picture.control;
            let x = if at_end { x + w - side } else { x };
            Pixels::new(x, y + (h - side) / 2, side, side)
        };
        let (one, other) = (&left["check-on-rest"], &right["check-on-rest"]);
        assert!(
            cut(one, box_of(one, false), false) == cut(other, box_of(other, true), false),
            "the tick at {scale}"
        );
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}
