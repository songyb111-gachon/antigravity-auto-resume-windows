//! Words on the screen, through DirectWrite (WINDOW-DESIGN.md 3.5): the face each language is set in, a paragraph laid
//! out in a room, and where each of its letters stands.
//!
//! **A Korean word is never broken inside.** DirectWrite ends a line between any two Hangul syllables, whatever
//! wrapping it is asked for (measured by the prototype); the C# window broke such text itself (SoftTheme.cs `Wrap`).
//! Here the string DirectWrite is given, and only that one, holds a word joiner (U+2060) at each place inside a word
//! where it might end a line ([`Shown`]). The joiner is drawn as nothing and takes no room. Everything else - the
//! accessible name, a selection, the clipboard, every offset that comes in or goes out - is of the words as they were
//! given ([`Paragraph::text`], [`Paragraph::slice`]): a joiner that is ours never leaves this file. A word wider than
//! its whole room is still broken where it must be, as the C# window and the panel (`overflow-wrap`) break it.
//!
//! **The letters are the C# window's.** It draws them with GDI (`TextRenderer`), whose letters are as large as a whole
//! number of pixels, stand on whole pixels and are hinted to them, so everything here is laid out and measured
//! GDI-compatibly, for the scale of the screen it is drawn on ([`Typesetter::set_scale`]): widths, line heights and
//! baselines are GDI's to the pixel, and lines end where its lines end.
//!
//! Offsets are UTF-16 units of the given text, as Windows' own text calls, the IME and UI Automation count.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_HIT_TEST_METRICS, DWRITE_LINE_METRICS, DWRITE_READING_DIRECTION_LEFT_TO_RIGHT,
    DWRITE_READING_DIRECTION_RIGHT_TO_LEFT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::core::{BOOL, HSTRING};

use super::letters::{smooth, whole};
pub use super::shown::Shown;
use super::shown::units_of;
use super::{DrawError, Drawing, Drawn, Point, Rect, Step};
use crate::typeface::{SCRIPT_FACES, SEGOE};

/// The room of a line that is only measured: wider than any screen, and still exact to a sixteenth of a DIP in `f32`.
const UNBOUNDED: f32 = 1_000_000.0;
/// How many laid-out paragraphs are kept; past it the half that was not asked for the longest goes.
pub const KEPT: usize = 1024;
/// How many ways of setting a line are kept; past it they are made again.
const FORMATS: usize = 64;

/// How heavy a role is drawn. CSS's 400 and 500 are both `Regular`, as in the C# window (`Soft.Weighted`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    /// 600: the face's own semibold where the language's face has one, its Bold otherwise.
    Strong,
}

/// How large and how heavy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub size: f32,
    pub weight: Weight,
}

/// What a text does with the room it is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fit {
    /// One line, whatever its room.
    Line,
    /// One line, ended with an ellipsis where its room ends.
    Ellipsis,
    /// As many lines as it takes, each ending between words.
    Words,
}

/// Where a line stands in its room, along the way it is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    #[default]
    Start,
    Centre,
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Reading {
    #[default]
    LeftToRight,
    RightToLeft,
}

/// All a text is laid out by, its words aside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setting {
    pub style: Style,
    pub fit: Fit,
    pub align: Align,
    /// The room across, in DIPs; anything not finite is a line with no end.
    pub room: f32,
}

impl Setting {
    /// One line of `style` in no particular room: how wide it is.
    pub fn line(style: Style) -> Setting {
        Setting {
            style,
            fit: Fit::Line,
            align: Align::Start,
            room: f32::INFINITY,
        }
    }

    /// `style` wrapped between its words in `room`.
    pub fn words(style: Style, room: f32) -> Setting {
        Setting {
            style,
            fit: Fit::Words,
            align: Align::Start,
            room,
        }
    }
}

/// How much room a laid-out text takes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extent {
    pub width: f32,
    pub height: f32,
    pub lines: usize,
}

impl Extent {
    /// How high one of its lines is.
    pub fn line(&self) -> f32 {
        self.height / self.lines.max(1) as f32
    }
}

/// One line of a paragraph: which units of the given text it holds (the space or break it ends at left out), and
/// where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub range: Range<usize>,
    pub top: f32,
    pub height: f32,
    pub baseline: f32,
    /// It ends because the next word had no room, not because the text says so.
    pub wrapped: bool,
    /// How far a caret goes on it. Past the spaces it ends in, which can be selected, and before its break; where it was
    /// wrapped the space is not seen, and it is `range`'s end.
    pub end: usize,
}

