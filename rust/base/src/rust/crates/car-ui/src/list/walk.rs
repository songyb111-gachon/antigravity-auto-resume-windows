use super::*;
pub(crate) fn prefix<'a>(
    locale: &str,
    typed: &str,
    from: Option<usize>,
    count: usize,
    word: impl Fn(usize) -> &'a str,
) -> Option<usize> {
    let initial = typed.chars().next()?;
    let repeated = typed
        .chars()
        .all(|c| c.to_uppercase().eq(initial.to_uppercase()));
    let wanted = if repeated {
        &typed[..initial.len_utf8()]
    } else {
        typed
    };
    let start = from.map_or(0, |i| i + usize::from(repeated));
    (0..count)
        .map(|i| (i + start) % count)
        .find(|&i| car_platform::ui::popup::starts(locale, word(i), wanted))
}
impl List {
    pub fn focus_heading(&mut self, at: Where<'_>, i: usize) {
        if !self.sortable || i >= self.columns.len().min(self.sort_limit) {
            return;
        }
        self.heading_focus = Some(i);
        self.view(at);
        let widths = self.fitted.get_mut();
        let start = widths[..i].iter().sum::<i32>();
        let bar = &mut self.bars.get_mut()[1];
        let end = start + widths[i] - bar.extents().viewport;
        bar.jump(bar.target().max(end).min(start));
    }

    /// Tab moves between the headings and the body. At either outer edge
    /// the host takes Tab back to move to another control.
    pub fn heading_key(
        &mut self,
        at: Where<'_>,
        k: car_platform::ui::window::Key,
    ) -> Option<(bool, Option<Event>)> {
        if !self.sortable {
            return None;
        }
        if k.held.alt || k.held.control {
            // A key held with another is the window's. While a heading has the focus no row may take it: Ctrl+Space
            // there turned the selected recovery off.
            return self.heading_focus.map(|_| (false, None));
        }
        let Some(i) = self.heading_focus else {
            if k.down && k.code == 9 && k.held.shift {
                self.focus_heading(at, 0);
                return Some((true, None));
            }
            return None;
        };
        if !k.down {
            return Some((true, None));
        }
        let last = self.columns.len().min(self.sort_limit).saturating_sub(1);
        match k.code {
            9 if k.held.shift => {
                self.heading_focus = None;
                return Some((false, None));
            }
            9 | 27 | 40 => self.heading_focus = None,
            13 | 32 if !k.again => return Some((true, Some(Event::Heading(i)))),
            36 => self.focus_heading(at, 0),
            35 => self.focus_heading(at, last),
            37 | 39 => {
                let forward = (k.code == 39) != (at.flow == crate::layout::Flow::RightToLeft);
                self.focus_heading(
                    at,
                    if forward {
                        (i + 1).min(last)
                    } else {
                        i.saturating_sub(1)
                    },
                );
            }
            _ => {}
        }
        Some((true, None))
    }

    pub fn focused(&self) -> Option<&Row> {
        self.rows.get(self.focused?)
    }
    pub fn letter(&mut self, at: Where<'_>, ch: char) -> Option<Event> {
        if ch.is_control() || self.wait.waiting() || !self.touch.is_ready() {
            return None;
        }
        if at.clock.now().saturating_sub(self.last) >= self.search_timeout {
            self.search.clear()
        }
        self.search.push(ch);
        self.last = at.clock.now();
        let i = prefix(
            &self.locale,
            &self.search,
            self.focused,
            self.rows.len(),
            |i| self.rows[i].first(),
        )?;
        self.choose(at, i)
    }
    fn walk(&mut self, at: Where<'_>, i: usize, focus_only: bool) -> Option<Event> {
        self.search.clear();
        if !focus_only {
            return self.choose(at, i);
        }
        if self.touch.is_ready() && !self.wait.waiting() && i < self.rows.len() {
            self.focused = Some(i);
            self.show(at, i);
            self.rehit(at);
        }
        None
    }
    /// Single selection. Shift moves the selection, Ctrl walks focus.
    pub fn modified(&mut self, at: Where<'_>, k: Key, ctrl: bool, shift: bool) -> Option<Event> {
        if !self.touch.is_ready() || self.wait.waiting() {
            return None;
        }
        let last = self.rows.len().checked_sub(1)?;
        let i = match k {
            Key::Left | Key::Right => {
                self.wheel(
                    at,
                    if k == Key::Right { 120 } else { -120 },
                    Wheel::Lines(1),
                    true,
                );
                return None;
            }
            Key::End => last,
            Key::Home => 0,
            Key::Down => self.focused.map_or(0, |i| (i + 1).min(last)),
            Key::Up => self.focused.unwrap_or(0).saturating_sub(1),
            Key::Space if ctrl && self.focused == self.selected && self.selected.is_some() => {
                self.selected = None;
                return Some(Event::Cleared);
            }
            Key::Space => self.focused?,
            _ => return None,
        };
        self.walk(at, i, ctrl && !shift && k != Key::Space)
    }
    pub fn page(&mut self, at: Where<'_>, forward: bool) -> Option<Event> {
        self.page_with(at, forward, false)
    }
    pub fn page_with(&mut self, at: Where<'_>, forward: bool, focus_only: bool) -> Option<Event> {
        let v = self.view(at);
        let n = self.bars.borrow()[0].extents().viewport as usize;
        let last = self.rows.len().checked_sub(1)?;
        let i = self.focused.unwrap_or(0);
        let edge = (v.first + n - 1).min(last);
        let to = if forward {
            if i < edge {
                edge
            } else {
                (i + n.saturating_sub(1).max(1)).min(last)
            }
        } else if i > v.first {
            v.first
        } else {
            i.saturating_sub(n.saturating_sub(1).max(1))
        };
        self.walk(at, to, focus_only)
    }
    /// Vertical SCROLLINFO counts rows, horizontal SCROLLINFO pixels.
    pub fn wheel(&mut self, at: Where<'_>, delta: i32, wheel: Wheel, across: bool) -> bool {
        if !self.touch.is_ready() {
            return false;
        }
        self.view(at);
        let b = &mut self.bars.get_mut()[usize::from(across)];
        if !b.extents().overflows() {
            return false;
        }
        let delta = if across && at.flow == Flow::LeftToRight {
            delta.saturating_neg()
        } else {
            delta
        };
        let unit = if across {
            (self.char_width * at.scale).round_ties_even().max(1.) as i32
        } else {
            1
        };
        let offset = b.turned(delta, wheel, unit);
        b.jump(b.target().saturating_add(offset));
        self.rehit(at);
        true
    }
}
