//! What the C# window draws, beside what is drawn here.
//!
//! `data/controls-of-the-c-sharp-window.txt` was read off the C# controls themselves, drawn into pictures by the window's
//! own code: for each control in each state its size, and the colours along one column and one row of it that no letter
//! touches, from twelve DIPs outside its edge. Here each of these pixels has to be there. Two things are another
//! program's: how an edge is anti-aliased (GDI+ knows quarters of a pixel), and how wide and tall letters are, which
//! moves what stands after them by as much.

use std::collections::BTreeMap;

use car_platform::ui::{Colour, Pixels};
use car_ui::paint::Skin;
use car_ui::theme::{Appearance, Design, SystemColours, TextSize, Theme, Token};

use crate::stage::{Kit, Picture, View, cases, draw};

const REFERENCE: &str = include_str!("../data/controls-of-the-c-sharp-window.txt");

/// How far a colour may be from the C# one, of 255: what two programs' blending rounds differently.
const APART: i32 = 3;
/// And at an edge: how much of the step between the colours that meet there. Half a pixel's shift is more.
fn edge(case: &str) -> f32 {
    match case {
        // The ends of its two strokes, at 100 %.
        case if case.starts_with("icon-close") => 0.47,
        _ => 0.43,
    }
}

/// How many pixels GDI's letters may make a control wider or narrower than DirectWrite's, and its lines taller or lower.
fn letters(case: &str) -> (i32, i32) {
    match case {
        // Its word is semibold: GDI rounds each of its eight letters up to whole pixels.
        case if case.starts_with("tab") => (6, 1),
        case if case.starts_with("choice") => (0, 2),
        _ => (3, 1),
    }
}

/// The one line that breaks elsewhere: at 200 % GDI's wider letters need a third line for the sentence under a choice.
const BREAKS: (&str, i32) = ("soft-light-200 choice", 32);

/// The high-contrast colours the reference was drawn in.
pub const PLAIN: SystemColours = SystemColours {
    window: Colour::rgb(0xFF, 0xFF, 0xFF),
    window_text: Colour::rgb(0, 0, 0),
    window_frame: Colour::rgb(0x64, 0x64, 0x64),
    control: Colour::rgb(0xF0, 0xF0, 0xF0),
    grey_text: Colour::rgb(0x6D, 0x6D, 0x6D),
    highlight: Colour::rgb(0x00, 0x78, 0xD4),
    highlight_text: Colour::rgb(0xFF, 0xFF, 0xFF),
};

struct Case {
    size: (i32, i32),
    /// Which column (from the end where it is below nought) and which row were read.
    at: (i32, i32),
    column: Vec<[u8; 3]>,
    row: Vec<[u8; 3]>,
}

fn colours(runs: &str) -> Vec<[u8; 3]> {
    let mut all = Vec::new();
    for run in runs.split_whitespace() {
        let (colour, times) = run.split_once('*').unwrap_or((run, "1"));
        let colour = u32::from_str_radix(colour, 16).unwrap().to_be_bytes();
        let colour = [colour[1], colour[2], colour[3]];
        all.extend(std::iter::repeat_n(colour, times.parse().unwrap()));
    }
    all
}

/// The reference, view by view.
fn reference() -> BTreeMap<&'static str, BTreeMap<&'static str, Case>> {
    let mut views: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
    for line in REFERENCE.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let number = |at: usize| fields[at].parse().unwrap();
        let case = Case {
            size: (number(2), number(3)),
            at: (number(4), number(5)),
            column: colours(fields[6]),
            row: colours(fields[7]),
        };
        views.entry(fields[0]).or_default().insert(fields[1], case);
    }
    views
}

fn view(name: &str) -> View {
    let parts: Vec<_> = name.split('-').collect();
    let appearance = match parts[1] {
        "light" => Appearance::Light,
        "dark" => Appearance::Dark,
        _ => Appearance::Contrast(PLAIN),
    };
    View {
        theme: Theme::new(appearance, Design::named(parts[0]).unwrap(), None),
        scale: parts[2].parse::<f32>().unwrap() / 100.0,
        text: TextSize::new(1.0),
        language: "en",
    }
}