/// The face the words of `language` are set in, as Windows sets them on a Windows of that language
/// (docs/BRAND.md; `typeface::SCRIPT_FACES`): Segoe UI for every language it covers.
pub fn face_of(language: &str) -> &'static str {
    SCRIPT_FACES
        .iter()
        .find(|(code, _)| *code == language)
        .map_or(SEGOE, |(_, face)| face)
}

/// What 600 is in `face`: Segoe UI and Yu Gothic UI have a semibold; Malgun Gothic, the Chinese faces and Leelawadee
/// UI are drawn in their Bold (SurfaceFonts.cs `FontCandidates`).
fn strong_of(face: &str) -> DWRITE_FONT_WEIGHT {
    if face == SEGOE || face == "Yu Gothic UI" {
        DWRITE_FONT_WEIGHT_SEMI_BOLD
    } else {
        DWRITE_FONT_WEIGHT_BOLD
    }
}

/// A text laid out: DirectWrite's layout of what is shown, and the words as they were given.
pub struct Paragraph {
    layout: IDWriteTextLayout,
    shown: Shown,
    text: Box<str>,
    setting: Setting,
    scale: f32,
    smooth: bool,
    extent: Extent,
    metrics: Box<[DWRITE_LINE_METRICS]>,
}

impl Paragraph {
    /// Whether its letters are smoothed up and down as well (`super::letters`).
    pub(super) fn smooth(&self) -> bool {
        self.smooth
    }

    /// The words as they were given: the accessible name, and what is copied.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The words between two offsets, as they were given: a selection, or what is copied of it.
    pub fn slice(&self, range: Range<usize>) -> &str {
        units_of(&self.text, range)
    }

    pub fn setting(&self) -> &Setting {
        &self.setting
    }

    pub fn extent(&self) -> Extent {
        self.extent
    }

    pub(super) fn layout(&self) -> &IDWriteTextLayout {
        &self.layout
    }

    /// Whether some of it is not seen: a line wider than its room, or one ended with an ellipsis.
    pub fn is_cut(&self) -> bool {
        match self.setting.fit {
            Fit::Ellipsis => self.metrics.iter().any(|line| line.isTrimmed.as_bool()),
            // A hundredth of a DIP is DirectWrite's own rounding, not a letter.
            Fit::Line | Fit::Words => self.extent.width > self.setting.room + 0.01,
        }
    }

    /// The narrowest room its words go in unbroken: how wide its widest word is.
    pub fn narrowest(&self) -> Drawn<f32> {
        // SAFETY: a plain question to a layout this value owns.
        unsafe { self.layout.DetermineMinWidth() }.step("DetermineMinWidth")
    }

