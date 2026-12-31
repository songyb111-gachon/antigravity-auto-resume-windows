//! A state in a word (SoftTheme.cs `Soft.Chip`): the word in the state's colour on a pill with a breath of it. No line
//! and no shadow; in high contrast no pill either.

use car_brand::checkbox::LAYOUT;
use car_platform::ui::Rect;
use car_platform::ui::text::{Align, Fit, Setting};

use super::{
    Access, Kind, Value, exact, middle,
    words::{Margin, Words},
};
use crate::layout::{Flow, Measuring, Widths};
use crate::theme::{Corner, Role, Token};
use crate::tree::{Change, Paint, Widget};

/// What is free above and below the word, together.
const ROOM: f32 = 6.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    words: Words,
    tone: Token,
}

impl Chip {
    /// `tone` is the colour of what `text` says: success, waiting, danger, paused.
    pub fn new(text: impl Into<String>, tone: Token) -> Chip {
        Chip {
            words: Words::new(text, Role::Chip, Align::Centre, Margin::Kept),
            tone,
        }
    }

    pub fn set(&mut self, text: &str, tone: Token) -> Option<Change> {
        let again = (self.tone != tone).then_some(Change::Look);
        self.tone = tone;
        self.words.set(text).or(again)
    }

    pub fn access(&self) -> Access<'_> {
        Access::shown(Kind::Text, self.words.text(), Value::None)
    }

    /// Soft.ChipSize and Soft.Chip. The measured line includes the TextRenderer
    /// overhang. NoPadding applies when centring the ink in the finished pill.
    pub fn in_cell(&self, m: &Measuring<'_>, cell: Rect, flow: Flow) -> Rect {
        let line = self.words.line(m, Role::Chip);
        let width = chip_width(line.width, cell.w, m.scale);
        let height = line.height + exact(ROOM, m.scale);
        flow.place(
            Rect::new(0., middle(cell.h, height, m.scale), width, height),
            cell.w,
        )
        .moved(cell.x, cell.y)
    }
}

fn chip_width(text: f32, room: f32, s: f32) -> f32 {
    (text + exact(2. * LAYOUT.at("chip_pad_x").f() as f32, s))
        .min(room.max(exact(LAYOUT.at("count_min_width").f() as f32, s)))
}

impl Widget for Chip {
    fn name(&self) -> &str {
        self.words.text()
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        if self.words.is_empty() {
            return Widths::default();
        }
        let line = self.words.line(with, Role::Chip);
        let ideal = chip_width(line.width, f32::INFINITY, with.scale);
        let least = exact(LAYOUT.at("count_min_width").f() as f32, with.scale);
        Widths {
            least: least.min(ideal),
            ideal,
        }
    }

    fn height(&self, with: &Measuring<'_>, _width: f32) -> f32 {
        if self.words.is_empty() {
            return 0.0;
        }
        self.words.line(with, Role::Chip).height + exact(ROOM, with.scale)
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        if self.words.is_empty() {
            return;
        }
        let theme = with.skin.theme();
        let fill = if theme.is_contrast() {
            with.ground
        } else {
            theme.tint(Token::Surface, self.tone)
        };
        with.skin.fill(with.painter, rect, Corner::Round, fill);
        // One line: a chip is a pill, and a longer word ends in an ellipsis, as in the C# window.
        let setting = Setting {
            fit: Fit::Ellipsis,
            ..self.words.setting(with.text, rect.w)
        };
        self.words
            .write_cell(with, rect, &setting, theme.colour(self.tone));
    }
}

#[test]
fn list_font_without_margins() {
    // Dashboard.cs:3683-3688, SoftTheme.cs:1197-1201,1219-1236, Brand.cs:155-157.
    assert_eq!(chip_width(35., 10., 1.), 24.);
    assert_eq!(chip_width(35., 60., 1.), 35. + 2. * 9.);
}
