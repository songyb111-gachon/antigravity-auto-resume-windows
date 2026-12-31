//! Ledger W1a behaviour tests: EditMenu states, Windows command order, command
//! execution through Clipboard, caret placement after the last character, and
//! Windows edit-word mnemonics.

use car_platform::ui::{
    Colour, Drawing, Point, Rect,
    clipboard::Clipboard,
    edit_words,
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter},
};
use car_ui::{
    clock::{Clock, Motion},
    edit::{Action, Editor, Field, Kind, TextField},
    layout::Flow,
    menu,
    paint::Skin,
    theme::{Appearance, Design, TextSize, Theme, Token},
    tree::{Paint, Widget},
};

#[derive(Default)]
struct FakeClipboard(Option<String>);

impl Clipboard for FakeClipboard {
    fn available(&self) -> bool {
        self.0.as_ref().is_some_and(|s| !s.is_empty())
    }
    fn put(&mut self, text: &str) -> bool {
        self.0 = Some(text.to_owned());
        true
    }
    fn get(&mut self) -> Option<String> {
        self.0.clone()
    }
}

fn enabled(edit: &Editor, clip: bool) -> [bool; 6] {
    edit.menu(clip).map(|entry| entry.enabled)
}

#[test]
fn edit_menu_states_cover_every_field_state() {
    // 1. Empty editable field without clipboard text: all six disabled.
    let empty = Editor::new(Field::new(Kind::Line, "empty"));
    assert_eq!(
        enabled(&empty, false),
        [false, false, false, false, false, false]
    );
    // 2. Empty editable field with clipboard text: only Paste enabled.
    assert_eq!(
        enabled(&empty, true),
        [false, false, false, true, false, false]
    );

    // 3. Editable field with partial selection, undo available, clipboard text: all six enabled.
    let mut partial = Editor::new(Field::new(Kind::Line, "partial"));
    partial.load("hello");
    assert!(partial.type_char('!'));
    partial.select(1, 4);
    assert_eq!(
        enabled(&partial, true),
        [true, true, true, true, true, true]
    );

    // 4. All text selected: Select All is disabled while selection actions stay enabled.
    partial.select(0, 6);
    assert_eq!(
        enabled(&partial, true),
        [true, true, true, true, true, false]
    );

    // 5. Caret only (no selection) with text and no clipboard: only Undo and Select All enabled.
    partial.select(2, 2);
    assert_eq!(
        enabled(&partial, false),
        [true, false, false, false, false, true]
    );

    // 6. Read-only log with partial selection and clipboard: Copy and Select All only.
    let mut log = Editor::new(Field::new(Kind::Log, "log"));
    log.load("line one\nline two");
    log.select(0, 4);
    assert_eq!(
        enabled(&log, true),
        [false, false, true, false, false, true]
    );
    log.select(0, 17);
    assert_eq!(
        enabled(&log, true),
        [false, false, true, false, false, false]
    );

    // 7. Password field with partial selection and clipboard: Cut and Copy disabled, Paste/Delete/All enabled.
    let mut secret = Editor::new(Field::new(Kind::Password, "secret"));
    secret.load("hunter2");
    secret.select(0, 3);
    assert_eq!(
        enabled(&secret, true),
        [false, false, false, true, true, true]
    );
}

#[test]
fn edit_menu_builds_six_commands_and_two_separators_in_windows_order() {
    let mut edit = Editor::new(Field::new(Kind::Multi, "prompt"));
    edit.load("hello world");
    assert!(edit.type_char('!'));
    edit.select(0, 5);
    let entries = edit.menu(true);
    let items = menu::editor(entries);

    // 6 commands + 2 separators (before Cut and before Select All) = 8 items.
    assert_eq!(items.len(), 8);
    assert!(items[1].is_rule());
    assert!(items[6].is_rule());

    let actions: Vec<_> = items
        .iter()
        .filter(|i| !i.is_rule())
        .map(|i| i.action)
        .collect();
    assert_eq!(
        actions,
        vec![
            Some(menu::Action::Edit(Action::Undo)),
            Some(menu::Action::Edit(Action::Cut)),
            Some(menu::Action::Edit(Action::Copy)),
            Some(menu::Action::Edit(Action::Paste)),
            Some(menu::Action::Edit(Action::Delete)),
            Some(menu::Action::Edit(Action::All)),
        ]
    );

    // Labels carry Windows' edit words (ampersand mnemonic stripped) and enabled flags match.
    let raw = edit_words::words();
    let command_items: Vec<_> = items.iter().filter(|i| !i.is_rule()).collect();
    for (item, raw_word) in command_items.iter().zip(raw.iter()) {
        assert!(!item.label.is_empty());
        assert!(item.enabled);
        let before_tab = raw_word.split('\t').next().unwrap_or("");
        assert_eq!(item.label, before_tab.replace('&', ""));
    }
}