    /// Its lines, in order.
    pub fn lines(&self) -> Vec<Line> {
        let (mut start, mut top) = (0usize, 0.0f32);
        let last = self.metrics.len().saturating_sub(1);
        self.metrics
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let next = start + line.length as usize;
                let end = next - line.trailingWhitespaceLength as usize;
                let wrapped = line.newlineLength == 0 && index < last;
                let caret = if wrapped {
                    end
                } else {
                    next - line.newlineLength as usize
                };
                let answer = Line {
                    range: self.shown.back(start)..self.shown.back(end),
                    top,
                    height: line.height,
                    baseline: top + line.baseline,
                    wrapped,
                    end: self.shown.back(caret),
                };
                start = next;
                top += line.height;
                answer
            })
            .collect()
    }

    /// Where the caret stands before the unit at `at`, a DIP wide. `upstream`: at a place where a line was wrapped,
    /// the end of the line above rather than the start of the one below.
    pub fn caret(&self, at: usize, upstream: bool) -> Drawn<Rect> {
        let trailing = upstream && at > 0;
        let place = if trailing {
            self.shown.forward(at - 1)
        } else {
            self.shown.forward(at)
        };
        let (mut x, mut y) = (0.0, 0.0);
        let mut found = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: three values of this frame are written; an offset past the end answers the end.
        unsafe {
            self.layout
                .HitTestTextPosition(place as u32, trailing, &mut x, &mut y, &mut found)
        }
        .step("HitTestTextPosition")?;
        Ok(Rect::new(x, y, 1.0, found.height))
    }

    /// The offset the point `at` falls on, and whether that is the end of a wrapped line rather than the next one's
    /// start.
    pub fn hit(&self, at: Point) -> Drawn<(usize, bool)> {
        self.hit_cluster(at).map(|(n, up, _)| (n, up))
    }

    /// Insertion point, wrap affinity and the actual cluster under the mouse.
    pub fn hit_cluster(&self, at: Point) -> Drawn<(usize, bool, usize)> {
        let (mut trailing, mut inside) = (BOOL(0), BOOL(0));
        let mut found = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: three values of this frame are written; a point outside answers the nearest letter.
        unsafe {
            self.layout
                .HitTestPoint(at.x, at.y, &mut trailing, &mut inside, &mut found)
        }
        .step("HitTestPoint")?;
        let unit = found.textPosition as usize
            + if trailing.as_bool() {
                found.length as usize
            } else {
                0
            };
        let unit = self.shown.back(unit);
        let lines = self.lines();
        let Some(line) = lines
            .iter()
            .find(|line| at.y < line.top + line.height)
            .or(lines.last())
        else {
            return Ok((0, false, 0));
        };
        let unit = unit.clamp(line.range.start, line.end);
        Ok((
            unit,
            line.wrapped && unit == line.end,
            self.shown.back(found.textPosition as usize),
        ))
    }

    /// The boxes that cover the units of `range`: one for each line it crosses, and more where the direction turns.
    pub fn boxes(&self, range: Range<usize>) -> Drawn<Vec<Rect>> {
        if range.is_empty() {
            return Ok(Vec::new());
        }
        let start = self.shown.forward(range.start);
        let length = self.shown.forward_end(range.end) - start;
        let mut count = 0;
        // SAFETY: asks for the number of boxes alone, written to a value of this frame.
        let _ = unsafe {
            self.layout
                .HitTestTextRange(start as u32, length as u32, 0.0, 0.0, None, &mut count)
        };
        let mut found = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
        // SAFETY: a buffer of this frame, as long as the slice says.
        unsafe {
            self.layout.HitTestTextRange(
                start as u32,
                length as u32,
                0.0,
                0.0,
                Some(&mut found),
                &mut count,
            )
        }
        .step("HitTestTextRange")?;
        Ok(found
            .iter()
            .map(|each| Rect::new(each.left, each.top, each.width, each.height))
            .collect())
    }

    /// The box its ink fills, which is not the box its letters are set in: a title is lined up by its first letter's
    /// own edge (audit G3), asked of the font rather than looked for in a picture.
    pub fn ink(&self) -> Drawn<Rect> {
        // SAFETY: a plain question to a layout this value owns.
        let over = unsafe { self.layout.GetOverhangMetrics() }.step("GetOverhangMetrics")?;
        // SAFETY: as above.
        let (across, down) = unsafe { (self.layout.GetMaxWidth(), self.layout.GetMaxHeight()) };
        let (x, y) = (-over.left, -over.top);
        Ok(Rect::new(
            x,
            y,
            across + over.right - x,
            down + over.bottom - y,
        ))
    }
}

/// A setting as a key: its lengths by their bits.
fn key(text: &str, setting: &Setting, scale: f32) -> u64 {
    let mut hash = DefaultHasher::new();
    scale.to_bits().hash(&mut hash);
    text.hash(&mut hash);
    setting.style.size.to_bits().hash(&mut hash);
    setting.style.weight.hash(&mut hash);
    setting.fit.hash(&mut hash);
    setting.align.hash(&mut hash);
    setting.room.to_bits().hash(&mut hash);
    hash.finish()
}

struct Kept {
    paragraph: Rc<Paragraph>,
    used: u64,
}

#[derive(Default)]
struct Shelf {
    paragraphs: HashMap<u64, Kept>,
    asked: u64,
}

struct Format {
    style: Style,
    fit: Fit,
    align: Align,
    format: IDWriteTextFormat,
    smooth: bool,
}

/// Lays out one language's words. It keeps what it laid out, by the words and everything they were laid out by, up to
/// [`KEPT`]; [`Typesetter::forget`] drops all of it, for a window that is hidden.
pub struct Typesetter {
    drawing: Drawing,
    face: &'static str,
    surface: Option<[(String, i32); 2]>,
    locale: HSTRING,
    reading: Reading,
    scale: Cell<f32>,
    formats: RefCell<Vec<Format>>,
    shelf: RefCell<Shelf>,
    failed: Cell<Option<DrawError>>,
}

