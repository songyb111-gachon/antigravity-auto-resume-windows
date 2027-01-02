use super::*;
pub(crate) fn not_checked(w: &Words<'_>, why: &str) -> String {
    let why = match why {
        "paused" | "conversation_off" | "observe_only" | "quiet_hours" | "offline" | "busy" => why,
        _ => "held",
    };
    w.s(&format!("retry.not_checked.{why}"))
}
pub(crate) fn usage_check(w: &Words<'_>, check: &Map) -> Option<String> {
    if !matches!(check.get("at"), Some(Value::Float(_) | Value::Int(_))) {
        return None;
    }
    let key = match text(check, "read") {
        Some("not_checked") => return Some(not_checked(w, text(check, "why").unwrap_or_default())),
        Some("available") if !yes(check, "lifted") => "retry.checked_available_waiting",
        Some("available") if yes(check, "continued") => "retry.checked_available",
        Some("available") => "retry.checked_lifted_waiting",
        Some("still_limited") => "retry.checked_limited",
        _ => "retry.checked_unknown",
    };
    Some(w.field(key, "time", w.clock_time(number(check, "at"))))
}
fn newest(w: &Words<'_>, since: f64) -> Option<(f64, String)> {
    let d = w.data.snapshot.as_ref()?;
    if since <= 0. {
        return None;
    }
    let mut latest = 0.;
    let mut read = None;
    for part in [&d.pending, &d.history] {
        let Part::Got(rows) = part else { continue };
        for c in rows.iter().filter_map(|r| r.usage_check()) {
            let at = number(c, "at");
            if at >= since
                && at > latest
                && text(c, "source") == Some("rescan")
                && text(c, "read") != Some("not_checked")
            {
                latest = at;
                read = text(c, "read");
            }
        }
    }
    Some((
        latest,
        w.field(
            match read? {
                "available" => "rescan.read_available",
                "still_limited" => "rescan.read_limited",
                _ => "rescan.read_unknown",
            },
            "time",
            w.clock_time(latest),
        ),
    ))
}
pub(super) struct Note {
    pub id: Option<String>,
    body: String,
    usage: String,
    since: f64,
}
impl Note {
    pub fn tool(id: Option<String>, body: String) -> Self {
        Self {
            id,
            body,
            usage: String::new(),
            since: 0.,
        }
    }
    pub fn new(a: Action, row: &Map, r: &Map, w: &Words<'_>) -> Option<Self> {
        let held = number(r, "held") as i32;
        let held_words = || w.field("result.tier_held", "n", held);
        let check = text(r, "usage_check");
        let mut since = 0.;
        let mut usage = String::new();
        let body = match a {
            Retry => {
                let eligible = number(r, "eligible_at");
                let message = match check {
                    Some("asked") => w.s("retry.checking_usage"),
                    Some("not_running") => w.s("retry.not_running"),
                    Some(why) => not_checked(w, why),
                    None if eligible > w.data.now + 1. => {
                        w.s(if number(row, "reset_at") >= eligible {
                            "retry.later"
                        } else {
                            "retry.postponed"
                        })
                    }
                    None => w.s(if yes(r, "woke") {
                        "retry.checking"
                    } else {
                        "retry.next_poll"
                    }),
                };
                match check {
                    Some("asked") => message,
                    None if eligible <= w.data.now + 1. => message,
                    _ => format!("{message} {}", w.s("retry.next_poll")),
                }
            }
            Project(true) => w.s("result.project_always"),
            Project(false) => {
                let mut s = w.s("result.project_never");
                if held > 0 {
                    s.push(' ');
                    s.push_str(&held_words())
                }
                s
            }
            Tier(_) if held > 0 => held_words(),
            Postpone(_) => w.field(
                "result.postponed",
                "time",
                w.clock_time(number(r, "not_before")),
            ),
            Unpostpone => w.s("result.unpostponed"),
            Release => w.s("result.released"),
            Remove => w.s(if yes(r, "set") {
                "once.set"
            } else {
                "once.removed"
            }),
            All => {
                let mut body = w.field("result.cancel_all", "n", number(r, "cancelled") as i32);
                let failed = number(r, "failed") as i32;
                if failed > 0 {
                    body.push_str(&format!(
                        " · {}: {}",
                        w.s("reason.terminal_failure"),
                        w.embed(failed)
                    ));
                }
                body
            }
            Rescan => {
                usage = match check {
                    Some("asked") => {
                        since = w.data.now - 5.;
                        if let Some((last, _)) = newest(w, since) {
                            since = last.next_up();
                        }
                        w.field("rescan.usage_asked", "n", number(r, "usage_asked") as i32)
                    }
                    Some("not_running") => w.s("retry.not_running"),
                    Some(why) if !why.is_empty() => not_checked(w, why),
                    _ => String::new(),
                };
                let mut result = w.s("result.rescan");
                for k in ["retired", "rechecked", "unresolved", "changed"] {
                    result = result.replace(&format!("{{{k}}}"), &w.embed(number(r, k) as i32))
                }
                reasons(w, r, &mut result);
                result
            }
            _ => return None,
        };
        let id = if matches!(a, All | Rescan) {
            None
        } else {
            Some(text(row, "interruption_id")?.into())
        };
        Some(Self {
            id,
            body,
            usage,
            since,
        })
    }
    pub fn words(&self, w: &Words<'_>) -> String {
        let extra = newest(w, self.since)
            .map(|(_, line)| line)
            .unwrap_or_else(|| self.usage.clone());
        if extra.is_empty() {
            self.body.clone()
        } else {
            format!("{} {extra}", self.body)
        }
    }
}