#[test]
fn edit_menu_executes_every_command_through_clipboard() {
    let mut clip = FakeClipboard::default();
    let mut edit = Editor::new(Field::new(Kind::Line, "msg"));
    edit.load("alpha beta");

    // Select All + Copy
    assert!(edit.run(Action::All, &mut clip));
    assert!(edit.run(Action::Copy, &mut clip));
    assert_eq!(clip.get().as_deref(), Some("alpha beta"));
    assert_eq!(edit.value(), "alpha beta");

    // Cut first word ("alpha ")
    edit.select(0, 6);
    assert!(edit.run(Action::Cut, &mut clip));
    assert_eq!(clip.get().as_deref(), Some("alpha "));
    assert_eq!(edit.value(), "beta");

    // Paste at end
    edit.select(4, 4);
    assert!(edit.run(Action::Paste, &mut clip));
    assert_eq!(edit.value(), "betaalpha ");

    // Undo restores prior text
    assert!(edit.run(Action::Undo, &mut clip));
    assert_eq!(edit.value(), "beta");

    // Delete removes selection
    edit.select(0, 2);
    assert!(edit.run(Action::Delete, &mut clip));
    assert_eq!(edit.value(), "ta");

    // Password refuses Cut and Copy even with selection
    let mut secret = Editor::new(Field::new(Kind::Password, "pw"));
    secret.load("topsecret");
    secret.select(0, 4);
    assert!(!secret.run(Action::Copy, &mut clip));
    assert!(!secret.run(Action::Cut, &mut clip));
    assert_eq!(secret.value(), "topsecret");
    assert_eq!(clip.get().as_deref(), Some("alpha "));

    // Log refuses Cut, Paste, Delete, Undo while permitting Copy
    let mut log = Editor::new(Field::new(Kind::Log, "log"));
    log.load("read only");
    log.select(0, 4);
    assert!(!log.run(Action::Cut, &mut clip));
    assert!(!log.run(Action::Delete, &mut clip));
    assert!(!log.run(Action::Paste, &mut clip));
    assert!(log.run(Action::Copy, &mut clip));
    assert_eq!(clip.get().as_deref(), Some("read"));
}

#[test]
fn edit_menu_places_keyboard_menu_at_caret_after_last_character() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let clock = Clock::new(Motion::Nothing);

    let mut edit = Editor::new(Field::new(Kind::Line, "note"));
    edit.load("hello");

    let rect = Rect::new(10.0, 10.0, 200.0, 34.0);
    let paint_now = |ed: &Editor| {
        let mut bitmap = Bitmap::new(&drawing, 240, 60, 1.0, Ground::Opaque).unwrap();
        bitmap
            .draw(|painter| {
                painter.clear(Colour::rgb(255, 255, 255));
                let with = Paint {
                    painter,
                    skin: &skin,
                    setter: &setter,
                    clock: &clock,
                    flow: Flow::LeftToRight,
                    text: TextSize::default(),
                    ground: skin.colour(Token::Card),
                };
                ed.paint(&with, rect);
            })
            .unwrap();
    };

    // Caret at start (index 0)
    edit.select(0, 0);
    paint_now(&edit);
    let at_start = edit.menu_at(None).unwrap();

    // Caret after last character (index 5): must lie strictly right of index 0 and within rect
    edit.select(5, 5);
    paint_now(&edit);
    let at_end = edit.menu_at(None).unwrap();

    assert!(
        at_end.x > at_start.x + 10.0,
        "caret after last char ({at_end:?}) must not fall back to start ({at_start:?})"
    );
    assert!(at_end.x <= rect.end_x());
    assert!(at_end.y >= rect.y && at_end.y <= rect.end_y());

    // Explicit pointer coordinates pass through unchanged
    let click = Point::new(77.0, 22.0);
    assert_eq!(edit.menu_at(Some(click)).unwrap(), click);
}

#[test]
fn edit_menu_windows_words_have_six_single_mnemonic_labels() {
    let words = edit_words::words();
    assert_eq!(words.len(), 6);
    for (idx, word) in words.iter().enumerate() {
        assert!(!word.trim().is_empty(), "word {idx} is empty");
        // Count single '&' mnemonics (ignoring escaped '&&')
        let mut singles = 0usize;
        let mut chars = word.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '&' {
                if chars.peek() == Some(&'&') {
                    chars.next();
                } else if chars.next().is_some() {
                    singles += 1;
                }
            }
        }
        assert_eq!(
            singles, 1,
            "Windows edit word {idx} ({word:?}) must carry one mnemonic"
        );
    }
}

#[test]
fn edit_menu_selection_before_typing_and_after_recreating_the_field() {
    for _ in 0..2 {
        let mut edit = Editor::new(Field::new(Kind::Multi, "text"));
        edit.load("one two");
        edit.select(0, 4);
        assert_eq!(enabled(&edit, true), [false, true, true, true, true, true]);
        assert_eq!(
            enabled(&edit, false),
            [false, true, true, false, true, true]
        );
        edit.select(0, 7);
        assert_eq!(
            enabled(&edit, false),
            [false, true, true, false, true, false]
        );
        edit.select(4, 4);
        assert_eq!(
            enabled(&edit, true),
            [false, false, false, true, false, true]
        );
        let mut clip = FakeClipboard::default();
        assert!(edit.run(Action::All, &mut clip));
        assert_eq!(edit.selection().range(), 0..7);
        edit.select(0, 4);
        assert!(edit.run(Action::Delete, &mut clip));
        assert_eq!(edit.value(), "two");
        assert!(edit.run(Action::Undo, &mut clip));
        assert_eq!(edit.value(), "one two");
    }
    let mut secret = Editor::new(Field::new(Kind::Password, "secret"));
    secret.load("test");
    assert!(secret.type_char('!'));
    secret.select(0, 2);
    // A password field does not keep undo history, even after typing.
    assert!(!secret.can_undo());
    assert_eq!(
        enabled(&secret, true),
        [false, false, false, true, true, true]
    );
    let mut log = Editor::new(Field::new(Kind::Log, "log"));
    log.load("text");
    log.select(1, 1);
    assert_eq!(
        enabled(&log, false),
        [false, false, false, false, false, true]
    );
}
