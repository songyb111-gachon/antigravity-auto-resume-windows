//! A page with nothing wrong has an empty report, and every fault the audit looks for is found when it is put there.

use car_platform::ui::Drawing;

use super::*;
use crate::access::Press;
use crate::layout::{Edges, Kind, Place, Style, Widths};
use crate::measure::Recorded;
use crate::theme::{Appearance, Design, TextSize, Theme, Token};
use crate::tree::{Paint, Room, Widget};

/// A thing of a size, which can say anything.
#[derive(Clone)]
struct Part {
    said: Said<'static>,
    size: (f32, f32),
    ink: Option<Token>,
    ground: Option<Token>,
}

impl Widget for Part {
    fn name(&self) -> &str {
        &self.said.name
    }

    fn said(&self) -> Said<'_> {
        self.said.clone()
    }

    fn ink(&self, skin: &Skin) -> Option<Colour> {
        self.ink.map(|token| skin.colour(token))
    }

    fn ground(&self, skin: &Skin) -> Option<Colour> {
        self.ground.map(|token| skin.colour(token))
    }

    fn widths(&self, _with: &Measuring<'_>) -> Widths {
        Widths {
            least: self.size.0,
            ideal: self.size.0,
        }
    }

    fn height(&self, _with: &Measuring<'_>, _width: f32) -> f32 {
        self.size.1
    }

    fn paint(&self, _with: &Paint<'_, '_>, _rect: Rect) {}
}

fn words(text: &'static str) -> Part {
    Part {
        said: Said::new(Role::Text, text),
        size: (80.0, 16.0),
        ink: Some(Token::Ink),
        ground: None,
    }
}

fn button(name: &'static str) -> Part {
    Part {
        said: Said {
            press: Some(Press),
            focus: Focus::Can,
            ..Said::new(Role::Button, name)
        },
        size: (90.0, 34.0),
        ..words(name)
    }
}

/// A card with two lines and a row of buttons, each made by `with` from what it would be.
fn report_with(flow: Flow, with: impl Fn(&mut Vec<Part>, &mut Style)) -> Vec<String> {
    let mut parts = vec![
        words("Waiting"),
        words("Nothing is waiting"),
        button("Retry now"),
        button("Rescan"),
    ];
    let mut row = Style::of(Kind::Row {
        gap: 8.0,
        place: Place::Start,
    });
    with(&mut parts, &mut row);
    let column = Style::of(Kind::Column {
        gap: 6.0,
        place: Place::Fill,
    });
    let mut tree = Tree::new(column.pad(Edges::all(10.0)), None);
    let root = tree.root();
    let mut parts = parts.into_iter();
    for part in parts.by_ref().take(2) {
        tree.add(root, Style::default(), Some(Box::new(part)));
    }
    let row = tree.add(root, row, None).unwrap();
    for part in parts {
        tree.add(row, Style::default(), Some(Box::new(part)));
    }
    let skin = Skin::new(
        &Drawing::new().unwrap(),
        Theme::new(Appearance::Light, Design::Soft, None),
    );
    let measuring = Measuring {
        measure: &Recorded::read("").expect("an empty table"),
        text: TextSize::default(),
        scale: 1.0,
    };
    let room = Room {
        width: 300,
        height: 120,
        scale: 1.0,
        flow,
    };
    tree.arrange(room, measuring);
    audit("en/overview", &tree, &skin, measuring, flow)
}

fn report(with: impl Fn(&mut Vec<Part>, &mut Style)) -> Vec<String> {
    report_with(Flow::LeftToRight, with)
}

#[test]
fn a_page_with_nothing_wrong_has_no_line() {
    for flow in [Flow::LeftToRight, Flow::RightToLeft] {
        assert_eq!(report_with(flow, |_, _| {}), Vec::<String>::new());
    }
}

#[test]
fn words_with_too_little_room_are_found() {
    let found = report(|parts, _| parts[1].size.0 = 400.0);
    assert_eq!(
        found,
        ["en/overview/text \"Nothing is waiting\" :: needs 400 wide, has 280"]
    );
}

#[test]
fn what_reaches_past_its_holder_is_found() {
    let found = report(|parts, _| parts[0].size.1 = 90.0);
    assert_eq!(
        found,
        [
            "en/overview/text \"Nothing is waiting\" :: is cut off, 10,106 280x16 in 0,0 300x120",
            "en/overview/group with \"Retry now\" :: is cut off, 10,128 280x34 in 0,0 300x120",
        ]
    );
}

#[test]
fn two_things_over_each_other_are_found() {
    let found = report(|_, row| {
        *row = Style::of(Kind::Row {
            gap: -30.0,
            place: Place::Start,
        });
    });
    assert_eq!(
        found,
        ["en/overview/button \"Rescan\" :: lies over button \"Retry now\", 30x34 of it"]
    );
}

#[test]
fn a_small_target_is_found_only_where_it_is_crowded() {
    let small = |parts: &mut Vec<Part>, _: &mut Style| parts[2].size = (18.0, 18.0);
    // 8 DIPs lie between it and the next: a circle of 24 round its middle touches nothing.
    assert_eq!(report(small), Vec::<String>::new());
    let crowded = report(|parts, row| {
        small(parts, row);
        *row = Style::of(Kind::Row {
            gap: 1.0,
            place: Place::Start,
        });
    });
    assert_eq!(
        crowded,
        [
            "en/overview/button \"Retry now\" :: is 18x18 with another beside it, a target needs 24x24"
        ]
    );
}