impl Typesetter {
    /// Use the tray's GDI family's DirectWrite name and weight.
    pub fn for_surface(
        drawing: &Drawing,
        language: &str,
        reading: Reading,
        fonts: &super::tray::fonts::Fonts,
    ) -> Self {
        let mut s = Self::new(drawing, language, reading);
        s.surface = Some(fonts.direct.clone());
        s
    }
    fn selected(&self, weight: Weight) -> (&str, DWRITE_FONT_WEIGHT) {
        if let Some(faces) = &self.surface {
            let (family, w) = &faces[usize::from(weight == Weight::Strong)];
            (family, DWRITE_FONT_WEIGHT(*w))
        } else {
            (
                self.face,
                match weight {
                    Weight::Regular => DWRITE_FONT_WEIGHT_NORMAL,
                    Weight::Strong => strong_of(self.face),
                },
            )
        }
    }

    /// For the words of `language` (a catalog's name), read `reading`.
    pub fn new(drawing: &Drawing, language: &str, reading: Reading) -> Typesetter {
        Typesetter {
            drawing: drawing.clone(),
            face: face_of(language),
            surface: None,
            locale: HSTRING::from(language),
            reading,
            scale: Cell::new(1.0),
            formats: RefCell::default(),
            shelf: RefCell::default(),
            failed: Cell::new(None),
        }
    }

    /// The scale of the screen the words are for, until another is set: letters stand on that screen's pixels. A tree
    /// sets its own before it is laid out and before it is drawn.
    pub fn set_scale(&self, scale: f32) {
        if self.scale.replace(scale) != scale {
            self.formats.borrow_mut().clear();
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale.get()
    }

    /// Keeps the first thing that failed where the one who asked has no way to answer it: a size that was only
    /// measured. [`Typesetter::take_failed`] gives it to who lays the page out.
    pub fn fail(&self, error: DrawError) {
        if self.failed.get().is_none() {
            self.failed.set(Some(error));
        }
    }

    pub fn take_failed(&self) -> Option<DrawError> {
        self.failed.take()
    }

    pub fn face(&self) -> &'static str {
        self.face
    }

    pub fn reading(&self) -> Reading {
        self.reading
    }

    /// The height of the font in DIPs (System.Drawing.Font.Height), independent of the text laid out in it.
    pub fn font_height(&self, style: Style) -> Drawn<f32> {
        let (family, weight) = self.selected(style.weight);
        match super::letters::height(
            &self.drawing.0.dwrite,
            family,
            weight,
            style.size,
            self.scale(),
        ) {
            Some(height) => Ok(height),
            // A missing family is drawn in DirectWrite's fallback.
            None => Ok(self.paragraph("0", &Setting::line(style))?.extent().line()),
        }
    }

