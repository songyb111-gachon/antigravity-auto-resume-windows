//! Gate: every sentence of all 22 catalogs has the room it needs, at every text size.

mod common;

use car_platform::ui::Drawing;
use car_platform::ui::text::{Paragraph, Setting};
use car_ui::layout::{Flow, Measuring};
use car_ui::theme::{Role, TextSize};
use car_ui::tree::{Label, Room};
use car_words::l10n::{LOCALES, catalog};

/// The narrowest a card's inside gets in the smallest window, and a wide one.
const ROOMS: [f32; 2] = [232.0, 560.0];

/// No line of a Korean sentence ends inside a word: beside a Korean letter it ends at a space or not at all. (Between two
/// placeholders, `{status}{category}`, there is no word yet.)
fn whole_words(made: &Paragraph) {
    let korean = |c: char| ('\u{AC00}'..='\u{D7A3}').contains(&c);
    for line in made.lines().iter().filter(|line| line.wrapped) {
        let (above, below) = (
            made.slice(line.range.clone()),
            made.slice(line.range.end..usize::MAX),
        );
        let (last, next) = (above.chars().next_back(), below.chars().next());
        let (last, next) = (last.unwrap(), next.unwrap());
        assert!(
            last.is_whitespace() || next.is_whitespace() || !(korean(last) || korean(next)),
            "{above:?} | {below:?}"
        );
    }
}

#[test]
fn no_text_of_any_catalog_is_wider_than_its_room() {
    let drawing = Drawing::new().unwrap();
    let mut measured = 0;
    let mut found = Vec::new();
    for language in LOCALES {
        let setter = common::setter(&drawing, language);
        for text in catalog(language).values() {
            for size in [1.0, 2.25] {
                for room in ROOMS {
                    let style = Role::Body.style(TextSize::new(size));
                    let made = setter
                        .paragraph(text, &Setting::words(style, room * size))
                        .unwrap();
                    measured += 1;
                    assert_eq!(made.text(), text);
                    assert_eq!(made.slice(0..usize::MAX), text);
                    if *language == "ko" {
                        whole_words(&made);
                    }
                    if made.is_cut() || made.narrowest().unwrap() > room * size {
                        found.push(format!("{language} at {size} in {room}: {text}"));
                    }
                }
            }
        }
        setter.forget();
    }
    assert!(measured > 22 * 4 * 100, "{measured}");
    assert!(
        found.is_empty(),
        "{} too wide:\n{}",
        found.len(),
        found.join("\n")
    );
}

/// Whether a line may not begin with `c`: what Japanese and Chinese keep on the line before, and the vowels and marks a
/// Thai letter carries.
fn clings(c: char) -> bool {
    "、。，．：；！？）」』】〕〉》ぁぃぅぇぉっゃゅょァィゥェォッャュョー".contains(c)
        || matches!(c, '\u{E30}'..='\u{E3A}' | '\u{E45}'..='\u{E4E}')
}

/// A box that does not grow with the letters: the largest text, on the densest screen, in 232 and in 90 DIPs. A word
/// wider than all of it is broken, and nothing of any line is outside it.
#[test]
fn the_largest_letters_stay_in_a_box_that_does_not_grow() {
    let drawing = Drawing::new().unwrap();
    let style = Role::Body.style(TextSize::new(2.25));
    let mut found = Vec::new();
    for language in LOCALES {
        let setter = common::setter(&drawing, language);
        setter.set_scale(2.5);
        for text in catalog(language).values() {
            for room in [232.0, 90.0] {
                let made = setter
                    .paragraph(text, &Setting::words(style, room))
                    .unwrap();
                if made.extent().width > room + 0.05 {
                    found.push(format!("{language} in {room}: {text}"));
                }
                for line in made.lines().iter().filter(|line| line.wrapped) {
                    let below = made.slice(line.range.end..usize::MAX);
                    let Some(first) = below.chars().next().filter(|c| room > 200.0 && clings(*c))
                    else {
                        continue;
                    };
                    // A run that is wider than the box with it has to end somewhere: `CODEX_HOME），` in Chinese.
                    let run = format!("{}{first}", made.slice(line.range.clone()));
                    let run = setter
                        .paragraph(&run, &Setting::words(style, room))
                        .unwrap();
                    if run.narrowest().unwrap() <= room {
                        found.push(format!("{language} begins a line with {below:?}"));
                    }
                }
            }
        }
        setter.forget();
    }
    assert!(found.is_empty(), "{}:\n{}", found.len(), found.join("\n"));
}

/// The same through the layout: in a page of cards, rows, wells and buttons, no box is narrower than its words need,
/// and none stands outside the box that holds it.
#[test]
fn no_text_of_any_catalog_is_wider_than_its_box_on_a_page() {
    let drawing = Drawing::new().unwrap();
    let mut found = Vec::new();
    for language in LOCALES {
        let setter = common::setter(&drawing, language);
        let words = catalog(language);
        let words: Vec<&str> = words.values().map(String::as_str).collect();
        for (size, scale) in [(1.0, 1.0), (1.5, 1.5)] {
            for part in words.chunks(60) {
                let (mut tree, _) = common::page(part);
                let text = TextSize::new(size);
                let room = Room {
                    width: (816.0 * scale * size) as i32,
                    height: (599.0 * scale * size) as i32,
                    scale,
                    flow: Flow::of(language),
                };
                let measuring = Measuring {
                    measure: &setter,
                    text,
                    scale,
                };
                tree.arrange(room, measuring);
                tree.walk(|seen| {
                    if seen.rect.x < 0.0 || seen.rect.end_x() * scale > room.width as f32 + 0.01 {
                        found.push(format!("{language}: a box stands outside the window"));
                    }
                });
                let mut boxes = Vec::new();
                tree.walk(|seen| boxes.push((seen.id, seen.rect)));
                for (id, rect) in boxes {
                    let Some(label) = tree.get::<Label>(id) else {
                        continue;
                    };
                    use car_ui::tree::Widget;
                    let least = label.widths(&measuring).least;
                    if least > rect.w + 0.05 || label.height(&measuring, rect.w) > rect.h + 0.05 {
                        found.push(format!(
                            "{language} at {size}: {} by {} for {least}: {}",
                            rect.w,
                            rect.h,
                            label.name()
                        ));
                    }
                }
            }
        }
    }
    found.dedup();
    assert!(
        found.is_empty(),
        "{} too wide:\n{}",
        found.len(),
        found.join("\n")
    );
}
