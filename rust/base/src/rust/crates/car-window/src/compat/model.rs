//! The report is evidence supplied by the watcher. The window never grades it.
use crate::display::{Words, number, object, text};
use car_machine::json::{Map, Value};
use car_ui::theme::Token;

pub(super) const ORDER: [&str; 16] = [
    "engine_present",
    "exact_thread_recovery",
    "usage_limit_detection",
    "usage_reset_hint",
    "usage_probe",
    "thread_eligibility",
    "loaded_state_detection",
    "recovery_turn_tracking",
    "queue_withdraw",
    "outcome_observation",
    "transient_classification",
    "projection_freshness",
    "empty_response_recovery",
    "not_loaded_recovery",
    "goal_continuation",
    "subagent_recovery",
];
pub(super) const STATES: [&str; 6] = [
    "VERIFIED",
    "CHECKED",
    "COMPATIBLE",
    "FAILED_HERE",
    "INCOMPATIBLE",
    "UNKNOWN",
];
fn state(key: Option<&str>) -> &'static str {
    match key {
        Some("VERIFIED" | "verified") => STATES[0],
        Some("CHECKED" | "checked") => STATES[1],
        Some("COMPATIBLE" | "structurally_compatible") => STATES[2],
        Some("FAILED_HERE" | "failed_here") => STATES[3],
        Some("INCOMPATIBLE" | "incompatible") => STATES[4],
        _ => STATES[5],
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Part {
    pub label: String,
    pub word: String,
    pub tone: Token,
}
#[derive(Debug, Default, PartialEq)]
pub(super) struct Report {
    pub facts: Vec<String>,
    pub labels: Vec<String>,
    pub notices: Vec<String>,
    pub parts: Vec<Part>,
    pub legend: String,
}
fn counts(w: &Words<'_>, m: &Map, local: bool) -> String {
    let key = if local {
        "compat.local"
    } else {
        "compat.reported"
    };
    let first = if local { "recovered" } else { "worked" };
    match text(m, "state") {
        Some("none_yet") => return w.s(&format!("{key}.none_yet")),
        Some("rejected") if !local => return w.s("compat.reported.rejected"),
        Some("reported") if !local => {}
        Some("counted") if local => {}
        _ => return "-".into(),
    }
    let mut s = w.s(&format!("{key}.counts"));
    for field in [first, "failed", "neither"] {
        let n = number(m, field);
        let n = if n.is_finite() { n as u64 } else { 0 };
        s = s.replace(&format!("{{{field}}}"), &w.embed(n))
    }
    let both = number(m, "both");
    if !local && both > 0. {
        s.push_str(" · ");
        s.push_str(&w.field("compat.reported.both", "both", both as u64))
    }
    s
}
fn source(w: &Words<'_>, view: &Map) -> String {
    let Some(data) = object(view, "data") else {
        return "-".into();
    };
    let key = match text(data, "source") {
        Some(name @ ("cache" | "bundled")) => name,
        _ => return w.s("compat.source.none"),
    };
    let label = w.s(&format!("compat.source.{key}"));
    let seq = format!("{key}_sequence");
    if matches!(
        data.get(seq.as_str()),
        Some(Value::Int(_) | Value::Float(_))
    ) {
        w.field(
            "compat.source_sequence",
            "sequence",
            number(data, &seq) as i32,
        )
        .replace("{source}", &label)
    } else {
        label
    }
}
impl Report {
    fn local_pending(&mut self, w: &Words<'_>, waiting: bool) {
        self.labels = car_brand::product_text!(card_labels, "")
            .split_ascii_whitespace()
            .take(9)
            .map(|key| {
                let translated = w.data.lookup(w.locale, key);
                translated
                    .as_deref()
                    .unwrap_or(key)
                    .chars()
                    .take(512)
                    .collect()
            })
            .collect();
        let value = if waiting {
            "-".into()
        } else {
            w.s("diag.unknown")
        };
        self.facts = vec![value; self.labels.len()];
        if !waiting {
            self.notices.push(w.s("pending.unavailable"));
        }
    }

    pub fn read(w: &Words<'_>, view: Option<&Map>, waiting: bool) -> Self {
        let mut r = Self {
            facts: vec!["-".into(); 8],
            ..Self::default()
        };
        let Some(v) = view else {
            if super::local_card() {
                r.local_pending(w, waiting);
                return r;
            }
            if !waiting {
                for i in [0, 1, 6, 7] {
                    r.facts[i] = w.s("diag.unknown")
                }
                r.notices.push(w.s("pending.unavailable"))
            }
            return r;
        };
        // A product can give its own display rows without synthesizing server
        // checks or an overall grade. Empty values have no measured answer.
        if super::local_card() && !matches!(v.get("rows"), Some(Value::Array(_))) {
            r.local_pending(w, false);
            return r;
        }
        if let Some(Value::Array(rows)) = v.get("rows") {
            r.facts.clear();
            let local = |s: &str| {
                let translated = w.data.lookup(w.locale, s);
                let line = translated.as_deref().unwrap_or(s);
                line.chars().take(512).collect::<String>()
            };
            for row in rows.iter().take(9) {
                let Value::Object(row) = row else { continue };
                let Some(label) = text(row, "label").filter(|s| !s.is_empty()) else {
                    continue;
                };
                let fact = |s: &str| {
                    if super::local_card() {
                        local(s)
                    } else {
                        w.data.lookup(w.locale, s).unwrap_or_else(|| s.to_owned())
                    }
                };
                r.labels.push(fact(label));
                r.facts.push(
                    text(row, "value")
                        .filter(|s| !s.is_empty())
                        .map(fact)
                        .unwrap_or_else(|| w.s("diag.unknown")),
                );
            }
            if r.facts.is_empty() && super::local_card() {
                r.local_pending(w, false);
            } else if r.facts.is_empty() {
                r.notices.push(w.s("pending.unavailable"));
            }
            let lines = |name: &str| {
                let Some(Value::Array(lines)) = v.get(name) else {
                    return Vec::new();
                };
                lines
                    .iter()
                    .take(4)
                    .filter_map(|line| {
                        let Value::Str(line) = line else { return None };
                        let line = line.as_str().filter(|s| !s.is_empty())?;
                        Some(local(line))
                    })
                    .collect()
            };
            r.notices.extend(lines("notices"));
            r.notices.truncate(4);
            r.legend = lines("meanings").join("\r\n");
            return r;
        }
        let s = |state: &str| w.s(&format!("compat.state.{state}"));
        let overall = state(text(v, "overall"));
        r.facts[0] = s(overall);
        r.facts[6] = w.ago(number(v, "checked_at"));
        let status = text(v, "status").unwrap_or("invalid");
        if status != "ok" {
            r.notices.push(
                w.data
                    .lookup(w.locale, &format!("compat.status.{status}"))
                    .unwrap_or_else(|| w.s("compat.status.invalid")),
            );
            return r;
        }
        let empty = Map::new();
        let map = |k| object(v, k).unwrap_or(&empty);
        let checks = map("checks");
        let reported = map("reported");
        let local = map("local");
        let server = text(checks, "app_server_matched");
        let app = text(checks, "protocol_queue_add_method") == Some("PASS")
            && text(checks, "queue_flags") == Some("FAIL");
        r.facts[1] = text(map("engine"), "version")
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| w.s("compat.engine_none"));
        r.facts[2] = counts(w, reported, false);
        r.facts[3] = counts(w, local, true);
        r.facts[4] = w.s(match server {
            Some("PASS") => "compat.server.matched",
            Some("FAIL") => "compat.server.not_matched",
            _ => "compat.server.not_checked",
        });
        r.facts[5] = w.s(if app {
            "compat.route.app_server"
        } else {
            "compat.route.queue"
        });
        r.facts[7] = source(w, v);
        if let Some(acting) = text(v, "acting")
            && Some(acting) != text(v, "overall")
        {
            r.notices.push(format!(
                "{} · {}. {}",
                w.s("diag.watcher"),
                s(state(Some(acting))),
                w.s("diag.compat_acting_differs")
            ))
        }
        if !car_brand::names::lacks("engine") && server == Some("FAIL") {
            r.notices.push(w.s("compat.server.notice"))
        }
        if let Some(
            cache @ ("expired" | "from_the_future" | "rejected" | "superseded"
            | "from_newer_product"),
        ) = text(map("data"), "cache")
        {
            r.notices.push(w.s(&format!("compat.cache.{cache}")))
        }
        let mut seen = vec![overall];
        for key in ORDER {
            if key == "engine_present" && car_brand::names::lacks("engine") {
                continue;
            }
            let Some(part) = object(map("capabilities"), key) else {
                continue;
            };
            if text(part, "reason") == Some("not_implemented") {
                continue;
            }
            let code = state(text(part, "state"));
            seen.push(code);
            r.parts.push(Part {
                label: w
                    .data
                    .lookup(w.locale, &format!("compat.capability.{key}"))
                    .unwrap_or_else(|| key.replace('_', " ")),
                word: s(code),
                tone: match code {
                    "FAILED_HERE" | "INCOMPATIBLE" => Token::Danger,
                    "UNKNOWN" => Token::Paused,
                    _ => Token::Success,
                },
            });
        }
        let mut lines: Vec<_> = STATES
            .into_iter()
            .filter(|k| seen.contains(k))
            .map(|k| w.s(&format!("compat.meaning.{k}")))
            .collect();
        for (show, key) in [
            (
                text(reported, "state") == Some("reported"),
                "compat.reported.meaning",
            ),
            (
                text(local, "state") == Some("counted"),
                "compat.local.meaning",
            ),
            (
                app && !car_brand::names::lacks("engine"),
                "compat.route.meaning",
            ),
        ] {
            if show {
                lines.push(w.s(key))
            }
        }
        for kind in ["history", "queue"] {
            if matches!(
                text(checks, &format!("{kind}_schema")),
                Some("FAIL" | "UNAVAILABLE")
            ) && text(checks, &format!("documented_{kind}_read")) == Some("PASS")
            {
                lines.push(w.field(
                    "compat.read.documented",
                    "what",
                    w.s(&format!("compat.read.{kind}")),
                ));
            }
        }
        r.legend = lines.join("\r\n");
        r
    }
}
pub(super) fn said(w: &Words<'_>, outcome: &str, sequence: &str, reason: Option<&str>) -> String {
    match outcome {
        "refreshed" => w.field("diag.compat_refreshed", "sequence", sequence),
        "refused" => {
            let key = match reason {
                Some("from_the_future") => "future",
                Some("from_newer_product") => "newer",
                Some("rollback") => "rollback",
                Some("unreadable" | "not_a_json_file") => "unreadable",
                Some("write_failed") => "not_saved",
                _ => "invalid",
            };
            w.field("diag.compat_refused", "code", reason.unwrap_or("?"))
                .replace("{reason}", &w.s(&format!("compat.refused.{key}")))
        }
        "unavailable" | "incomplete" | "busy" => w.s(&format!("diag.compat_{outcome}")),
        _ => w.s("diag.compat_failed"),
    }
}
