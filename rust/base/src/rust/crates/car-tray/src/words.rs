//! TrayWords and TipCard's order of precedence. The DLL supplies the
//! catalog and edition, including for the very first frame.
use crate::wire::{get, number, text};
use car_machine::{
    json::{Str, Value},
    pytext::py_str,
    pyval::truthy,
};
use car_words::words::{LOW_LEFT, countdown, left, window_name};
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Parts {
    pub title: String,
    pub edition: String,
    pub line: Vec<(String, bool)>,
    pub meter: Vec<Row>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub percent: String,
    pub text: String,
    pub fraction: f64,
    pub low: bool,
}
pub fn say(catalog: &Value, key: &str, fallback: &str) -> String {
    if matches!(get(catalog, key), Value::Str(_)) {
        text(catalog, key).to_owned()
    } else {
        fallback.to_owned()
    }
}
pub fn flag(v: &Value, k: &str) -> bool {
    truthy(get(v, k))
}
pub fn paused(v: &Value) -> bool {
    matches!(v,Value::Object(m) if m.contains_key(&Str::new("enabled"))) && !flag(v, "enabled")
}
pub fn light(snapshot: &Value, now: f64, attention: bool) -> &'static str {
    let has = |k| flag(snapshot, k);
    if has("failed") {
        "failed"
    } else if attention || has("held") || has("unconfirmed") || has("unavailable") {
        "attention"
    } else if paused(snapshot) {
        "paused"
    } else if (car_brand::names::writes_reason("app_server_unmatched") && has("unmatched"))
        || has("blocked")
        || has("all_wait")
    {
        "attention"
    } else if has("running") {
        "recovering"
    } else if has("waiting") {
        if number(get(snapshot, "next_at")).is_some_and(|at| at <= now) {
            "checking"
        } else {
            "waiting"
        }
    } else {
        "monitoring"
    }
}
fn count(v: &Value) -> String {
    match v {
        Value::Float(n) if n.fract() == 0.0 => format!("{n:.0}"),
        _ => py_str(v),
    }
}
pub fn parts(snapshot: &Value, catalog: &Value, now: f64, edition: &str) -> Parts {
    let word = |k, f| say(catalog, k, f);
    let mut p = Parts {
        title: word("tray.title", car_brand::names::NAME),
        ..Default::default()
    };
    if !edition.is_empty() && edition != "standard" {
        p.edition = say(catalog, &format!("edition.{edition}"), edition);
    }
    if !truthy(snapshot) {
        return p;
    }
    let has = |k| flag(snapshot, k);
    let attention = || word("activity.attention", "Needs your attention");
    if !paused(snapshot) && !text(snapshot, "all_wait").is_empty() {
        let wait = text(snapshot, "all_wait");
        // Keep both in one run so shortening the tooltip retains the start of the wait.
        let line = if has("failed") {
            format!("{} · {wait}", word("tray.failed", "A recovery failed"))
        } else {
            wait.to_owned()
        };
        p.line.push((line, false));
    } else if has("unavailable") {
        p.line.push((
            word("pending.unavailable", "This cannot be read right now"),
            false,
        ))
    } else if has("failed") {
        p.line
            .push((word("tray.failed", "A recovery failed"), false))
    } else if has("unconfirmed") {
        p.line.push((attention(), false))
    } else if paused(snapshot) {
        p.line.push((word("tray.paused", "Paused"), false))
    } else {
        if has("held") {
            p.line.push((attention(), false))
        }
        for (key, label, fallback) in [
            (
                "running",
                "tray.running",
                concat!("{n} running in ", car_brand::product_text!(app)),
            ),
            ("waiting", "tray.waiting", "{n} waiting"),
        ] {
            if key == "running" && has("recovering") && has(key) {
                p.line.push((
                    format!(
                        "{} {}",
                        word("popup.count_recovering", "Recovering"),
                        count(get(snapshot, key))
                    ),
                    false,
                ));
            } else if has(key) {
                p.line.push((
                    word(label, fallback).replace("{n}", &count(get(snapshot, key))),
                    false,
                ))
            }
        }
        if has("waiting")
            && has("next_at")
            && let Some(due) = number(get(snapshot, "next_at"))
            && let Ok(time) = countdown(&(due - now).into())
        {
            p.line.push((
                word("tray.next", "next check in {time}").replace("{time}", &time),
                true,
            ))
        }
        if p.line.is_empty() {
            p.line.push((word("tray.idle", "Nothing waiting"), false))
        }
    }
    if let Value::Array(windows) = get(get(get(snapshot, "advanced"), "meter"), "windows") {
        let mut previous = None;
        p.meter = car_words::words::grouped(windows)
            .filter_map(|v| row(v, catalog, &mut previous))
            .collect()
    }
    p
}
pub(crate) fn tip_pools() -> bool {
    matches!(car_brand::product_text!(tip_pools, ""), "yes")
}

