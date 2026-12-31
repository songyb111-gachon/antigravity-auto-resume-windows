use crate::actions::{self, number, table::Record};
use car_platform::ui::popup::compare;
use std::cmp::Ordering;
pub(crate) struct Order {
    pub col: usize,
    pub down: bool,
    pub chosen: bool,
}
impl Default for Order {
    fn default() -> Self {
        Self {
            col: 3,
            down: true,
            chosen: false,
        }
    }
}
fn stamp(r: &Record, field: &str) -> f64 {
    number(r.0.record().to_row(), field)
}
fn times(a: f64, b: f64, down: bool) -> Ordering {
    match (a > 0., b > 0.) {
        (false, true) => Ordering::Greater,
        (true, false) => Ordering::Less,
        _ if down => b.total_cmp(&a),
        _ => a.total_cmp(&b),
    }
}
impl Order {
    pub fn click(&mut self, col: usize) {
        if col >= 6 {
            return;
        }
        self.chosen = true;
        self.down = if col == self.col {
            !self.down
        } else {
            col >= 3
        };
        self.col = col;
    }
    pub fn pending(&self, rows: &mut [Record], locale: &str) -> Option<(usize, bool)> {
        if !self.chosen {
            return None;
        }
        self.sort(rows, locale, true);
        Some((self.col, self.down))
    }
    fn sort(&self, rows: &mut [Record], locale: &str, pending: bool) {
        rows.sort_by(|a, b| {
            let cmp = match (pending, self.col) {
                (_, 0..=2) => compare(locale, &a.1.cells[self.col], &b.1.cells[self.col]),
                (true, 4) => {
                    stamp(a, "recovery_attempts").total_cmp(&stamp(b, "recovery_attempts"))
                }
                (true, 5) => a.1.switch.cmp(&b.1.switch),
                _ => {
                    let field = match (pending, self.col) {
                        (true, _) => "eligible_at",
                        (false, 4) => "outcome_at",
                        _ => "detected_at",
                    };
                    return times(stamp(a, field), stamp(b, field), self.down);
                }
            };
            if self.down { cmp.reverse() } else { cmp }
        });
    }
    pub fn sorted(&self, mut rows: Vec<Record>, locale: &str) -> Vec<Record> {
        if self.chosen {
            self.sort(&mut rows, locale, false);
            return rows;
        }
        let key = "detected_at";
        // Keep the bridge order, even across timestamp ties and missing times.
        let (mut extra, base): (Vec<_>, Vec<_>) = rows
            .into_iter()
            .partition(|r| actions::edition(r.0.record().to_row()));
        extra.sort_by(|a, b| times(stamp(a, key), stamp(b, key), true));
        let mut extra = extra.into_iter().peekable();
        let mut mixed = vec![];
        for r in base {
            while extra
                .peek()
                .is_some_and(|other| stamp(other, key) > stamp(&r, key).max(0.))
            {
                mixed.push(extra.next().unwrap())
            }
            mixed.push(r)
        }
        mixed.extend(extra);
        mixed
    }
}
