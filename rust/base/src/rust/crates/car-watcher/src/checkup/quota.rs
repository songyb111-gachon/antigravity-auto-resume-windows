//! Checkup reports each quota independently, including its next future reset.
use super::*;
use car_machine::domain::{profiles::THIS, usage::pool};

pub fn usage(status: &Value, now: f64) -> Value {
    let reading = get(get(status, "watcher"), "usage");
    let windows = match get(reading, "windows") {
        Value::Array(windows) => Some(windows.as_slice()),
        _ => None,
    };
    let mut found = obj(vec![
        ("read", Value::Bool(windows.is_some())),
        (
            "read_at",
            windows.map_or(Value::Null, |_| get(reading, "read_at").clone()),
        ),
    ]);
    let windows = windows.unwrap_or_default();
    if THIS.pools.is_empty() {
        return reading_for(found, windows.iter(), now);
    }
    let mut pools = Vec::new();
    for &name in THIS.pools {
        let own = windows
            .iter()
            .filter(|w| pool(Some(get(w, "bucket"))) == Some(name));
        let row = reading_for(obj(vec![("pool", Value::from(name))]), own, now);
        if !matches!(get(&row, "five_hour"), Value::Null)
            || !matches!(get(&row, "weekly"), Value::Null)
        {
            pools.push(row);
        }
    }
    found.insert("pools".into(), Value::Array(pools));
    Value::Object(found)
}

fn reading_for<'a>(mut found: Map, windows: impl Iterator<Item = &'a Value>, now: f64) -> Value {
    found.insert("five_hour".into(), Value::Null);
    found.insert("weekly".into(), Value::Null);
    found.insert("reset_at".into(), Value::Null);
    let mut resets: Vec<Value> = Vec::new();
    for window in windows {
        if !matches!(window, Value::Object(_)) {
            continue;
        }
        let minutes = get(window, "window_minutes");
        let used = get(window, "used_percent");
        let name = if pyval::eq(minutes, &Value::from(FIVE_HOURS)) {
            Some("five_hour")
        } else if pyval::eq(minutes, &Value::from(WEEK)) {
            Some("weekly")
        } else {
            None
        };
        if let Some(name) = name
            && matches!(found.get(name), Some(Value::Null))
            && matches!(used, Value::Int(_) | Value::Float(_))
        {
            found.insert(name.into(), used.clone());
        }
        let reset = get(window, "reset_at");
        if matches!(reset, Value::Int(_) | Value::Float(_))
            && pyval::greater(reset, &Value::Float(now)).unwrap_or(false)
        {
            resets.push(reset.clone());
        }
    }
    if let Some(first) = resets.first() {
        let mut least = first.clone();
        for each in &resets[1..] {
            if pyval::less(each, &least).unwrap_or(false) {
                least = each.clone();
            }
        }
        found.insert("reset_at".into(), least);
    }
    Value::Object(found)
}

pub(super) fn lines(result: &Value, now: f64, locale: &str, said: &mut Vec<String>) {
    let reading = get(result, "usage");
    if truthy(get(reading, "read")) {
        let when = if truthy(get(reading, "read_at")) {
            ago(number(get(reading, "read_at")).map(|at| now - at), locale)
        } else {
            "?".to_owned()
        };
        let line = |reading: &Value| {
            let reset = if truthy(get(reading, "reset_at")) {
                number(get(reading, "reset_at"))
                    .map_or_else(|| "?".into(), |at| within(at - now, locale))
            } else {
                "?".to_owned()
            };
            t(
                "check.usage",
                locale,
                &[
                    ("when", when.clone()),
                    ("five", percent(get(reading, "five_hour"))),
                    ("weekly", percent(get(reading, "weekly"))),
                    ("reset", reset),
                ],
            )
        };
        if let Value::Array(rows) = get(reading, "pools") {
            for row in rows {
                if let Some(name) = pool(Some(get(row, "pool"))) {
                    let label = car_words::l10n::text(&format!("usage.pool.{name}"), locale, &[])
                        .unwrap_or_else(|| name.to_owned());
                    said.push(format!("{label}: {}", line(row)));
                }
            }
        } else {
            said.push(line(reading));
        }
    } else {
        said.push(t("check.usage_none", locale, &[]));
    }
}
