//! A label on a window or a notification surface.

use car_platform::ui::text::{Align, Fit, Setting};
use car_platform::ui::{Colour, Point, Rect};

use super::{Change, Paint, Widget};
use crate::layout::{Measuring, Widths};
use crate::measure::padding;
use crate::paint::Skin;
use crate::theme::{Role, TextSize, Token};

mod beside;

/// Words on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    text: String,
    role: Role,
    token: Token,
    fit: Fit,
    align: Align,
    surface: bool,
    note_lines: Option<usize>,
    arrival: Option<(f64, f32)>,
    /// Where the number ends that a quiet word stands beside.
    beside: Option<usize>,
}

impl Label {
    pub fn new(text: impl Into<String>, role: Role, token: Token) -> Label {
        Label {
            text: text.into(),
            role,
            token,
            fit: Fit::Words,
            align: Align::Start,
            surface: false,
            note_lines: None,
            arrival: None,
            beside: None,
        }
    }

    /// SurfaceText uses DrawText rectangles without TextRenderer's overhang padding.
    /// Give rounding room to the box itself, so the planner asks for its exact width.
    pub fn surface(self) -> Label {
        Label {
            surface: true,
            ..self
        }
    }

    /// One line, ended with an ellipsis where its room ends.
    pub fn one_line(self) -> Label {
        Label {
            fit: Fit::Ellipsis,
            ..self
        }
    }

    /// A polite live note. Only the picture is shortened, never its name.
    pub fn note(self, lines: usize) -> Label {
        Label {
            note_lines: Some(lines.max(1)),
            ..self
        }
    }

    pub fn align(self, align: Align) -> Label {
        Label { align, ..self }
    }

    /// How far a line that comes in is, and how low it stands; None at rest.
    pub fn arriving(&self) -> Option<(f64, f32)> {
        self.arrival
    }
    /// Fraction of ink shown and remaining downward offset, in DIPs.
    pub fn arrival(&mut self, arrival: Option<(f64, f32)>) -> Option<Change> {
        if self.arrival == arrival {
            return None;
        }
        self.arrival = arrival;
        Some(Change::Look)
    }

    pub fn set_text(&mut self, text: &str) -> Option<Change> {
        (self.text != text || self.beside.is_some()).then(|| {
            self.beside = None;
            text.clone_into(&mut self.text);
            Change::Size
        })
    }

    fn setting(&self, text: TextSize, room: f32) -> Setting {
        Setting {
            style: self.role.style(text),
            fit: self.fit,
            align: self.align,
            room,
        }
    }
}

/// A line is given this much more than it was measured to need, or the rounding of its own letters' sum could break it.
const HAIR: f32 = 0.02;

impl Widget for Label {
    fn name(&self) -> &str {
        &self.text
    }

    fn said(&self) -> car_platform::ui::access::Said<'_> {
        use car_platform::ui::access::{Live, Role, Said};
        let mut s = Said::new(Role::Text, self.name());
        if self.note_lines.is_some() {
            s.live = Live::Polite
        }
        s
    }
    fn ink(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(self.token))
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        if let Some(beside) = self.beside_widths(with) {
            return beside;
        }
        let style = self.role.style(with.text);
        let whole = with.measure.extent(&self.text, &Setting::line(style));
        let (before, after) = padding(whole.line(), with.scale);
        let around = if self.surface { HAIR } else { before + after };
        let ideal = whole.width + around;
        let least = match self.fit {
            Fit::Words => with.measure.narrowest(&self.text, style) + around,
            Fit::Line => ideal,
            // An ellipsis and a letter or two.
            Fit::Ellipsis => ideal.min(3.0 * style.size + around),
        };
        Widths { least, ideal }
    }

    fn height(&self, with: &Measuring<'_>, width: f32) -> f32 {
        if let Some(beside) = self.beside_height(with, width) {
            return beside;
        }
        let style = self.role.style(with.text);
        let room = if self.surface {
            width
        } else {
            let line = with.measure.extent(&self.text, &Setting::line(style));
            let (before, after) = padding(line.line(), with.scale);
            width - before - after + HAIR
        };
        let h = with
            .measure
            .extent(&self.text, &self.setting(with.text, room))
            .height;
        if let Some(lines) = self.note_lines {
            h.min(with.measure.extent("Ag", &Setting::line(style)).height * lines as f32)
        } else {
            h
        }
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        if !self.paint_beside(with, rect) {
            self.paint_at(with, rect, with.skin.colour(self.token), false)
        }
    }
}