fn reasons(w: &Words<'_>, result: &Map, body: &mut String) {
    let Some(prefix) = Some(car_brand::product_text!(rescan_reason, "")).filter(|s| !s.is_empty())
    else {
        return;
    };
    let Some(Value::Array(records)) = result.get("records") else {
        return;
    };
    let mut said = std::collections::BTreeSet::new();
    for record in records {
        let Value::Object(record) = record else {
            continue;
        };
        if text(record, "outcome") != Some("unresolved") {
            continue;
        }
        let reason = text(record, "reason").unwrap_or("unreadable");
        let line = w
            .data
            .lookup(w.locale, &format!("{prefix}{reason}"))
            .unwrap_or_else(|| w.s(&format!("{prefix}unreadable")));
        if !line.is_empty() && said.insert(line.clone()) {
            body.push(' ');
            body.push_str(&line);
        }
    }
}

#[test]
fn card_boundary_reasons_follow_counts_once() {
    let mut data = crate::data::Data::new();
    let prefix = car_brand::product_text!(rescan_reason, "");
    data.words = Some(car_surface::wire::Strings {
        language: "en".into(),
        strings: Map::from_iter([
            (format!("{prefix}first").into(), Value::from("First.")),
            (
                format!("{prefix}unreadable").into(),
                Value::from("Unknown."),
            ),
        ]),
        preference: Value::Null,
        system_language: Value::Null,
        endonyms: Value::Null,
    });
    let w = Words {
        locale: "en",
        data: &data,
    };
    let r = car_machine::json::from_str(
        r#"{"records":[
        {"outcome":"retired","reason":"other"},
        {"outcome":"unresolved","reason":"first"},
        {"outcome":"unresolved","reason":"first"},
        {"outcome":"unresolved","reason":"other"},
        {"outcome":"unresolved","reason":"missing"}]}"#,
    )
    .unwrap()
    .into_object()
    .unwrap();
    let note = Note::new(Action::Rescan, &Map::new(), &r, &w).unwrap();
    let base = Note::new(Action::Rescan, &Map::new(), &Map::new(), &w)
        .unwrap()
        .body;
    let extra = Some(prefix)
        .filter(|s| !s.is_empty())
        .map_or("", |_| " First. Unknown.");
    assert_eq!(note.body, format!("{base}{extra}"));
}
