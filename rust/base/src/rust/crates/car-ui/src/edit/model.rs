//! Clean UTF-16 offsets throughout, including selection direction across a wrap.
use super::{Editor, Kind};
use car_platform::ui::text::breaks;
use std::ops::Range;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub caret: usize,
    pub upstream: bool,
}
impl Selection {
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Delta {
    bytes: Range<usize>,
    unit: usize,
    removed: String,
    selection: Selection,
}
#[derive(Default, Clone, Debug, PartialEq)]
pub(super) struct History {
    undo: Vec<Delta>,
    redo: Vec<Delta>,
    pub(super) typing: bool,
}

pub(super) fn units(s: &str) -> usize {
    s.encode_utf16().count()
}
fn cost(s: &str) -> usize {
    units(s) + s.matches('\n').count()
}
pub(super) fn byte(s: &str, n: usize) -> usize {
    let mut i = 0;
    for (b, c) in s.char_indices() {
        if i >= n {
            return b;
        }
        i += c.len_utf16();
    }
    s.len()
}
pub(super) fn slice(s: &str, r: Range<usize>) -> &str {
    &s[byte(s, r.start)..byte(s, r.end)]
}
pub(super) fn stops(s: &str, word: bool) -> Vec<usize> {
    breaks(&s.encode_utf16().collect::<Vec<_>>(), word)
}
impl Editor {
    pub fn selection(&self) -> Selection {
        self.sel
    }
    pub fn select(&mut self, anchor: usize, caret: usize) {
        let snap = |n: usize| {
            if n == 0 {
                0
            } else if n >= self.utf16.len() {
                self.utf16.len()
            } else {
                car_platform::ui::text::adjacent(&self.utf16, n - 1, true)
            }
        };
        self.sel = Selection {
            anchor: snap(anchor),
            caret: snap(caret),
            upstream: false,
        };
        self.inbox.select(self.sel.range());
        self.history.typing = false;
        self.caret_on = true;
        self.goal = None;
        self.follow.set(true);
    }
    pub fn selected(&self) -> Option<&str> {
        (self.field.kind != Kind::Password).then(|| slice(&self.value, self.sel.range()))
    }
    pub fn append(&mut self, text: &str) {
        if self.field.kind != Kind::Log || text.is_empty() {
            return;
        }
        let tail = {
            let l = self.layout.borrow();
            // The setup's well stands on whole rows: at its end a part of one is left under it, and that is still the end.
            let row = l.blocks.last().map_or(0., |b| b.text.extent().height);
            l.height - (l.dy + l.room.h) < row.max(0.5)
        };
        let joined = self.value.ends_with('\r') && text.starts_with('\n');
        if joined {
            // The previous last line has lost its CR. Do not reuse it by length.
            self.layout.borrow_mut().invalidate_tail();
            self.full.borrow_mut().invalidate_tail();
        }
        let n = self.value.len();
        self.splice(
            n - usize::from(joined)..n,
            self.utf16.len() - usize::from(joined),
            &self.field.clean(text),
        );
        let pos = self.utf16.len();
        if tail && self.sel.range().is_empty() {
            self.select(pos, pos);
        } else {
            self.select(self.sel.anchor, self.sel.caret);
            self.follow.set(false);
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    fn offset(&self, n: usize) -> usize {
        if n >= self.utf16.len() {
            return self.value.len();
        }
        if self.value.len() == self.utf16.len() {
            return n;
        }
        if n <= self.utf16.len() / 2 {
            return byte(&self.value, n);
        }
        let mut unit = self.utf16.len();
        for (at, c) in self.value.char_indices().rev() {
            unit -= c.len_utf16();
            if unit <= n {
                return at;
            }
        }
        0
    }

    fn splice(&mut self, r: Range<usize>, unit: usize, insert: &str) {
        let removed = &self.value[r.clone()];
        self.newlines =
            self.newlines - removed.matches('\n').count() + insert.matches('\n').count();
        self.utf16
            .splice(unit..unit + units(removed), insert.encode_utf16());
        self.inbox.splice(r.clone(), insert);
        self.value.replace_range(r, insert);
        self.dirty.set(true);
    }

    pub fn undo(&mut self, redo: bool) -> bool {
        self.history.typing = false;
        let Some(delta) = (if redo {
            self.history.redo.pop()
        } else {
            self.history.undo.pop()
        }) else {
            return false;
        };
        let reverse = Delta {
            bytes: delta.bytes.start..delta.bytes.start + delta.removed.len(),
            unit: delta.unit,
            removed: self.value[delta.bytes.clone()].into(),
            selection: self.sel,
        };
        self.splice(delta.bytes, delta.unit, &delta.removed);
        self.sel = delta.selection;
        self.inbox.select(self.sel.range());
        if redo {
            self.history.undo.push(reverse)
        } else {
            self.history.redo.push(reverse)
        }
        self.follow.set(true);
        self.goal = None;
        true
    }
    pub fn insert(&mut self, input: &str) -> bool {
        self.replace(input, false, self.sel.range())
    }
    pub(super) fn replace(&mut self, input: &str, typing: bool, range: Range<usize>) -> bool {
        if !self.field.writable() {
            return false;
        }
        let mut s = self.field.clean(input);
        if let Some(digit) = self.decimal
            && !s.is_ascii()
        {
            s = s
                .chars()
                .map(|c| digit(c).and_then(|n| char::from_digit(n, 10)).unwrap_or(c))
                .collect();
        }
        let start = self.offset(range.start);
        let end = self.offset(range.end);
        let room = self
            .field
            .limit
            .saturating_sub(self.utf16.len() + self.newlines - cost(&self.value[start..end]));
        if cost(&s) > room {
            let data: Vec<_> = s.encode_utf16().collect();
            let mut fit = 0;
            let mut used = 0;
            for i in breaks(&data, false).into_iter().skip(1) {
                used += i - fit + data[fit..i].iter().filter(|&&u| u == 10).count();
                if used > room {
                    break;
                }
                fit = i;
            }
            s.truncate(byte(&s, fit));
        }
        if s.is_empty() && (!input.is_empty() || range.is_empty()) {
            return false;
        }
        if self.field.kind == Kind::Number
            && !self.value[..start]
                .bytes()
                .chain(s.bytes())
                .chain(self.value[end..].bytes())
                .enumerate()
                .all(|(i, b)| b.is_ascii_digit() || (i == 0 && b == b'-'))
        {
            return false;
        }
        let h = &mut self.history;
        if self.field.kind != Kind::Password {
            if typing
                && h.typing
                && range.is_empty()
                && let Some(last) = h.undo.last_mut()
                && last.bytes.end == start
            {
                last.bytes.end += s.len();
            } else {
                if h.undo.len() == 100 {
                    h.undo.remove(0);
                }
                h.undo.push(Delta {
                    bytes: start..start + s.len(),
                    unit: range.start,
                    removed: self.value[start..end].into(),
                    selection: self.sel,
                });
            }
        }
        h.redo.clear();
        self.splice(start..end, range.start, &s);
        let at = range.start + units(&s);
        self.select(at, at);
        self.history.typing = typing && range.is_empty();
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Field, TextField};
    #[test]
    fn offsets_and_native_input_budget() {
        let mut e = Editor::new(Field::new(Kind::Multi, ""));
        e.field.limit = 8;
        assert!(e.insert("😀\r\n한e\u{301}🇰🇷"));
        assert_eq!(e.value(), "😀\n한e\u{301}");
        e.select(5, 1);
        assert_eq!(e.selected(), Some("\n한e\u{301}"));
        assert!(!e.insert("👩🏽‍💻"));
        assert!(e.insert("🇰🇷"));
        assert_eq!(e.value(), "😀🇰🇷");
        assert!(e.undo(false));
        assert_eq!(e.sel.anchor, 6);
        assert!(e.undo(true));
        assert_eq!(stops("한👩🏽‍💻", false), [0, 1, 8]);
    }
    #[test]
    fn typing_groups_and_the_last_hundred_steps() {
        let mut e = Editor::new(Field::new(Kind::Line, ""));
        for _ in 0..3 {
            e.replace("x", true, e.sel.range());
        }
        assert!(e.undo(false));
        assert_eq!(e.value(), "");
        for _ in 0..101 {
            e.insert("x");
        }
        for _ in 0..100 {
            assert!(e.undo(false));
        }
        assert_eq!(e.value(), "x");
        assert!(!e.undo(false));
        e.insert("z");
        assert!(!e.undo(true));
    }
    #[test]
    fn secrets_never_leave_and_logs_refuse_changes() {
        let mut e = Editor::new(Field::new(Kind::Password, ""));
        e.insert("abc");
        e.select(0, 3);
        assert_eq!(e.selected(), None);
        assert!(!e.undo(false));
        let mut e = Editor::new(Field::new(Kind::Log, ""));
        e.append("one");
        assert!(!e.insert("two"));
        assert_eq!(e.value(), "one");
    }
}

#[test]
fn a_million_letters_do_not_make_a_million_byte_undo() {
    use super::{Field, TextField};
    let mut e = Editor::new(Field::new(Kind::Multi, ""));
    e.load(&"x".repeat(1_000_000));
    e.select(1_000_000, 1_000_000);
    assert!(e.replace("", false, 999_999..1_000_000));
    assert_eq!(e.history.undo[0].removed.len(), 1);
    for n in (999_900..999_999).rev() {
        assert!(e.replace("", false, n..n + 1));
    }
    assert_eq!(
        e.history
            .undo
            .iter()
            .map(|d| d.removed.len())
            .sum::<usize>(),
        100
    );
    for _ in 0..100 {
        assert!(e.undo(false));
    }
    assert_eq!(e.value().len(), 1_000_000);
}