fn row(window: &Value, catalog: &Value, previous: &mut Option<&'static str>) -> Option<Row> {
    let used = number(get(window, "used_percent"))?;
    let say = |key: &str, fields: &[(&str, String)]| {
        let mut word = text(catalog, key).to_owned();
        if word.is_empty() {
            word = car_words::l10n::text(key, "en", &[]).unwrap_or_else(|| key.to_owned())
        }
        for (k, v) in fields {
            word = word.replace(&format!("{{{k}}}"), v)
        }
        word
    };
    let minutes = number(get(window, "window_minutes"))
        .filter(|n| n.fract() == 0.)
        .unwrap_or_default() as i64;
    let label = window_name(&minutes.into(), &say);
    let percent = left(window).ok()?;

    let phrase = |name: &str| {
        say(
            "usage.window",
            &[
                ("window", name.to_owned()),
                ("percent", percent.to_string()),
            ],
        )
    };
    // A bar stands alone, while the joined system tip names each pool just once.
    let (label, text) = if tip_pools() {
        let text = car_words::words::heading(window, previous, &say, phrase(&label));
        let label = car_words::words::heading(window, &mut None, &say, label);
        (label, text)
    } else {
        let label = car_words::words::heading(window, previous, &say, label);
        let text = phrase(&label);
        (label, text)
    };
    Some(Row {
        percent: phrase("\0")
            .replace('\0', "")
            .trim_matches([' ', ':', '\u{a0}', '\u{202f}'])
            .to_owned(),
        text,
        label,
        fraction: (1. - used / 100.).clamp(0., 1.),
        low: percent <= LOW_LEFT,
    })
}
impl Parts {
    pub fn joined(&self) -> String {
        let mut title = self.title.clone();
        if !self.edition.is_empty() {
            title += " · ";
            title += &self.edition
        }
        if !self.line.is_empty() {
            title += "\n";
            title += &self
                .line
                .iter()
                .map(|(s, _)| s.as_str())
                .collect::<Vec<_>>()
                .join(" · ");
            let rows = self
                .meter
                .iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>()
                .join(" · ");
            if !rows.is_empty() {
                title += "\n";
                title += &rows
            }
        }
        title
    }
    pub fn tooltip(mut self) -> String {
        loop {
            let label = self.joined();
            if self.line.is_empty() || label.chars().count() < 128 {
                return label;
            }
            if self.meter.pop().is_none() {
                if self.line.len() == 1 {
                    return label.chars().take(127).collect();
                }
                self.line.pop();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::decode;
    #[test]
    fn failure_precedes_even_a_long_wait_in_the_hover() {
        for locale in car_words::l10n::LOCALES {
            let catalog = crate::stage::catalog(locale);
            let failed = text(&catalog, "tray.failed");
            let Value::Object(cell) =
                &decode(r#"{"cause":"history_unreadable","count":3,"since":0}"#)
            else {
                unreachable!()
            };
            let wait = car_surface::all_wait::line(locale, cell, 120).unwrap();
            let mut snapshot = car_machine::json::Map::new();
            snapshot.insert("failed".into(), Value::Bool(true));
            snapshot.insert("all_wait".into(), wait.joined().into());
            let s = Value::Object(snapshot);
            let p = parts(&s, &catalog, 1., "advanced_not_loaded");
            assert_eq!(light(&s, 1., false), "failed");
            assert!(
                p.joined()
                    .ends_with(&format!("{failed} · {}", wait.joined()))
            );
            let tip = p.tooltip();
            assert!(
                tip.contains(&format!("{failed} · {}", wait.summary)),
                "{locale}: {tip}"
            );
            assert!(tip.encode_utf16().count() < 128);
        }
    }

    #[test]
    fn all_wait_marks_attention_and_replaces_an_idle_hover() {
        let s = decode(r#"{"all_wait":"diagnostic"}"#);
        for edition in ["standard", "other"] {
            assert_eq!(light(&s, 1., false), "attention");
            assert_eq!(
                parts(&s, &Value::Null, 1., edition).line,
                vec![("diagnostic".to_owned(), false)]
            );
        }
    }

    #[test]
    fn title_state_countdown_and_usage_follow_the_catalog() {
        let snapshot = decode(
            r#"{"held":true,"running":2.0,"waiting":1,"next_at":3610,"advanced":{"meter":{"windows":[{"window_minutes":300.0,"used_percent":99.6}]}}}"#,
        );
        let p = parts(
            &snapshot,
            &decode(r#"{"edition.other":"다른","tray.title":"시험","tray.running":"{n}개"}"#),
            5.,
            "other",
        );
        assert_eq!(
            p.joined(),
            "시험 · 다른\nNeeds your attention · 2개 · 1 waiting · next check in 1:00:05\n5-hour 1% left"
        );
        assert!(p.meter[0].low && p.line[3].1);
        assert_eq!(p.meter[0].percent, "1% left");
        let mut long = p;
        long.title = "🪐".repeat(100);
        assert_eq!(
            long.tooltip(),
            format!("{} · 다른\nNeeds your attention", "🪐".repeat(100))
        );
    }
    #[test]
    fn precedence_and_the_two_uses_of_an_overdue_wait() {
        for (s, state) in [
            (r#"{"failed":true,"held":true}"#, "failed"),
            (r#"{"enabled":false,"held":true}"#, "attention"),
            (r#"{"enabled":false,"running":2}"#, "paused"),
            (r#"{"waiting":1,"next_at":42}"#, "checking"),
        ] {
            assert_eq!(light(&decode(s), 42., false), state)
        }
    }
}

#[test]
fn tooltip_uses_the_recovery_label_for_a_mixed_count() {
    for locale in car_words::l10n::LOCALES {
        let catalog = crate::stage::catalog(locale);
        let p = parts(
            &crate::wire::decode(r#"{"running":2,"recovering":true}"#),
            &catalog,
            0.,
            "",
        );
        assert_eq!(
            p.line[0].0,
            format!("{} 2", text(&catalog, "popup.count_recovering"))
        );
    }
}

#[test]
fn product_contract_pool_groups() {
    let [a, b, ..] = car_machine::domain::profiles::THIS.pools else {
        return;
    };
    let raw = r#"[{"bucket":"B","window_minutes":300,"used_percent":93,"reset_at":400},{"bucket":"A","window_minutes":300,"used_percent":47,"reset_at":220},{"bucket":"B","window_minutes":10080,"used_percent":13,"reset_at":170}]"#.replace("A", a).replace("B", b);
    let windows = car_machine::json::from_str(&raw).unwrap();
    let mut snapshot =
        car_machine::json::from_str(r#"{"advanced":{"meter":{"windows":[]}}}"#).unwrap();
    if let Value::Object(root) = &mut snapshot {
        let Some(Value::Object(advanced)) = root.get_mut("advanced") else {
            panic!()
        };
        let Some(Value::Object(meter)) = advanced.get_mut("meter") else {
            panic!()
        };
        meter.insert("windows".into(), windows);
    }
    let p = parts(&snapshot, &Value::Null, 10., "standard");
    assert_eq!(p.meter.len(), 3);
    assert!(p.meter[0].label.contains(a), "{}", p.joined());
    assert!(p.meter[1].label.contains(b));
    assert_eq!(
        p.meter[2].label.contains(b),
        matches!(car_brand::product_text!(tip_pools, ""), "yes")
    );
    assert_eq!(p.joined().matches(&format!("{b}:")).count(), 1);
}

#[test]
fn product_tip_running_fallback() {
    let snapshot = crate::wire::decode(r#"{"running":2}"#);
    let p = parts(&snapshot, &Value::Null, 0., "");
    assert_eq!(
        p.line[0].0,
        format!("2 running in {}", car_brand::names::APP)
    );
}

#[test]
fn card_boundary_unmatched_wait_needs_attention() {
    let waiting = crate::wire::decode(r#"{"waiting":1}"#);
    assert_eq!(light(&waiting, 0., false), "waiting");
    let unmatched = crate::wire::decode(r#"{"waiting":1,"unmatched":1}"#);
    let expected = if car_brand::names::writes_reason("app_server_unmatched") {
        "attention"
    } else {
        "waiting"
    };
    assert_eq!(light(&unmatched, 0., false), expected);
}