/// How far, of 255, `wanted` is from the colours of `ours`: nothing where it lies between them.
fn off(ours: &[[u8; 3]], wanted: [u8; 3]) -> i32 {
    (0..3)
        .map(|part| {
            let values = ours.iter().map(|colour| i32::from(colour[part]));
            let (least, most) = (values.clone().min().unwrap(), values.max().unwrap());
            let wanted = i32::from(wanted[part]);
            (least - wanted).max(wanted - most).max(0)
        })
        .max()
        .unwrap()
}

/// How far off pixel `at` of the reference may be: hardly at all in a plain, and a part of the step at an edge.
fn most(theirs: &[[u8; 3]], at: usize, edge: f32) -> i32 {
    let near = &theirs[at.saturating_sub(4)..(at + 5).min(theirs.len())];
    let step = (0..3)
        .map(|part| {
            let values = near.iter().map(|colour| i32::from(colour[part]));
            values.clone().max().unwrap() - values.min().unwrap()
        })
        .max()
        .unwrap();
    APART + (step as f32 * edge) as i32
}

/// The pixels along the column and the row the reference read.
fn along(picture: &Picture, case: &Case, scale: f32) -> (Vec<[u8; 3]>, Vec<[u8; 3]>) {
    let over = (12.0 * scale) as i32;
    let Pixels { x, y, w, h } = picture.control;
    let across = x + case.at.0 + if case.at.0 < 0 { w } else { 0 };
    let column = (y - over..y + h + over).map(|row| picture.at(across, row));
    // The middle of a control that is a pixel taller is that much lower.
    let row = y + if case.at.1 == case.size.1 / 2 {
        h / 2
    } else {
        case.at.1
    };
    let long = case.row.len() as i32;
    let row = (x - over..x - over + long).map(|column| picture.at(column, row));
    (column.collect(), row.collect())
}

/// What is not as it is in the C# window: the size, or a pixel.
fn differences(name: &str, case: &Case, picture: &Picture, scale: f32) -> Vec<String> {
    let mut found = Vec::new();
    let Pixels { w, h, .. } = picture.control;
    let (wide, tall) = (w - case.size.0, h - case.size.1);
    let (most_wide, most_tall) = letters(name.split_once(' ').unwrap().1);
    let breaks = name.starts_with(BREAKS.0) && tall == -BREAKS.1;
    if wide.abs() > most_wide || (tall.abs() > most_tall && !breaks) {
        found.push(format!("{name}: {w} by {h}, not {:?}", case.size));
    }
    let (column, row) = along(picture, case, scale);
    let edge = edge(name.split_once(' ').unwrap().1);
    for (ours, theirs, line) in [(column, &case.column, "column"), (row, &case.row, "row")] {
        // A taller control is compared from its top as far as its middle, and from its bottom up to it.
        let given = ours.len() as i32 - theirs.len() as i32;
        // Pixel by pixel, but where the letters make it a pixel taller: then what is round is another round, and each
        // pixel is to be found within one of its place.
        let round = given != 0 || (tall != 0 && name.contains(" pill"));
        let near = usize::from(round);
        for (at, wanted) in theirs.iter().enumerate() {
            let there = if at * 2 > theirs.len() { given } else { 0 };
            let there = (at as i32 + there).clamp(0, ours.len() as i32 - 1) as usize;
            let around = there.saturating_sub(near)..(there + near + 1).min(ours.len());
            let off = off(&ours[around], *wanted);
            if off > most(theirs, at, edge) {
                found.push(format!(
                    "{name}: {line} {at}: {wanted:?} is {:?}, {off} off",
                    ours[there]
                ));
            }
        }
    }
    found
}

