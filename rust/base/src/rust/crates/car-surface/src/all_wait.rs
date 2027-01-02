//! The single line shared by the Dashboard, Diagnostics, the icon and its notice.
use car_machine::json::{Map, Value};
use car_machine::pyval;
use car_words::l10n;

/// Keep the count and duration short enough for the heading. The reason
/// follows on the detail line there, and in the same run on other surfaces.
pub struct Line {
    pub summary: String,
    pub reason: String,
}

impl Line {
    pub fn joined(&self) -> String {
        format!("{} \u{b7} {}", self.summary, self.reason)
    }
}

/// A saved diagnosis can outlive the engine or the list of extra homes.
pub fn shown_reason(cause: &str) -> bool {
    match cause {
        "held_elsewhere" | "locks_unread" | "stale_database" => !car_brand::names::lacks("engine"),
        "app_server_unmatched" | "app_server_unmatched:named_engine" => {
            car_brand::names::writes_reason(cause)
        }
        "home_removed" => !car_brand::names::lacks("homes"),
        _ => true,
    }
}

pub fn line(locale: &str, cell: &Map, now: i64) -> Option<Line> {
    let cause = pyval::text(cell.get("cause")?)?;
    if !shown_reason(cause) {
        return None;
    }
    let key = car_policy::classify::selfcheck::wait_key(cause)?;
    let integer = |name: &str| match cell.get(name)? {
        Value::Int(n) => n.as_i64(),
        _ => None,
    };
    let count = integer("count").filter(|n| (0..1_000_000).contains(n))?;
    let since = integer("since").filter(|n| *n >= 0)?;
    let elapsed = now.saturating_sub(since).max(0);
    let say =
        |k: &str, n: i64| l10n::text(k, locale, &[("n", l10n::embedded(&Value::from(n), locale))]);
    let waiting = if cause == "conversation_unreadable" {
        let title = say("pending.col_conversation", 0)?;
        let n = l10n::embedded(&Value::from(count), locale);
        format!("{title} · {n}")
    } else if count == 0 {
        say("activity.attention", 0)?
    } else {
        say("tray.waiting", count)?
    };
    let duration = match elapsed {
        0..60 => say("time.seconds", elapsed)?,
        60..3600 => say("time.minutes", elapsed / 60)?,
        _ => say("time.hours", elapsed / 3600)?,
    };
    Some(Line {
        summary: format!("{waiting} \u{b7} {duration}"),
        reason: l10n::text(&key, locale, &[])?,
    })
}

pub(crate) fn content(
    speech: &crate::speech::Speech,
    detail: &Value,
) -> car_machine::pyval::Py<Map> {
    let Value::Object(m) = detail else {
        return Err("ValueError");
    };
    let now = match m.get("now") {
        Some(Value::Int(n)) => n.as_i64(),
        _ => None,
    }
    .ok_or("ValueError")?;
    let line = line(speech.locale, m, now).ok_or("ValueError")?;
    Ok(crate::notify::content(
        speech.text("nav.diagnostics", &[])?,
        line.joined(),
        None,
        None,
        Vec::new(),
        crate::notify::open_button(speech, "diagnostics")?,
        None,
    ))
}