    fn format(&self, setting: &Setting) -> Drawn<(IDWriteTextFormat, bool)> {
        let Setting {
            style, fit, align, ..
        } = *setting;
        let mut formats = self.formats.borrow_mut();
        if let Some(found) = formats
            .iter()
            .find(|each| each.style == style && each.fit == fit && each.align == align)
        {
            return Ok((found.format.clone(), found.smooth));
        }
        let dwrite = &self.drawing.0.dwrite;
        let (family, weight) = self.selected(style.weight);
        let scale = self.scale.get();
        let size = if self.surface.is_some() {
            (style.size * scale).round_ties_even().max(1.) / scale
        } else {
            whole(style.size, scale)
        };
        let smooth = smooth(dwrite, family, weight, (size * scale).round() as u16);
        // SAFETY: calls on a format this frame made, with strings and values that outlive them. A family this Windows
        // does not have is stood in for by DirectWrite's own fallback, letter by letter.
        let format = unsafe {
            let format = dwrite
                .CreateTextFormat(
                    &HSTRING::from(family),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    &self.locale,
                )
                .step("CreateTextFormat")?;
            format
                .SetReadingDirection(match self.reading {
                    Reading::LeftToRight => DWRITE_READING_DIRECTION_LEFT_TO_RIGHT,
                    Reading::RightToLeft => DWRITE_READING_DIRECTION_RIGHT_TO_LEFT,
                })
                .step("SetReadingDirection")?;
            // DirectWrite's leading edge follows the reading direction, as Start does.
            format
                .SetTextAlignment(match align {
                    Align::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
                    Align::Centre => DWRITE_TEXT_ALIGNMENT_CENTER,
                    Align::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
                })
                .step("SetTextAlignment")?;
            format
                .SetWordWrapping(match fit {
                    Fit::Words => DWRITE_WORD_WRAPPING_WRAP,
                    Fit::Line | Fit::Ellipsis => DWRITE_WORD_WRAPPING_NO_WRAP,
                })
                .step("SetWordWrapping")?;
            if fit == Fit::Ellipsis {
                let sign = dwrite
                    .CreateEllipsisTrimmingSign(&format)
                    .step("CreateEllipsisTrimmingSign")?;
                format
                    .SetTrimming(
                        &DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            delimiter: 0,
                            delimiterCount: 0,
                        },
                        &sign,
                    )
                    .step("SetTrimming")?;
            }
            format
        };
        // A handful of roles, each in two or three ways; those of a text size that is no more go with the rest.
        if formats.len() >= FORMATS {
            formats.clear();
        }
        formats.push(Format {
            style,
            fit,
            align,
            format: format.clone(),
            smooth,
        });
        Ok((format, smooth))
    }

    fn lay_out(&self, text: &str, setting: &Setting) -> Drawn<Paragraph> {
        let (format, smooth) = self.format(setting)?;
        let scale = self.scale.get();
        let shown = Shown::of(text);
        if u32::try_from(shown.units().len()).is_err() {
            return Err(DrawError {
                step: "a text longer than DirectWrite counts",
                code: 0,
            });
        }
        let room = if setting.room.is_finite() {
            setting.room.max(0.0)
        } else {
            UNBOUNDED
        };
        // SAFETY: the layout copies the units; the format is this value's.
        let layout = unsafe {
            self.drawing.0.dwrite.CreateGdiCompatibleTextLayout(
                shown.units(),
                &format,
                room,
                UNBOUNDED,
                scale,
                None,
                false,
            )
        }
        .step("CreateGdiCompatibleTextLayout")?;
        let mut found = DWRITE_TEXT_METRICS::default();
        // SAFETY: one structure of this frame is written.
        unsafe { layout.GetMetrics(&mut found) }.step("IDWriteTextLayout.GetMetrics")?;
        let mut count = found.lineCount;
        let mut metrics = vec![DWRITE_LINE_METRICS::default(); count as usize];
        // SAFETY: a buffer of this frame, as long as the slice says. Asked once, here, so that no later question about
        // the lines can fail.
        unsafe { layout.GetLineMetrics(Some(&mut metrics), &mut count) }.step("GetLineMetrics")?;
        Ok(Paragraph {
            layout,
            shown,
            text: text.into(),
            setting: *setting,
            scale,
            smooth,
            extent: Extent {
                width: found.width,
                height: found.height,
                lines: found.lineCount as usize,
            },
            metrics: metrics.into(),
        })
    }

    /// `text` laid out by `setting`, kept for the next time it is asked for.
    pub fn paragraph(&self, text: &str, setting: &Setting) -> Drawn<Rc<Paragraph>> {
        let scale = self.scale.get();
        let key = key(text, setting, scale);
        {
            let shelf = &mut *self.shelf.borrow_mut();
            shelf.asked += 1;
            if let Some(kept) = shelf.paragraphs.get_mut(&key)
                && *kept.paragraph.text == *text
                && kept.paragraph.setting == *setting
                && kept.paragraph.scale == scale
            {
                kept.used = shelf.asked;
                return Ok(kept.paragraph.clone());
            }
        }
        let made = Rc::new(self.lay_out(text, setting)?);
        let shelf = &mut *self.shelf.borrow_mut();
        if shelf.paragraphs.len() >= KEPT {
            let mut used: Vec<u64> = shelf.paragraphs.values().map(|kept| kept.used).collect();
            used.sort_unstable();
            let middle = used[used.len() / 2];
            shelf.paragraphs.retain(|_, kept| kept.used > middle);
        }
        shelf.paragraphs.insert(
            key,
            Kept {
                paragraph: made.clone(),
                used: shelf.asked,
            },
        );
        Ok(made)
    }

    /// How many paragraphs are kept.
    pub fn kept(&self) -> usize {
        self.shelf.borrow().paragraphs.len()
    }

    /// Drops every paragraph and format kept: the window was hidden, or its text size changed.
    pub fn forget(&self) {
        *self.shelf.borrow_mut() = Shelf::default();
        self.formats.borrow_mut().clear();
    }
}

mod edit;
pub use edit::{adjacent, breaks};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wrapping;
