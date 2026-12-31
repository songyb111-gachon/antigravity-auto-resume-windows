//! A quiet word after a version number (SoftList.cs `VersionLabel`): no separator, a space of the number's own font
//! between them, smaller, in the secondary colour, on the number's baseline. A screen reader hears one line. Where both
//! have no room side by side, the word goes on under the number.

use car_platform::ui::text::{Align, Fit, Setting, Style};
use car_platform::ui::{Point, Rect, to_dips, to_pixels};

use super::{HAIR, Label};
use crate::layout::{Flow, Measuring, Widths};
use crate::measure::{Measure, padding};
use crate::theme::{TextSize, Token, aside};
use crate::tree::{Change, Paint};

/// Where the two stand, in DIPs that are whole device pixels, from the start of what they make together.
#[derive(Debug)]
struct Runs {
    /// The number with what is free beside it.
    whole: f32,
    line: f32,
    /// What is free left of the number's letters.
    before: f32,
    letters: f32,
    /// Half of what is free beside them: VersionLabel starts the word from there.
    pad: f32,
    /// Where the word starts.
    from: f32,
    word: f32,
}

impl Runs {
    fn side_by_side(&self) -> f32 {
        self.from + self.word + self.pad
    }

    fn fit(&self, width: f32) -> bool {
        self.side_by_side() <= width + HAIR
    }
}

/// `length` in the next whole pixels up, in DIPs.
fn up(length: f32, scale: f32) -> f32 {
    (length * scale - 1e-3).ceil() / scale
}

impl Label {
    /// The number, and the word after it where there is one.
    pub fn set_beside(&mut self, number: &str, word: Option<&str>) -> Option<Change> {
        let word = word.filter(|word| !word.is_empty());
        let text = word.map_or_else(|| number.to_owned(), |word| format!("{number} {word}"));
        let beside = word.map(|_| number.len());
        if self.text == text && self.beside == beside {
            return None;
        }
        (self.text, self.beside) = (text, beside);
        Some(Change::Size)
    }

    /// The number and the word, where it is drawn in two.
    pub fn runs(&self) -> Option<(&str, &str)> {
        let (number, word) = self.text.split_at(self.beside?);
        Some((number, &word[1..]))
    }

    fn aside(&self, text: TextSize) -> Style {
        aside(self.role.style(text).size, text)
    }

    fn arranged(&self, measure: &dyn Measure, text: TextSize, scale: f32) -> Option<Runs> {
        let (number, word) = self.runs()?;
        let line = Setting::line(self.role.style(text));
        let wide = |text: &str, setting: &Setting| measure.extent(text, setting).width;
        let whole = measure.extent(number, &line);
        let (before, after) = padding(whole.line(), scale);
        let letters = up(whole.width, scale);
        let space = to_pixels(wide("x x", &line) - wide("xx", &line), scale).max(1);
        let pad = to_dips(to_pixels(before + after, scale) / 2, scale);
        Some(Runs {
            whole: before + letters + after,
            line: whole.height,
            before,
            letters,
            pad,
            from: pad + letters + to_dips(space, scale),
            word: up(wide(word, &Setting::line(self.aside(text))), scale),
        })
    }

    pub(super) fn beside_widths(&self, with: &Measuring<'_>) -> Option<Widths> {
        let at = self.arranged(with.measure, with.text, with.scale)?;
        let word = with
            .measure
            .narrowest(self.runs()?.1, self.aside(with.text));
        Some(Widths {
            least: at.whole.max(2.0 * at.pad + word + HAIR),
            ideal: at.whole.max(at.side_by_side()),
        })
    }

    pub(super) fn beside_height(&self, with: &Measuring<'_>, width: f32) -> Option<f32> {
        let at = self.arranged(with.measure, with.text, with.scale)?;
        if at.fit(width) {
            return Some(at.line);
        }
        let under = Setting::words(self.aside(with.text), width - 2.0 * at.pad + HAIR);
        Some(at.line + with.measure.extent(self.runs()?.1, &under).height)
    }

    /// Whether it was drawn: only what is in two runs is drawn here.
    pub(super) fn paint_beside(&self, with: &Paint<'_, '_>, rect: Rect) -> bool {
        let scale = with.painter.scale();
        let (Some(at), Some((number, word))) =
            (self.arranged(with.setter, with.text, scale), self.runs())
        else {
            return false;
        };
        let line = |style, room| Setting {
            style,
            fit: Fit::Line,
            align: Align::Start,
            room: room + HAIR,
        };
        let small = self.aside(with.text);
        let beside = at.fit(rect.w);
        let laid = |text: &str, setting: &Setting| {
            with.setter
                .paragraph(text, setting)
                .map_err(|error| with.painter.fail(error))
                .ok()
        };
        let number = laid(number, &line(self.role.style(with.text), at.letters));
        let word = if beside {
            laid(word, &line(small, at.word))
        } else {
            laid(word, &Setting::words(small, rect.w - 2.0 * at.pad + HAIR))
        };
        let (Some(number), Some(word)) = (number, word) else {
            return true;
        };
        let baseline = |of: &car_platform::ui::text::Paragraph| {
            of.lines().first().map_or(0.0, |line| line.baseline)
        };
        let mirrored = with.flow == Flow::RightToLeft;
        // The number's box is mirrored; what is free left of its letters stays left of them.
        let first = if mirrored {
            rect.end_x() - at.whole + at.before
        } else {
            rect.x + at.before
        };
        let drop = to_dips(to_pixels(baseline(&number) - baseline(&word), scale), scale);
        let second = match (beside, mirrored) {
            (true, false) => Point::new(rect.x + at.from, rect.y + drop),
            (true, true) => Point::new(rect.end_x() - at.from - at.word, rect.y + drop),
            (false, _) => Point::new(rect.x + at.pad, rect.y + at.line),
        };
        with.painter.clipped(rect, |painter| {
            painter.text(
                &number,
                Point::new(first, rect.y),
                with.skin.colour(self.token),
            );
            painter.text(&word, second, with.skin.colour(Token::Secondary));
        });
        true
    }
}

#[cfg(test)]
#[path = "beside_tests.rs"]
mod tests;