impl Label {
    /// DrawCell and DrawHeader choose ink per row. Keep the control's three
    /// periods and leave the odd pixel below a vertically centred line.
    pub fn paint_cell(&self, with: &Paint<'_, '_>, rect: Rect, ink: Colour) {
        self.paint_at(with, rect, ink, true)
    }

    fn paint_at(&self, with: &Paint<'_, '_>, rect: Rect, colour: Colour, cell: bool) {
        let bounds = rect;
        let (rect, colour) = if let Some((share, offset)) = self.arrival {
            if share <= 0. {
                return;
            }
            (
                Rect {
                    y: rect.y + offset,
                    ..rect
                },
                crate::theme::mix(with.ground, colour, share),
            )
        } else {
            (rect, colour)
        };
        let laid = |setting: &Setting| {
            with.setter
                .paragraph(&self.text, setting)
                .map_err(|error| with.painter.fail(error))
                .ok()
        };
        let (at, room) = if self.surface {
            (rect.at(), rect.w)
        } else {
            let Some(line) = laid(&Setting::line(self.role.style(with.text))) else {
                return;
            };
            let (before, after) = padding(line.extent().line(), with.painter.scale());
            (
                Point::new(rect.x + before, rect.y),
                rect.w - before - after + HAIR,
            )
        };
        let Some(words) = laid(&self.setting(with.text, room)) else {
            return;
        };
        let at = if cell {
            let dy = crate::controls::middle(rect.h, words.extent().height, with.painter.scale());
            Point::new(at.x, at.y + dy)
        } else {
            at
        };
        if self.note_lines.is_some() && words.extent().height > rect.h + HAIR {
            let setting = self.setting(with.text, room);
            if let Some(short) = periods(&self.text, |s| {
                laid_to_fit(with, s, &setting).filter(|p| p.extent().height <= rect.h + HAIR)
            }) {
                with.painter.clipped(bounds, |p| p.text(&short, at, colour));
                return;
            }
        }
        // WinForms LineLabel uses DT_END_ELLIPSIS (three periods). A
        // DirectWrite trimming sign is a single glyph with a different advance
        // and drops a space before the dots. Preserve the spoken text.
        if self.fit == Fit::Ellipsis && !self.surface && words.is_cut() {
            let setting = Setting {
                fit: Fit::Line,
                ..self.setting(with.text, room)
            };
            if let Some(line) = periods(&self.text, |s| laid_to_fit(with, s, &setting)) {
                with.painter.clipped(bounds, |p| p.text(&line, at, colour));
                return;
            }
        }
        if !self.surface || (words.is_cut() && self.fit != Fit::Ellipsis) {
            // A Windows label has its own client clip, even when glyph ink
            // (an Arabic mark, for instance) extends beyond the line box.
            with.painter
                .clipped(bounds, |painter| painter.text(&words, at, colour));
        } else {
            with.painter.text(&words, at, colour);
        }
    }
}

fn laid_to_fit(
    with: &Paint<'_, '_>,
    text: &str,
    setting: &Setting,
) -> Option<std::rc::Rc<car_platform::ui::text::Paragraph>> {
    let p = with
        .setter
        .paragraph(text, setting)
        .map_err(|error| with.painter.fail(error))
        .ok()?;
    (!p.is_cut()).then_some(p)
}

fn periods<T>(text: &str, mut fit: impl FnMut(&str) -> Option<T>) -> Option<T> {
    let units = text.encode_utf16().collect::<Vec<_>>();
    let stops = car_platform::ui::text::breaks(&units, false);
    let mut best = None;
    let _ = stops.partition_point(|&at| {
        let mut line = String::from_utf16_lossy(&units[..at]);
        line.push_str("...");
        if let Some(p) = fit(&line) {
            best = Some(p);
            true
        } else {
            false
        }
    });
    best
}
#[test]
fn dots_keep_spaces_and_stop_between_graphemes() {
    let fit = |s: &str| (s.chars().count() <= 6).then(|| s.to_owned());
    assert_eq!(periods("ab cdef", fit).as_deref(), Some("ab ..."));
    assert_eq!(periods("abe\u{301}cdef", fit).as_deref(), Some("ab..."));
    assert!(periods::<String>("abc", |_| None).is_none());
}
