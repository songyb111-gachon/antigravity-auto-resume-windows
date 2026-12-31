use super::{
    Editor, Kind,
    model::{stops, units},
};
use car_platform::ui::{Drawn, Point, clipboard::Clipboard, window::Key};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    All,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reply {
    Pass,
    Taken,
    Menu,
}

pub(super) struct Drag {
    start: Range<usize>,
    count: u8,
    at: Point,
}

pub(super) fn words(s: &str) -> Vec<usize> {
    let all = stops(s, true);
    let data: Vec<_> = s.encode_utf16().collect();
    all.windows(2)
        .filter_map(|w| {
            let space = char::from_u32(data[w[0]] as u32).is_some_and(char::is_whitespace);
            (!space).then_some(w[0])
        })
        .collect()
}
fn near(all: &[usize], at: usize, on: bool, len: usize) -> usize {
    if on {
        all.iter().copied().find(|&p| p > at).unwrap_or(len)
    } else {
        all.iter().copied().rev().find(|&p| p < at).unwrap_or(0)
    }
}
pub(super) fn segment(s: &str, at: usize) -> Range<usize> {
    let bounds = stops(s, true);
    let i = bounds
        .partition_point(|&x| x <= at)
        .saturating_sub(1)
        .min(bounds.len().saturating_sub(2));
    bounds[i]..bounds.get(i + 1).copied().unwrap_or(bounds[i])
}
impl Editor {
    pub fn run(&mut self, a: Action, c: &mut dyn Clipboard) -> bool {
        let range = self.sel.range();
        match a {
            Action::Undo | Action::Redo => self.undo(a == Action::Redo),
            Action::All => {
                self.select(0, units(&self.value));
                true
            }
            Action::Delete => !range.is_empty() && self.insert(""),
            Action::Cut | Action::Copy => {
                if range.is_empty() || a == Action::Cut && !self.field.writable() {
                    return false;
                }
                let Some(text) = self.selected() else {
                    return false;
                };
                c.put(text) && (a == Action::Copy || self.insert(""))
            }
            Action::Paste => {
                self.field.writable() && c.get().is_some_and(|s| !s.is_empty() && self.insert(&s))
            }
        }
    }
    pub fn type_char(&mut self, ch: char) -> bool {
        if self.composing() || ch.is_control() {
            return false;
        }
        let mut buf = [0; 4];
        self.replace(ch.encode_utf8(&mut buf), true, self.sel.range())
    }
    fn neighbour(&self, on: bool, word: bool) -> usize {
        if word {
            near(&words(&self.value), self.sel.caret, on, self.utf16.len())
        } else {
            car_platform::ui::text::adjacent(&self.utf16, self.sel.caret, on)
        }
    }
    fn point(&mut self, to: usize, extend: bool, up: bool) {
        self.select(if extend { self.sel.anchor } else { to }, to);
        self.sel.upstream = up && self.sel.caret == to;
    }
    /// Virtual keys from window::Event::Key. WM_CHAR supplies printable scalars only.
    pub fn key(&mut self, key: Key, c: &mut dyn Clipboard) -> Drawn<Reply> {
        let Key {
            code, down, held, ..
        } = key;
        self.entering = false;
        if self.composing() || !down || held.alt {
            return Ok(Reply::Pass);
        }
        let (ctrl, shift) = (held.control, held.shift);
        let action = match code {
            0x5d => return Ok(Reply::Menu),
            0x79 if shift => return Ok(Reply::Menu),
            0x41 if ctrl => Action::All,
            0x43 | 0x2d if ctrl => Action::Copy,
            0x58 if ctrl => Action::Cut,
            0x56 if ctrl => Action::Paste,
            0x2d if shift => Action::Paste,
            0x2e if shift && !self.sel.range().is_empty() => Action::Cut,
            0x59 if ctrl => Action::Redo,
            0x5a if ctrl && shift => Action::Redo,
            0x5a if ctrl => Action::Undo,
            8 | 0x2e => {
                let mut range = self.sel.range();
                if range.is_empty() {
                    let to = self.neighbour(code == 0x2e, ctrl);
                    range = range.start.min(to)..range.end.max(to);
                }
                self.replace("", false, range);
                return Ok(Reply::Taken);
            }
            13 if self.field.kind == Kind::Multi => {
                self.entering = true;
                self.insert("\n");
                return Ok(Reply::Taken);
            }
            0x21..=0x28 => {
                self.navigate(code, ctrl, shift)?;
                return Ok(Reply::Taken);
            }
            _ => return Ok(Reply::Pass),
        };
        self.run(action, c);
        Ok(Reply::Taken)
    }
    fn navigate(&mut self, k: u16, ctrl: bool, shift: bool) -> Drawn<()> {
        self.refresh()?;
        let l = self.layout.borrow();
        if l.blocks.is_empty() {
            return Ok(());
        }
        let at = self.sel.caret;
        let mut goal = None;
        let len = units(&self.value);
        let (to, up) = match k {
            0x25 | 0x27 => self.across(k == 0x27, ctrl, shift)?,
            0x23 | 0x24 if ctrl => (if k == 0x23 { len } else { 0 }, false),
            0x26 | 0x28 if ctrl => {
                let starts: Vec<_> = l
                    .blocks
                    .iter()
                    .filter(|b| !b.continued)
                    .map(|b| b.start)
                    .collect();
                (near(&starts, at, k == 0x28, len), false)
            }
            _ => {
                let b = l.standing(at, self.sel.upstream);
                let r = l.caret(at, self.sel.upstream)?;
                if k == 0x23 || k == 0x24 {
                    let y = r.centre().y - l.at(b).y;
                    let rows = b.text.lines();
                    let Some(row) = rows.iter().find(|row| row.top + row.height > y) else {
                        return Ok(());
                    };
                    if k == 0x23 {
                        let end = b.start + row.end;
                        (end, row.wrapped || l.cut(b, end))
                    } else {
                        (b.start + row.range.start, false)
                    }
                } else {
                    let x = self.goal.unwrap_or(r.x);
                    goal = Some(x);
                    let amount = if k <= 0x22 {
                        (l.room.h - r.h).max(r.h)
                    } else {
                        r.h
                    };
                    let y = r.centre().y
                        + if k == 0x21 || k == 0x26 {
                            -amount
                        } else {
                            amount
                        };
                    if y < l.room.y - l.dy {
                        (0, false)
                    } else if y >= l.room.y - l.dy + l.height {
                        (len, false)
                    } else {
                        l.hit(Point::new(x, y))?
                    }
                }
            }
        };
        drop(l);
        self.point(to, shift, up);
        self.goal = goal;
        Ok(())
    }
    fn group(&self, pos: usize, count: u8) -> Range<usize> {
        match count {
            2 => segment(&self.value, pos),
            3.. => {
                let l = self.layout.borrow();
                let mut starts = l.blocks.iter().filter(|b| !b.continued).map(|b| b.start);
                let mut a = 0;
                for start in starts.by_ref() {
                    if start > pos {
                        return a..start;
                    }
                    a = start;
                }
                a..self.utf16.len()
            }
            _ => pos..pos,
        }
    }
    /// The router counts successive presses within Windows' double-click time and box.
    pub fn press(&mut self, p: Point, count: u8, shift: bool) -> Drawn<()> {
        self.finish();
        self.refresh()?;
        if self.layout.borrow().blocks.is_empty() {
            return Ok(());
        }
        let (pos, up) = self.layout.borrow().pointer(p, count > 1)?;
        let r = self.group(pos, count);
        if count > 1 {
            self.select(r.start, r.end)
        } else {
            self.point(pos, shift, up)
        }
        self.drag = Some(Drag {
            start: if count > 1 {
                r
            } else {
                self.sel.anchor..self.sel.anchor
            },
            count,
            at: p,
        });
        Ok(())
    }
    pub fn release(&mut self) {
        self.drag = None;
    }
    pub fn drag(&mut self, p: Point) -> Drawn<()> {
        self.refresh()?;
        let Some(d) = &mut self.drag else {
            return Ok(());
        };
        d.at = p;
        let (start, count) = (d.start.clone(), d.count);
        let r = self.layout.borrow().room;
        let inside = Point::new(
            p.x.clamp(r.x, (r.end_x() - 0.01).max(r.x)),
            p.y.clamp(r.y, (r.end_y() - 0.01).max(r.y)),
        );
        let (pos, up) = self.layout.borrow().pointer(inside, count > 1)?;
        let r = self.group(pos, count);
        if r.start < start.start {
            self.select(start.end, r.start)
        } else {
            self.select(start.start, r.end)
        }
        self.sel.upstream = up && count == 1;
        self.follow.set(false);
        Ok(())
    }
    /// Whether the pointer that selects is held past the edge the field scrolls to: it goes on there while it is.
    pub fn pulls(&self) -> bool {
        let Some(d) = &self.drag else { return false };
        let r = self.layout.borrow().room;
        if self.field.multiline() {
            d.at.y < r.y || d.at.y >= r.end_y()
        } else {
            d.at.x < r.x || d.at.x >= r.end_x()
        }
    }
    /// While captured, once per scroll tick. The farther outside, the faster.
    pub fn tick_drag(&mut self) -> Drawn<bool> {
        let Some(d) = &self.drag else {
            return Ok(false);
        };
        let p = d.at;
        let mut l = self.layout.borrow_mut();
        let r = l.room;
        let to = l.dy + (p.y - r.end_y()).max(0.) + (p.y - r.y).min(0.);
        let limited = to.clamp(l.dy - r.h, l.dy + r.h);
        let mut moved = l.scroll(limited);
        if !self.field.multiline() {
            let delta = (p.x - r.end_x()).max(0.) + (p.x - r.x).min(0.);
            let delta = delta.clamp(-r.w, r.w);
            let max = (l.blocks[0].text.extent().width - r.w).max(0.);
            let dx = if l.rtl() {
                (l.dx + delta).clamp(-max, 0.)
            } else {
                (l.dx + delta).clamp(0., max)
            };
            moved |= l.dx != dx;
            l.dx = dx;
        }
        drop(l);
        if moved {
            self.drag(p)?;
        }
        Ok(moved)
    }
    pub fn wheel(&mut self, notches: f32, wheel: crate::scroll::Wheel) -> bool {
        let mut l = self.layout.borrow_mut();
        let Some(b) = l.blocks.first() else {
            return false;
        };
        let line = b.text.extent().line();
        let amount = match wheel {
            crate::scroll::Wheel::Lines(n) => line * n as f32,
            crate::scroll::Wheel::Page => (l.room.h - line).max(line),
        };
        let to = l.dy - notches * amount;
        l.scroll(to)
    }
}
