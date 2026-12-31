//! Walk the visible caret edges of a single visual row. A logical stop has
//! two possible places at a bidi boundary or at a soft wrap.
use super::{
    Editor, Kind,
    input::words,
    model::{stops, units},
};
use car_platform::ui::{Drawn, Point};
impl Editor {
    pub(super) fn across(&self, right: bool, word: bool, shift: bool) -> Drawn<(usize, bool)> {
        let l = self.layout.borrow();
        let on = right != l.rtl();
        let sel = self.sel;
        let range = sel.range();
        if !shift && !range.is_empty() {
            let a = l.caret(range.start, false)?;
            let b = l.caret(range.end, false)?;
            let end = if (a.y - b.y).abs() < 0.1 {
                (a.x < b.x) == right
            } else {
                on
            };
            return Ok((if end { range.end } else { range.start }, false));
        }
        let b = l.standing(sel.caret, sel.upstream);
        let pos = sel.caret - b.start;
        let here = b.text.caret(pos, sel.upstream)?;
        let lines = b.text.lines();
        let Some(row) = lines.iter().find(|r| r.top + r.height > here.centre().y) else {
            return Ok((sel.caret, false));
        };
        let slice = b.text.slice(row.range.start..row.end);
        let mut all = if word {
            words(slice)
        } else {
            stops(slice, false)
        };
        all.extend([0, units(slice)]);
        if self.field.kind == Kind::Password {
            // A letter of two units is two dots, and the caret never stands between them.
            let letters = stops(&self.value, false);
            let start = b.start + row.range.start;
            all.retain(|i| letters.contains(&(start + i)));
        }
        let mut best = None;
        let mut distance = f32::INFINITY;
        for i in all {
            let at = row.range.start + i;
            for trailing in [false, true] {
                let r = b.text.caret(at, trailing)?;
                let delta = if right { r.x - here.x } else { here.x - r.x };
                if (r.y - here.y).abs() < 0.1 && delta > 0.01 && delta < distance {
                    best = Some((b.start + at, trailing));
                    distance = delta;
                }
            }
        }
        if let Some(next) = best {
            return Ok(next);
        }
        // At the edge, move to the corresponding edge of the adjacent
        // visual row. At the document boundary keep the current affinity.
        let origin = l.at(b);
        let y = origin.y
            + if on {
                row.top + row.height + 0.1
            } else {
                row.top - 0.1
            };
        if y < l.room.y - l.dy || y >= l.room.y - l.dy + l.height {
            return Ok((sel.caret, sel.upstream));
        }
        l.hit(Point::new(
            if right {
                origin.x - 1.
            } else {
                origin.x + l.room.w + 1.
            },
            y,
        ))
    }
}
