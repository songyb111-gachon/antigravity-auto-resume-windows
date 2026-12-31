//! DashboardPages.BuildStatistics and DashboardActions.ApplyStatistics.
use crate::{
    data::{Data, Read},
    display::{Words, number, object, text},
    page::{Effect, Key, Message, Page, View},
};
use car_machine::json::{Map, Value};
use car_platform::ui::window::Event;
use car_ui::{layout::Style, theme::Token, tree::NodeId};
#[cfg(test)]
#[path = "statistics/audit.rs"]
pub(crate) mod audit;
#[path = "statistics/chart.rs"]
mod chart;
#[path = "statistics/period.rs"]
mod period;
#[cfg(test)]
#[path = "statistics/pixels.rs"]
mod pixels;
#[path = "statistics/rows.rs"]
pub(crate) mod rows;
#[cfg(test)]
#[path = "statistics/tests.rs"]
mod tests;
use chart::{Bar, Chart};
use rows::{Group, Row};

pub fn create() -> Box<dyn Page> {
    Box::<Statistics>::default()
}
#[derive(Default)]
struct Statistics {
    period: period::Period,
    parts: Option<Parts>,
}
struct Parts {
    wait: Group,
    facts: [Row; 8],
    chart: NodeId,
    last: Option<Map>,
    loaded: bool,
}
const FACTS: [Key; 8] = [
    "overview.detected",
    "overview.sent",
    "overview.recovered",
    "overview.success",
    "stats.median_wait",
    "stats.median_recovery",
    "stats.retry_now",
    "stats.by_category",
];

fn duration(w: &Words<'_>, seconds: f64) -> String {
    let n = seconds.round_ties_even() as u32;
    let (major, a, minor, b) = match n {
        0..=59 => return w.field("time.seconds", "n", n),
        60..=3599 => ("time.minutes", n / 60, "time.seconds", n % 60),
        _ => ("time.hours", n / 3600, "time.minutes", n / 60 % 60),
    };
    let mut line = w.field(major, "n", a);
    if b != 0 {
        line.push(' ');
        line.push_str(&w.field(minor, "n", b))
    }
    line
}
fn read(w: &Words<'_>, stats: &Map) -> ([String; 8], Vec<Bar>) {
    let translated = |prefix: &str, key: &str| {
        w.data
            .lookup(w.locale, &format!("{prefix}{key}"))
            .unwrap_or_else(|| key.to_owned())
    };
    let count = |k| (number(stats, k) as i32).to_string();
    let time = |k| {
        if matches!(stats.get(k), Some(Value::Float(_) | Value::Int(_))) {
            duration(w, number(stats, k))
        } else {
            "-".into()
        }
    };
    let mut kinds = Vec::new();
    if let Some(map) = object(stats, "by_category") {
        for (key, _) in map.iter() {
            if let Some(k) = key.as_str() {
                kinds.push(format!(
                    "{} {}",
                    translated("field.recover_", k),
                    number(map, k) as i32
                ))
            }
        }
    }
    let mut bars = vec![];
    let mut recovered = 0;
    if let Some(outcomes) = object(stats, "outcomes") {
        recovered = number(outcomes, "recovered") as i32;
        for (key, _) in outcomes.iter() {
            let Some(k) = key.as_str() else { continue };
            let value = number(outcomes, k) as i32;
            if value > 0 {
                let colour = match object(stats, "outcome_groups").and_then(|m| text(m, k)) {
                    Some("success") => Token::Accent,
                    Some("failure") => Token::Warning,
                    _ => Token::Paused,
                };
                bars.push(Bar {
                    label: translated("code.", k),
                    value,
                    colour,
                })
            }
        }
    }
    bars.sort_by(|a, b| {
        b.value
            .cmp(&a.value)
            .then_with(|| a.label.encode_utf16().cmp(b.label.encode_utf16()))
    });
    (
        [
            count("interruptions_detected"),
            count("continuations_submitted"),
            recovered.to_string(),
            w.rate(stats),
            time("median_wait_seconds"),
            time("median_recovery_seconds"),
            count("retry_now_requests"),
            if kinds.is_empty() {
                "-".into()
            } else {
                kinds.join("\r\n")
            },
        ],
        bars,
    )
}

impl Page for Statistics {
    fn perform(&mut self, m: Message, v: &mut View<'_>, out: &mut Vec<Effect>) {
        if let Message::Virtual("stats.period", a, part) = m {
            self.period.perform(a, crate::page::choice(part), v, out);
        } else {
            self.receive(m, v.data, out)
        }
    }
    fn build(&mut self, v: &mut View<'_>) {
        let root = rows::page(v);
        self.period.build(v, root);
        let grid = rows::pair(v, root);
        let numbers = rows::card(v, grid, "nav.statistics");
        let wait = Group::default();
        let facts = std::array::from_fn(|i| {
            Row::add(v, numbers, FACTS[i], &wait, if i == 7 { 128. } else { 56. })
        });
        Row::align(v, &facts);
        let outcomes = rows::card(v, grid, "stats.outcomes");
        let chart = v
            .tree
            .add(
                outcomes,
                Style::default(),
                Some(Box::new(Chart::new(v.word("stats.outcomes"), wait.clone()))),
            )
            .unwrap();
        v.nodes.name("stats.chart", chart);
        self.period.overlay(v, root);
        self.parts = Some(Parts {
            wait,
            facts,
            chart,
            last: None,
            loaded: false,
        })
    }
    fn update(&mut self, v: &mut View<'_>) {
        self.period.update(v);
        let p = self.parts.as_mut().unwrap();
        let data = v.data;
        let answer = data.results.get(&Read::Statistics);
        if p.loaded && p.last.as_ref() == answer && p.wait.borrow().waiting() == data.stats_wait {
            return;
        }
        p.loaded = true;
        p.last = answer.cloned();
        rows::waiting(v, &p.wait, data.stats_wait);
        let (facts, bars) = answer.map_or_else(
            || (std::array::from_fn(|_| "-".to_owned()), vec![]),
            |stats| {
                read(
                    &Words {
                        locale: v.locale,
                        data,
                    },
                    stats,
                )
            },
        );
        for (row, line) in p.facts.iter().zip(facts) {
            row.write(v, &line)
        }
        let empty = v.word(if data.stats_wait {
            "status.loading"
        } else if answer.is_some() {
            "stats.none"
        } else {
            "pending.unavailable"
        });
        v.tree
            .change::<Chart>(p.chart, |c| c.write(v.clock, bars, empty));
    }
    fn receive(&mut self, m: Message, _: &Data, _: &mut Vec<Effect>) {
        if let Message::Access("stats.period", a) = m {
            self.period.access(a)
        }
    }
    fn render(
        &mut self,
        frame: car_ui::render_job::window::Frame<'_>,
        v: &mut View<'_>,
        _: &car_ui::render_job::Answers,
        _: &mut Vec<String>,
    ) {
        // Canned statistics have already passed through Data::complete. The field
        // is not a button, so its hover does not go through dashboard_job's router.
        let r = v.tree.rect(v.nodes.id("stats.period").unwrap());
        let pointer = if frame.text("hover") == Some("stats.period") {
            car_platform::ui::window::Pointer::Moved(car_platform::ui::Point::new(
                r.x + 1.,
                r.y + 1.,
            ))
        } else {
            car_platform::ui::window::Pointer::Left
        };
        self.period.input(&Event::Pointer(pointer), v, &mut vec![]);
    }
    fn input(
        &mut self,
        e: &Event,
        _: Option<Key>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) -> bool {
        self.period.input(e, v, out)
    }
}
