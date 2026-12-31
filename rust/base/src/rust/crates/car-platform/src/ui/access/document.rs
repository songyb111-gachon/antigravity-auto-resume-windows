//! UIA text geometry is the same paragraph as the screen's. Only clients
//! asking for a text unit pay for its segmentation. Origin and scrolling
//! belong to the document, not its shared paragraph data.
use crate::ui::{
    Point, Rect,
    text::{Paragraph, breaks},
};
use std::{cell::OnceCell, ops::Range, rc::Rc};
use windows::Win32::UI::Accessibility::*;

pub struct Content {
    pub paragraph: Rc<Paragraph>,
    pub rtl: bool,
    runs: OnceCell<Runs>,
}
#[derive(Debug)]
pub struct Runs {
    pub spans: Vec<Range<usize>>,
    pub characters: Vec<usize>,
    pub words: Vec<usize>,
}
impl Runs {
    fn new(s: &str) -> Self {
        let data: Vec<_> = s.encode_utf16().collect();
        let characters = breaks(&data, false);
        let mut words = breaks(&data, true);
        words.retain(|&i| {
            data.get(i)
                .is_some_and(|&u| !char::from_u32(u.into()).is_some_and(char::is_whitespace))
        });
        // A pathological cluster can exceed a run. Split its storage at a
        // scalar, but never introduce a navigation stop there.
        let mut spans = Vec::new();
        let mut start = 0;
        let mut bytes = vec![0; data.len() + 1];
        let mut pos = 0;
        let mut preferred = 0;
        let mut cluster = 0;
        for (offset, ch) in s.char_indices() {
            bytes[pos] = offset;
            if words.binary_search(&pos).is_ok() {
                preferred = pos;
            }
            if characters.binary_search(&pos).is_ok() {
                cluster = pos;
            }
            while offset + ch.len_utf8() - bytes[start] > 255 {
                let end = if preferred > start {
                    preferred
                } else if cluster > start {
                    cluster
                } else {
                    pos
                };
                spans.push(start..end);
                start = end;
            }
            pos += ch.len_utf16();
        }
        spans.push(start..pos);
        Self {
            spans,
            characters,
            words,
        }
    }
}
impl Content {
    pub fn new(paragraph: Rc<Paragraph>, rtl: bool) -> Self {
        Self {
            paragraph,
            rtl,
            runs: OnceCell::new(),
        }
    }
    pub fn runs(&self) -> &Runs {
        self.runs.get_or_init(|| Runs::new(self.paragraph.text()))
    }
}
#[derive(Clone)]
pub struct Part {
    pub start: usize,
    pub top: f32,
    pub len: usize,
    pub content: Rc<Content>,
}
impl PartialEq for Part {
    fn eq(&self, other: &Self) -> bool {
        self.start == other.start
            && self.top == other.top
            && Rc::ptr_eq(&self.content, &other.content)
    }
}
impl std::fmt::Debug for Part {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Part")
            .field(&self.start)
            .field(&self.len)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub parts: Vec<Part>,
    pub selection: Range<usize>,
    pub caret: usize,
    pub origin: Point,
    pub clip: Rect,
    pub scale: f32,
}
impl Document {
    pub(super) fn len(&self) -> usize {
        self.parts.last().map_or(0, |b| b.start + b.len)
    }
    #[allow(non_upper_case_globals)]
    pub(super) fn stops(&self, unit: TextUnit) -> Vec<usize> {
        let mut out = vec![0];
        for b in &self.parts {
            let c = &b.content;
            match unit {
                TextUnit_Character => out.extend(c.runs().characters.iter().map(|i| b.start + i)),
                TextUnit_Word => out.extend(c.runs().words.iter().map(|i| b.start + i)),
                TextUnit_Line => {
                    out.extend(c.paragraph.lines().iter().map(|r| b.start + r.range.start))
                }
                TextUnit_Paragraph => {
                    let i = self.parts.partition_point(|p| p.start < b.start);
                    if i == 0 || self.parts[i - 1].start + self.parts[i - 1].len < b.start {
                        out.push(b.start)
                    }
                }
                _ => break,
            }
        }
        out.push(self.len());
        out.dedup();
        out
    }
    pub(super) fn hit(&self, p: Point) -> usize {
        let y = p.y - self.origin.y;
        let Some(b) = self
            .parts
            .get(self.parts.partition_point(|b| b.top <= y).saturating_sub(1))
        else {
            return 0;
        };
        b.start
            + b.content
                .paragraph
                .hit(Point::new(p.x - self.origin.x, y - b.top))
                .map_or(0, |pair| pair.0)
    }
    pub(super) fn boxes(&self, r: Range<usize>) -> Vec<Rect> {
        let mut out = Vec::new();
        for b in &self.parts {
            if r.start > b.start + b.len || r.end < b.start {
                continue;
            }
            let y = self.origin.y + b.top;
            let p = &b.content.paragraph;
            if y >= self.clip.end_y() || y + p.extent().height <= self.clip.y {
                continue;
            }
            let a = r.start.saturating_sub(b.start);
            let end = (r.end - b.start).min(b.len);
            let rects = if r.is_empty() {
                p.caret(a, false).into_iter().collect()
            } else {
                p.boxes(a..end).unwrap_or_default()
            };
            for rect in rects {
                let clipped = rect.moved(self.origin.x, y).meet(&self.clip);
                if !clipped.is_empty() {
                    out.push(clipped)
                }
            }
        }
        out
    }
    fn boundary(&self, at: usize, up: bool) -> usize {
        let Some(b) = self.parts.get(
            self.parts
                .partition_point(|b| b.start <= at)
                .saturating_sub(1),
        ) else {
            return 0;
        };
        let local = (at - b.start).min(b.len);
        if local == 0 || local == b.len {
            return b.start + local;
        }
        let stops = &b.content.runs().characters;
        let index = if up {
            stops.partition_point(|&x| x < local)
        } else {
            stops.partition_point(|&x| x <= local).saturating_sub(1)
        };
        b.start + stops[index]
    }
    pub(super) fn whole(&self, r: Range<usize>) -> Range<usize> {
        self.boundary(r.start, r.is_empty())..self.boundary(r.end, true)
    }
    pub(super) fn limited(&self, r: Range<usize>, max: usize) -> Range<usize> {
        r.start..self.boundary(r.end.min(r.start.saturating_add(max)), false)
    }
    pub(super) fn visible(&self) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = Vec::new();
        if self.clip.is_empty() {
            return ranges;
        }
        let mut add = |r: Range<usize>| {
            if let Some(prev) = ranges.last_mut()
                && prev.end == r.start
            {
                prev.end = r.end;
            } else {
                ranges.push(r);
            }
        };
        for p in &self.parts {
            let y = self.origin.y + p.top;
            let para = &p.content.paragraph;
            if y >= self.clip.end_y() {
                break;
            }
            if y + para.extent().height <= self.clip.y {
                continue;
            }
            if para.setting().fit == crate::ui::text::Fit::Line {
                // Mixed direction can yield several disjoint logical spans.
                for pair in p.content.runs().characters.windows(2) {
                    let r = pair[0]..pair[1];
                    if para
                        .boxes(r.clone())
                        .unwrap_or_default()
                        .iter()
                        .any(|b| !b.moved(self.origin.x, y).meet(&self.clip).is_empty())
                    {
                        add(p.start + r.start..p.start + r.end);
                    }
                }
                if p.len == 0 {
                    add(p.start..p.start);
                }
            } else {
                for row in para.lines() {
                    let top = y + row.top;
                    if top < self.clip.end_y() && top + row.height > self.clip.y {
                        add(self.whole(p.start + row.range.start..p.start + row.end));
                    }
                }
            }
        }
        ranges
    }
}
#[test]
fn storage_breaks_before_a_word_and_navigation_keeps_a_giant_cluster_whole() {
    let text = "a ".repeat(125) + "한글입니다 " + &("e".to_string() + &"\u{301}".repeat(400));
    let runs = Runs::new(&text);
    assert_eq!(runs.spans[0], 0..250);
    let data: Vec<_> = text.encode_utf16().collect();
    for r in runs.spans {
        assert!(String::from_utf16(&data[r]).unwrap().len() <= 255);
    }
    assert_eq!(runs.characters.iter().rev().nth(1), Some(&256));
}
