use super::*;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Period {
    Last { count: i64, hours: bool },
    Range { first: String, last: String },
}
impl Period {
    pub fn label(&self, w: &Words<'_>) -> String {
        match self {
            Self::Last { count, hours } => {
                let unit = if *hours { "hours" } else { "days" };
                let k = format!("history.filter.last_{unit}");
                if *count == 1 {
                    w.s(&format!("{k}_one"))
                } else {
                    w.field(&k, "n", count)
                }
            }
            Self::Range { first, last } if first == last => first.clone(),
            Self::Range { first, last } => format!("{first} – {last}"),
        }
    }
    pub fn includes(&self, w: &Words<'_>, at: f64) -> bool {
        if at <= 0. {
            return false;
        }
        match self {
            Self::Last { count, hours } => {
                at >= w.data.now - *count as f64 * if *hours { 3600. } else { 86400. }
            }
            Self::Range { first, last } => {
                let day = day(w, at);
                *first <= day && day <= *last
            }
        }
    }
}
pub(super) fn day(w: &Words<'_>, at: f64) -> String {
    w.when(at)
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .into()
}
/// Calendar subtraction avoids skipping a day when the local UTC offset changes.
pub(super) fn days(w: &Words<'_>, oldest: Option<&str>) -> Vec<String> {
    let today = day(w, w.data.now);
    let mut parts = today.split('-').filter_map(|v| v.parse::<u32>().ok());
    let (Some(mut y), Some(mut m), Some(mut d)) = (parts.next(), parts.next(), parts.next()) else {
        return vec![];
    };
    let mut result = vec![today];
    for _ in 0..3660 {
        if d > 1 {
            d -= 1
        } else {
            if m == 1 {
                y = y.saturating_sub(1);
                m = 12
            } else {
                m -= 1
            }
            d = match m {
                2 if y.is_multiple_of(400) || y.is_multiple_of(4) && !y.is_multiple_of(100) => 29,
                2 => 28,
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
        }
        result.push(format!("{y:04}-{m:02}-{d:02}"));
        if result.len() >= 31 && oldest.is_none_or(|day| result.last().unwrap().as_str() <= day) {
            break;
        }
    }
    result.reverse();
    result
}
pub(super) fn choices(w: &Words<'_>, r: &Record) -> [(String, String); 3] {
    let m = r.0.record().to_row();
    let cells = &r.1.cells;
    let name = match text(m, "thread_id").filter(|s| !s.is_empty()) {
        Some(t) => format!("thread {t}\u{1f}{}", text(m, "home").unwrap_or_default()),
        None => format!("name {}", cells[0]),
    };
    let (kind, outcome) = if actions::edition(m) {
        (
            (
                format!("row {}", text(m, "row_kind").unwrap()),
                cells[2].clone(),
            ),
            (format!("row {}", cells[1]), cells[1].clone()),
        )
    } else {
        let code = text(m, "code")
            .or_else(|| text(m, "state"))
            .unwrap_or_default();
        (
            (
                format!("reason {}", text(m, "category").unwrap_or_default()),
                table::category(w, m),
            ),
            (
                format!("code {code}"),
                w.data
                    .lookup(w.locale, &format!("code.{code}"))
                    .unwrap_or_else(|| code.replace('_', " ")),
            ),
        )
    };
    [(name, cells[0].clone()), kind, outcome]
}
#[derive(Default)]
pub(super) struct Filter {
    pub keys: [String; 3],
    pub date: usize,
    pub custom: Option<Period>,
    pub choices: [Vec<(String, String)>; 3],
    pub oldest: Option<String>,
    pub total: usize,
    pub any: bool,
}
impl Filter {
    pub fn applied(&self) -> bool {
        self.date != 0 || self.keys.iter().any(|k| !k.is_empty())
    }
    pub fn keep(&mut self, w: &Words<'_>, rows: Vec<Record>, order: &Order) -> Vec<Record> {
        self.choices = Default::default();
        self.total = rows.len();
        self.any = false;
        self.oldest = None;
        let mut seen: [HashSet<String>; 3] = Default::default();
        let mut demo = vec![];
        let mut kept = vec![];
        let period = match self.date {
            1..=3 => Some(Period::Last {
                count: [1, 7, 30][self.date - 1],
                hours: false,
            }),
            _ => self.custom.clone(),
        };
        let mut earliest = f64::INFINITY;
        for row in rows {
            let m = row.0.record().to_row();
            if yes(m, "demo") {
                demo.push(row);
                continue;
            }
            self.any |= actions::real(m);
            let at = number(m, "detected_at");
            if at > 0. {
                earliest = earliest.min(at)
            }
            let mut keep = period.as_ref().is_none_or(|p| p.includes(w, at));
            for (i, pair) in choices(w, &row).into_iter().enumerate() {
                keep &= self.keys[i].is_empty() || self.keys[i] == pair.0;
                if seen[i].insert(pair.0.clone()) {
                    self.choices[i].push(pair)
                }
            }
            if keep {
                kept.push(row)
            }
        }
        self.oldest = earliest.is_finite().then(|| day(w, earliest));
        demo.extend(order.sorted(kept, w.locale));
        demo
    }
}