/// Soft.SwitchLive and ChoiceCard.OnPaint move the mark's box, then draw it facing the
/// same way. At 150 % both moves are whole pixels. Read the C# samples in their original
/// order at the new position. Plain has no shadow to move into or out of.
#[test]
fn the_c_sharp_knob_and_radio_mark_stand_at_the_right_to_left_positions() {
    let kit = Kit::new();
    let samples = reference();
    for name in ["plain-light-150", "plain-dark-150"] {
        let view = View {
            language: "ar",
            ..view(name)
        };
        let setter = kit.setter(view.language);
        let skin = kit.skin(&view);
        let mut scenes: BTreeMap<_, _> = cases(&view, &setter).into_iter().collect();
        // The mark and a DIP or two on each side.
        for (control, span) in [
            ("switch-on-rest", 20..38),
            ("choice-on-rest", 12..32),
            ("choice-off-rest", 12..32),
        ] {
            let case = &samples[name][control];
            let picture = draw(
                &kit,
                &view,
                &setter,
                &skin,
                scenes.get_mut(control).unwrap(),
            );
            let at = picture.control;
            let pixels = |dips| car_platform::ui::to_pixels(dips as f32, view.scale);
            // Mirror the span in the whole control, including the switch's label.
            let shift = at.w - pixels(span.start) - pixels(span.end);
            for x in pixels(span.start)..pixels(span.end) {
                let sample = (pixels(12) + x) as usize;
                let pixel = picture.at(at.x + x + shift, at.y + case.at.1);
                assert!(
                    off(&[pixel], case.row[sample]) <= most(&case.row, sample, edge(control)),
                    "{name} {control} column {x}: expected {:?}, got {pixel:?}",
                    case.row[sample]
                );
            }
        }
    }
}

/// The version's face was a control's when the C# one was read; since 2026-12-27 it is the cards' (`pill::FACE`): that much
/// lower inside its edge, and all else as it was read.
fn faced_as_the_cards(case: &mut Case, skin: &Skin, scale: f32) {
    let parts = |c: Colour| [c.r, c.g, c.b].map(i32::from);
    let (was, is) = (
        parts(skin.colour(Token::Raised)),
        parts(skin.colour(Token::Card)),
    );
    let start = car_platform::ui::to_pixels(12., scale) as usize + 1;
    for (line, long) in [
        (&mut case.column, case.size.1),
        (&mut case.row, case.size.0),
    ] {
        // A row is read only as far as no letter stands in it.
        let end = (start + long as usize - 2).min(line.len());
        // Only the bare face: at its round ends the ground and the edge show inside the line too.
        let face = |pixel: &&mut [u8; 3]| (0..3).all(|c| (i32::from(pixel[c]) - was[c]).abs() <= 1);
        for pixel in line[start..end].iter_mut().filter(face) {
            for (part, (was, is)) in pixel.iter_mut().zip(was.into_iter().zip(is)) {
                *part = (i32::from(*part) - was + is).clamp(0, 255) as u8;
            }
        }
    }
}

#[test]
fn every_control_is_the_c_sharp_windows() {
    let kit = Kit::new();
    let mut found = Vec::new();
    let mut compared = 0;
    for (name, reference) in reference() {
        let view = view(name);
        let (setter, skin) = (kit.setter("en"), kit.skin(&view));
        let mut ours: BTreeMap<_, _> = cases(&view, &setter).into_iter().collect();
        for (case, mut reference) in reference {
            if case.starts_with("pill") {
                faced_as_the_cards(&mut reference, &skin, view.scale);
            }
            let reference = &reference;
            // In high contrast nothing glides, so nothing is half way.
            if name.contains("contrast") && case.ends_with("half") {
                continue;
            }
            let scene = ours.get_mut(case).unwrap_or_else(|| panic!("no {case}"));
            let picture = draw(&kit, &view, &setter, &skin, scene);
            let name = format!("{name} {case}");
            found.extend(differences(&name, reference, &picture, view.scale));
            compared += 1;
        }
    }
    assert!(compared > 700, "only {compared} were compared");
    assert!(
        found.is_empty(),
        "{} differences:\n{}",
        found.len(),
        found.join("\n")
    );
}
