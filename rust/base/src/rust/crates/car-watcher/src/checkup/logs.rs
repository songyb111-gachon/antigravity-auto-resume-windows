use super::{Control, Redactor, SKIP_LINES, Value, get};

/// `_skip_lines(control, redact)`: the watcher's last skip lines (and the two lines beside them), redacted.
pub(super) fn skip_lines(control: &Control, redact: &Redactor) -> Vec<Value> {
    let lines_of = |query: &str, limit: usize| -> Option<Vec<Value>> {
        let found = control
            .search_logs(&Value::from(query), &Value::from(limit as i64))
            .ok()?;
        match get(&found, "lines") {
            Value::Array(lines) => Some(lines.clone()),
            _ => None,
        }
    };
    let Some(mut found) = lines_of("not taken up", SKIP_LINES) else {
        return Vec::new();
    };
    let Some(more) = lines_of("automatic recovery is off", 3) else {
        return Vec::new();
    };
    found.extend(more);
    let at = |line: &Value| car_machine::pytext::py_str(get(line, "at"));
    car_machine::pyval::sort_by(&mut found, &mut |a, b| at(a).cmp(&at(b)));
    let start = found.len().saturating_sub(SKIP_LINES);
    found[start..]
        .iter()
        .map(|line| {
            Value::from(redact.text(&format!(
                "{} {}",
                car_machine::pytext::py_str(get(line, "at")),
                car_machine::pytext::py_str(get(line, "text"))
            )))
        })
        .collect()
}
