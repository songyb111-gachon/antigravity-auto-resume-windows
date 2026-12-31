//! Permit DirectWrite to wrap long identifiers, keeping UIA's string intact.
use car_platform::ui::{Colour, Rect, text::breaks};
use car_ui::{
    layout::{Measuring, Widths},
    paint::Skin,
    theme::{Role, Token},
    tree::{Label, Paint, Widget},
};

pub struct Prose(String, Label);
impl Prose {
    pub fn new(s: String, token: Token) -> Self {
        let mut display = String::with_capacity(s.len());
        for part in s.split_inclusive(char::is_whitespace) {
            if part.chars().count() <= 32 {
                display.push_str(part);
                continue;
            }
            let units: Vec<_> = part.encode_utf16().collect();
            let mut start = 0;
            for at in breaks(&units, false) {
                if at - start >= 24 && at < units.len() {
                    display.push_str(&String::from_utf16_lossy(&units[start..at]));
                    display.push('\u{200b}');
                    start = at;
                }
            }
            display.push_str(&String::from_utf16_lossy(&units[start..]));
        }
        Self(s, Label::new(break_points(&display), Role::Body, token))
    }
}
// Match the break opportunities in WrapLabel. GDI on the reference
// desktop can start a line with a kana length mark or inside a Cyrillic
// word. Conversely it keeps hyphenated identifiers together. Only the
// display layout gets these hints, never the accessible name.
fn break_points(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let cyrillic = |ch: char| matches!(ch, '\u{0400}'..='\u{04ff}') && ch.is_alphabetic();
    let has_cyrillic = text.chars().any(cyrillic);
    let mut prev = ' ';
    for c in text.chars() {
        let start_command =
            c == '/' && (prev.is_whitespace() || matches!(prev, '\u{3002}' | '\u{3001}'));
        // Punctuation normally travels with the preceding word. A
        // full-width stop after a Latin run is a separate unit.
        if (cyrillic(c) && (cyrillic(prev) || prev == '\u{ab}'))
            || (has_cyrillic && prev == ')' && c == ',')
            || start_command
            || matches!(prev, '\u{300c}' | '\u{ff08}')
            || (matches!(c, '\u{3001}' | '\u{3002}') && prev.is_ascii())
            || matches!(
                c,
                '\u{30fc}'
                    | '\u{ff09}'
                    | '\u{3063}'
                    | '\u{30c3}'
                    | '\u{30e3}'
                    | '\u{30e5}'
                    | '\u{30e7}'
            )
        {
            result.push('\u{200b}');
        } else if (matches!(prev, '-' | '/') && c.is_ascii_alphanumeric())
            || matches!(c, '\u{3001}' | '\u{3002}')
        {
            result.push('\u{2060}');
        }
        result.push(c);
        prev = c;
    }
    result
}
impl Widget for Prose {
    fn name(&self) -> &str {
        &self.0
    }
    fn ink(&self, skin: &Skin) -> Option<Colour> {
        self.1.ink(skin)
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        self.1.widths(m)
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        self.1.height(m, width)
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        self.1.paint(p, r)
    }
}
#[test]
fn the_spoken_name_has_no_extra_breaks() {
    let s = "A".repeat(72);
    assert_eq!(Prose::new(s.clone(), Token::Ink).name(), s)
}

#[test]
fn breaks_are_only_display_hints() {
    let text = "\u{0442}\u{0435} /command codex-compat \u{30d0}\u{30fc}";
    assert_eq!(
        break_points(text),
        "\u{0442}\u{200b}\u{0435} \u{200b}/\u{2060}command codex-\u{2060}compat \u{30d0}\u{200b}\u{30fc}"
    );
    assert_eq!(Prose::new(text.into(), Token::Ink).name(), text);
}
