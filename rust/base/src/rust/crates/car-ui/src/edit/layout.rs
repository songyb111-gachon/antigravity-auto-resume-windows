//! Paragraphs keep their DirectWrite layouts even after Typesetter's shared
//! shelf evicts them. Offsets and positions are outside the cached paragraph.
use super::{Editor, model::units};
use car_platform::ui::{
    Drawn, Point, Rect,
    text::{Fit, Paragraph, Reading, Setting, Style, Typesetter},
};
use std::{collections::HashMap, rc::Rc};

#[path = "installer.rs"]
mod installer;

pub(super) struct Block {
    pub content: std::cell::OnceCell<Rc<crate::access::Content>>,
    probe: Option<Rc<Paragraph>>,
    pub continued: bool,
    pub start: usize,
    pub top: f32,
    pub len: usize,
    pub text: Rc<Paragraph>,
}

#[derive(Default)]
pub(super) struct Layout {
    bytes: usize,
    key: Option<(&'static str, Reading, f32, Setting)>,
    pub blocks: Vec<Block>,
    pub height: f32,
    pub room: Rect,
    pub dx: f32,
    pub dy: f32,
    #[cfg(test)]
    made: usize,
    #[cfg(test)]
    measured: usize,
}
impl Layout {
    pub(super) fn invalidate_tail(&mut self) {
        self.bytes = usize::MAX;
    }
    pub fn rtl(&self) -> bool {
        self.key.is_some_and(|k| k.1 == Reading::RightToLeft)
    }
    pub(super) fn set(
        &mut self,
        s: &str,
        t: &Typesetter,
        setting: Setting,
        log: bool,
        overflow: Option<f32>,
    ) -> Drawn<()> {
        let key = (t.face(), t.reading(), t.scale(), setting);
        // Between loads a log can only grow. Keep even the position table.
        // A full-width trial already taller than the viewport needs no more lines.
        if log
            && self.bytes != usize::MAX
            && self.key == Some(key)
            && let Some(last) = self.blocks.last()
        {
            if self.bytes == s.len() || overflow.is_some_and(|h| self.height > h) {
                return Ok(());
            }
            let suffix = &s[self.bytes..];
            let (from, mut start, mut top, keep) = if suffix.starts_with('\n') {
                (
                    self.bytes + 1,
                    last.start + last.len + 1,
                    self.height,
                    self.blocks.len(),
                )
            } else {
                (
                    self.bytes - last.text.text().len(),
                    last.start,
                    last.top,
                    self.blocks.len() - 1,
                )
            };
            let mut added = Vec::new();
            for line in s[from..].split('\n') {
                #[cfg(test)]
                {
                    self.made += 1;
                }
                let text = t.paragraph(line, &setting)?;
                let len = units(line);
                let height = text.extent().height;
                added.push(Block {
                    probe: None,
                    continued: false,
                    start,
                    top,
                    len,
                    text,
                    content: Default::default(),
                });
                start += len + 1;
                top += height;
            }
            self.blocks.truncate(keep);
            self.blocks.extend(added);
            self.height = top;
            self.bytes = s.len();
            return Ok(());
        }
        // A long wrapped draft is cut only at a complete DirectWrite row.
        // Keep the lookahead that decided that break, so an edit before the
        // next break cannot accidentally reuse a stale wrap.
        const SAMPLE: usize = 8192;
        let mut kept = HashMap::new();
        let mut probes = HashMap::new();
        if self.key == Some(key) {
            for b in &self.blocks {
                kept.insert(b.text.text(), b);
                if let Some(probe) = &b.probe {
                    probes.insert(probe.text(), b);
                }
            }
        }
        let mut next = Vec::new();
        let (mut start, mut top) = (0, 0.);
        'lines: for mut line in s.split('\n') {
            let mut continued = false;
            loop {
                let mut probe = None;
                let mut bytes = line.len();
                if !log && setting.fit == Fit::Words && line.len() > SAMPLE {
                    let sample = &line[..line.floor_char_boundary(SAMPLE)];
                    if let Some(b) = probes.get(sample) {
                        bytes = b.text.text().len();
                        probe = b.probe.clone();
                    } else {
                        #[cfg(test)]
                        {
                            self.measured += sample.len();
                        }
                        let trial = t.paragraph(sample, &setting)?;
                        let stops = super::model::stops(sample, false);
                        if let Some(row) = trial.lines().iter().rev().find(|row| {
                            row.range.start > 0
                                && row.range.start < stops.last().copied().unwrap_or(0) * 3 / 4
                                && stops.binary_search(&row.range.start).is_ok()
                        }) {
                            bytes = super::model::byte(sample, row.range.start);
                            probe = Some(trial);
                        }
                    }
                }
                let piece = &line[..bytes];
                let (text, len, content) = if let Some(b) = kept.get(piece) {
                    (b.text.clone(), b.len, b.content.clone())
                } else {
                    #[cfg(test)]
                    {
                        self.made += 1;
                        self.measured += piece.len();
                    }
                    (
                        t.paragraph(piece, &setting)?,
                        units(piece),
                        Default::default(),
                    )
                };
                let height = text.extent().height;
                next.push(Block {
                    start,
                    top,
                    len,
                    text,
                    content,
                    probe,
                    continued,
                });
                start += len;
                top += height;
                if !log && overflow.is_some_and(|limit| top > limit) {
                    break 'lines;
                }
                if bytes == line.len() {
                    start += 1;
                    break;
                }
                line = &line[bytes..];
                continued = true;
            }
        }
        self.bytes = s.len();
        self.key = Some(key);
        self.height = top;
        self.blocks = next;
        Ok(())
    }
    pub fn block(&self, pos: usize) -> &Block {
        &self.blocks[self
            .blocks
            .partition_point(|b| b.start <= pos)
            .saturating_sub(1)]
    }
    /// The block a caret stands in: at a cut, `up` is the end of the one before.
    pub fn standing(&self, pos: usize, up: bool) -> &Block {
        let b = self.block(pos);
        if up && b.continued && pos == b.start {
            return self.block(pos - 1);
        }
        b
    }
    /// Whether `pos` is where a long line was cut after `b`: its last row is wrapped as any other is.
    pub fn cut(&self, b: &Block, pos: usize) -> bool {
        pos == b.start + b.len && self.block(pos).start == pos && self.block(pos).continued
    }
    pub fn at(&self, b: &Block) -> Point {
        Point::new(self.room.x - self.dx, self.room.y + b.top - self.dy)
    }
    pub fn caret(&self, pos: usize, up: bool) -> Drawn<Rect> {
        let b = self.standing(pos, up);
        let origin = self.at(b);
        Ok(b.text
            .caret((pos - b.start).min(b.len), up)?
            .moved(origin.x, origin.y))
    }
    pub fn hit(&self, p: Point) -> Drawn<(usize, bool)> {
        self.pointer(p, false)
    }
    pub fn pointer(&self, p: Point, group: bool) -> Drawn<(usize, bool)> {
        let y = p.y - self.room.y + self.dy;
        let b = &self.blocks[self
            .blocks
            .partition_point(|b| b.top <= y)
            .saturating_sub(1)];
        let at = self.at(b);
        let (index, up, cluster) = b.text.hit_cluster(Point::new(p.x - at.x, p.y - at.y))?;
        let pos = b.start + if group { cluster } else { index };
        Ok((pos, up || self.cut(b, pos)))
    }
    pub fn scroll(&mut self, to: f32) -> bool {
        let old = self.dy;
        self.dy = to.clamp(0., (self.height - self.room.h).max(0.));
        old != self.dy
    }
}
impl Editor {
    /// A burst of input can run before the next paint. Use the same face,
    /// width and device scale for geometry requested during that burst.
    pub(super) fn refresh(&self) -> Drawn<()> {
        if !self.dirty.get() {
            return Ok(());
        }
        let (room, key) = {
            let l = self.layout.borrow();
            (l.room, l.key)
        };
        if let Some((_, _, _, setting)) = key {
            let cache = self.setter.borrow();
            if let Some(t) = cache.as_ref() {
                self.arrange(t, setting.style, room)?;
            }
        }
        Ok(())
    }
    /// Before dispatch and paint, in client DIPs. Returns the scrolled caret.
    pub fn arrange(&self, t: &Typesetter, style: Style, room: Rect) -> Drawn<Rect> {
        self.scale.set(t.scale());
        let replace = self.setter.borrow().as_ref().is_none_or(|old| {
            old.face() != t.face() || old.reading() != t.reading() || old.scale() != t.scale()
        });
        if replace {
            self.setter.replace(Some(t.for_edit()));
        }
        let mut l = self.layout.borrow_mut();
        let setting = Setting {
            room: room.w.max(1.),
            fit: if self.field.multiline() {
                Fit::Words
            } else {
                Fit::Line
            },
            ..Setting::line(style)
        };
        let changed = l.room != room || l.key != Some((t.face(), t.reading(), t.scale(), setting));
        l.set(
            &self.display(),
            t,
            setting,
            self.field.kind == super::Kind::Log,
            None,
        )?;
        self.dirty.set(false);
        l.room = room;
        let dy = l.dy;
        l.scroll(dy);
        let pos = self.visible_cursor();
        let up = self.sel.upstream;
        if self.follow.replace(false) || changed {
            let r = l.caret(pos, up)?;
            let dy = l.dy + (r.end_y() - room.end_y()).max(0.) + (r.y - room.y).min(0.);
            l.scroll(dy);
            if !self.field.multiline() {
                let width = l.blocks[0].text.extent().width;
                if width <= room.w {
                    l.dx = 0.;
                }
                let r = l.caret(pos, up)?;
                l.dx += (r.x - room.end_x() + 1.).max(0.) + (r.x - room.x).min(0.);
            }
        }
        l.caret(pos, up)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        edit::{Field, Kind, TextField},
        theme::{Role, TextSize},
    };
    use car_platform::ui::Drawing;
    #[test]
    fn long_wrapped_edits_only_shape_the_changed_tail() {
        let t = Typesetter::new(&Drawing::new().unwrap(), "en", Reading::LeftToRight);
        let style = Role::Body.style(TextSize::default());
        let room = Rect::new(0., 0., 240., 80.);
        let mut f = Field::new(Kind::Multi, "draft");
        f.limit = 1_100_000;
        let mut e = Editor::new(f);
        e.load(&"x".repeat(1_000_000));
        e.select(1_000_000, 1_000_000);
        let draw = |e: &Editor| {
            e.full
                .borrow_mut()
                .set(
                    &e.value,
                    &t,
                    Setting::words(style, 252.),
                    false,
                    Some(room.h),
                )
                .unwrap();
            e.arrange(&t, style, room).unwrap();
            e.layout.borrow().measured + e.full.borrow().measured
        };
        let first = draw(&e);
        assert!(e.type_char('a'));
        let second = draw(&e);
        assert!(second - first <= 8192, "{} bytes", second - first);
        assert!(e.undo(false));
        assert!(draw(&e) - second <= 8192);
        let l = e.layout.borrow();
        assert_eq!(l.blocks.iter().map(|b| b.len).sum::<usize>(), 1_000_000);
        assert_eq!(l.blocks.iter().filter(|b| !b.continued).count(), 1);
    }
    #[test]
    fn one_more_log_paragraph_costs_one_layout_even_after_eviction() {
        let t = Typesetter::new(&Drawing::new().unwrap(), "ko", Reading::LeftToRight);
        let mut e = Editor::new(Field::new(Kind::Log, "log"));
        e.load(
            &(0..1100)
                .map(|n| format!("로그 {n}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let style = Role::Body.style(TextSize::default());
        let room = Rect::new(0., 0., 240., 80.);
        e.arrange(&t, style, room).unwrap();
        e.append("\n끝");
        e.arrange(&t, style, room).unwrap();
        assert_eq!(e.layout.borrow().made, 1101);
        t.set_scale(1.5);
        e.arrange(&t, style, room).unwrap();
        assert_eq!(e.layout.borrow().made, 2202);
    }
}