#[test]
fn words_too_near_their_ground_are_found_unless_they_are_off() {
    let faint = |parts: &mut Vec<Part>, _: &mut Style| parts[2].ink = Some(Token::Line);
    let found = report(faint);
    assert!(
        found.len() == 1 && found[0].contains("to 1 on its ground, needs 4.5"),
        "{found:?}"
    );
    let off = report(|parts, row| {
        faint(parts, row);
        parts[2].said.ready = Ready::No;
    });
    assert_eq!(off, Vec::<String>::new());
    // The ground is that of the thing itself, where it has one.
    let own = report(|parts, _| {
        parts[2].ink = Some(Token::Canvas);
        parts[2].ground = Some(Token::Ink);
    });
    assert_eq!(own, Vec::<String>::new());
}

#[test]
fn a_keyboard_that_goes_back_is_found() {
    // The second stop stands at the first one's start.
    let found = report(|_, row| {
        *row = Style::of(Kind::Row {
            gap: -140.0,
            place: Place::Start,
        });
    });
    assert!(
        found.iter().any(|line| line.ends_with(
            "button \"Rescan\" :: stands before button \"Retry now\", which the keyboard comes to first"
        )),
        "{found:?}"
    );
}

#[test]
fn what_the_keyboard_cannot_come_to_is_found_unless_the_arrows_do() {
    let left_out = |parts: &mut Vec<Part>, _: &mut Style| parts[3].said.focus = Focus::Never;
    assert_eq!(
        report(left_out),
        ["en/overview/button \"Rescan\" :: cannot be reached with the keyboard"]
    );
    let tabs = report(|parts, row| {
        left_out(parts, row);
        parts[2].said.role = Role::Tab;
        parts[3].said.role = Role::Tab;
    });
    assert_eq!(tabs, Vec::<String>::new());
}

#[test]
fn display_artefacts_and_reversed_rtl_stops_are_found() {
    let found = report(|parts, _| parts[3].said.name = "A\u{2060}B".into());
    assert!(found.iter().any(|s| s.contains("display joiner")));
    let backwards = report_with(Flow::RightToLeft, |_, row| {
        *row = Style::of(Kind::Row {
            gap: -140.,
            place: Place::Start,
        });
    });
    assert!(backwards.iter().any(|s| s.contains("stands before")));
}

#[test]
fn what_has_no_name_is_found() {
    let found = report(|parts, _| parts[3].said.name = "".into());
    assert_eq!(found.len(), 1);
    assert!(found[0].ends_with(":: has no name a screen reader can say"));
}

#[test]
fn the_record_says_where_everything_stands() {
    let mut tree = Tree::new(
        Style::of(Kind::Column {
            gap: 0.0,
            place: Place::Fill,
        }),
        None,
    );
    let root = tree.root();
    tree.add(root, Style::default(), Some(Box::new(button("Retry now"))));
    tree.add(root, Style::default(), Some(Box::new(words("Waiting"))));
    let room = Room {
        width: 100,
        height: 60,
        scale: 1.0,
        flow: Flow::LeftToRight,
    };
    let measuring = Measuring {
        measure: &Recorded::read("").expect("an empty table"),
        text: TextSize::default(),
        scale: 1.0,
    };
    tree.arrange(room, measuring);
    assert_eq!(
        record("en/overview", &tree),
        "== en/overview\n/:box 0,0,100,60\n/0/:button 0,0,100,34\n/1/:text 0,34,100,16\n"
    );
}

#[test]
fn clipped_editor_and_gutter() {
    // WindowAudit.cs 1459-64,1523,2321-41. The editor fits on its own.
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let setter = car_platform::ui::text::Typesetter::new(
        &drawing,
        "en",
        car_platform::ui::text::Reading::LeftToRight,
    );
    let m = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale: 2.5,
    };
    let room = Room {
        width: 300,
        height: 10,
        scale: 2.5,
        flow: Flow::default(),
    };
    let column = Style::of(Kind::Column {
        gap: 0.,
        place: Place::Fill,
    });
    let mut t = Tree::new(column, None);
    let mut part = words("Field");
    part.said.role = Role::Edit;
    t.add(t.root(), Style::default(), Some(Box::new(part)));
    t.arrange(room, m);
    assert!(
        audit("field", &t, &skin, m, room.flow)
            .iter()
            .any(|s| s.contains("text line cut"))
    );
    let mut t = Tree::new(Style::of(Kind::Page), None);
    // Force an over-wide child across the trailing display edge.
    t.add(
        t.root(),
        column.pad(Edges::all(0.)).least(200., 90.),
        Some(Box::new(words("Page"))),
    );
    t.arrange(room, m);
    let holder = Thing {
        id: t.root(),
        rect: t.rect(t.root()),
        said: None,
        ground: skin.colour(Token::Canvas),
    };
    let mut report = Report {
        place: "page",
        tree: &t,
        lines: vec![],
    };
    let id = t.shown_children(t.root())[0];
    let child = Thing {
        id,
        rect: Rect::new(0., 0., 119., 40.),
        said: None,
        ground: holder.ground,
    };
    reaches_past(&mut report, &child, &holder);
    assert!(report.lines.iter().any(|s| s.contains("side of its page")));
    let mut text = words("Line");
    text.size = (120., 41.);
    room_for_words(&mut report, &child, &text, m);
    for expected in ["wide", "high"] {
        assert!(report.lines.iter().any(|s| s.contains(expected)));
    }
}
