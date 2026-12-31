//! The analytics card's CSV (`advanced-analytics-csv {days, path, replace}`): its rows, each field as Python's csv module
//! writes it, and the file saved where the person chose.

use super::*;

/// `_cell(label)`.
fn cell(label: &Value) -> String {
    let text = match label {
        Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    };
    if text.starts_with(FORMULA) {
        format!("'{text}")
    } else {
        text
    }
}

/// One CSV field as it is written (a number's `str`, a text as it is).
enum Field {
    Text(String),
    Number(Value),
}

/// `rows_of(runtime, days, now=)`: the CSV's rows after its header.
fn rows_of(runtime: &dyn Context, days: i64) -> Result<Vec<Vec<Field>>> {
    let now = runtime.now();
    let (found, _) = aggregate(runtime, days, now)?;
    let projects = match found.get("projects") {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    };
    let label_of = |key: &Value| -> Value {
        projects
            .iter()
            .rev()
            .find(|project| {
                let own = field(project, "key");
                pyval::eq(&own, key) && same_kind(&own, key)
            })
            .map(|project| field(project, "label"))
            .unwrap_or(Value::Null)
    };
    let mut per_day: Vec<((Value, Value), Map)> = Vec::new();
    if matches!(found.get("route"), Some(Value::Str(way)) if way.as_str() == Some("per_day")) {
        for row in token_days(runtime, now, days)? {
            let key = (get(&row, "day"), get(&row, "project_digest"));
            let at = match per_day.iter().position(|((day, digest), _)| {
                pyval::eq(day, &key.0) && pyval::eq(digest, &key.1) && same_kind(digest, &key.1)
            }) {
                Some(at) => at,
                None => {
                    per_day.push((key.clone(), blank(numbers())));
                    per_day.len() - 1
                }
            };
            for name in NUMBERS {
                let numbers = &mut per_day[at].1;
                let sum = add(numbers.get(name).unwrap_or(&Value::Null), &get(&row, name))?;
                numbers.insert(Str::new(name), sum);
            }
        }
    }
    let text_key = |value: &Value| match value {
        Value::Str(text) if !text.is_empty() => text.clone(),
        Value::Str(text) => text.clone(),
        _ => Str::new("~"),
    };
    per_day.sort_by(|((day_a, key_a), _), ((day_b, key_b), _)| {
        text_key(day_a).cmp(&text_key(day_b)).then_with(|| {
            let a = if pyval::truthy(key_a) {
                text_key(key_a)
            } else {
                Str::new("~")
            };
            let b = if pyval::truthy(key_b) {
                text_key(key_b)
            } else {
                Str::new("~")
            };
            a.cmp(&b)
        })
    });
    let mut lines = Vec::new();
    for ((day, key), numbers) in &per_day {
        let mut line = vec![
            Field::Number(day.clone()),
            Field::Text(cell(&label_of(key))),
        ];
        for name in NUMBERS {
            line.push(Field::Number(
                numbers.get(name).cloned().unwrap_or(Value::Null),
            ));
        }
        line.push(Field::Text(String::new()));
        lines.push(line);
    }
    for project in &projects {
        let own = field(project, "lifetime");
        if !matches!(own, Value::Null) {
            let mut line = vec![
                Field::Text(String::new()),
                Field::Text(cell(&field(project, "label"))),
            ];
            for _ in NUMBERS {
                line.push(Field::Text(String::new()));
            }
            line.push(Field::Number(own));
            lines.push(line);
        }
    }
    Ok(lines)
}

/// `str(value)` of what a CSV row carries.
fn str_of(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
        Value::Int(number) => number.to_string(),
        Value::Float(number) => car_machine::pytext::float_repr(*number),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Null => String::new(),
        _ => String::new(),
    }
}

/// `csv.writer(lineterminator="\r\n").writerow(row)`'s line, QUOTE_MINIMAL.
fn csv_line(fields: &[String]) -> String {
    let mut line = String::new();
    for (at, value) in fields.iter().enumerate() {
        if at > 0 {
            line.push(',');
        }
        let quote =
            value.contains([',', '"', '\r', '\n']) || (fields.len() == 1 && value.is_empty());
        if quote {
            line.push('"');
            line.push_str(&value.replace('"', "\"\""));
            line.push('"');
        } else {
            line.push_str(value);
        }
    }
    line.push_str("\r\n");
    line
}

/// The file written whole or not at all: a new one that cannot be finished is taken away again, and one that is
/// replaced keeps what it had until the new text is on the disk beside it.
pub fn save_whole(path: &std::path::Path, bytes: &[u8], replace: bool) -> std::io::Result<()> {
    let written = |path: &std::path::Path| {
        let mut handle = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        let done = std::io::Write::write_all(&mut handle, bytes).and_then(|()| handle.sync_all());
        drop(handle);
        if done.is_err() {
            let _ = std::fs::remove_file(path);
        }
        done
    };
    if !replace || !path.exists() {
        return written(path);
    }
    // a link's own file is the one replaced
    let target = std::fs::canonicalize(path)?;
    // a name of its own, short enough beside any other, and never one that is there already
    let folder = target.parent().unwrap_or(std::path::Path::new("."));
    let mut number = 0;
    let beside = loop {
        let beside = folder.join(format!("car-{}-{number}.tmp", std::process::id()));
        match written(&beside) {
            Ok(()) => break beside,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && number < 1000 => {
                number += 1;
            }
            Err(error) => return Err(error),
        }
    };
    std::fs::rename(&beside, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&beside);
    })
}

/// `save_csv(runtime, argument)`: advanced-analytics-csv.
pub fn save_csv(runtime: &dyn Context, argument: &Map) -> Result<Value> {
    let days = days_of(runtime, argument.get("days").unwrap_or(&Value::Null));
    let path = argument.get("path").cloned().unwrap_or(Value::Null);
    let replace = argument
        .get("replace")
        .cloned()
        .unwrap_or(Value::Bool(false));
    let (Some(days), Value::Bool(replace)) = (days, replace) else {
        return Ok(refusal(Refusal::InvalidRequest));
    };
    let save_failed = || {
        object(vec![
            ("done", Value::Bool(false)),
            ("refusal", text(ReportRefusal::SaveFailed.as_str())),
        ])
    };
    let path = match &path {
        Value::Str(text) => text.as_str().map(str::to_owned),
        _ => None,
    };
    let Some(path) = path.filter(|path| {
        !path.is_empty() && !path.contains('\0') && std::path::Path::new(path).is_absolute()
    }) else {
        return Ok(save_failed());
    };
    if !standing(runtime, CAPABILITY) {
        return Ok(refusal(Refusal::NotOn));
    }
    let Ok(lines) = rows_of(runtime, days) else {
        return Ok(refusal(Refusal::StateUnavailable));
    };
    let mut written = String::from("\u{feff}");
    written.push_str(&csv_line(
        &COLUMNS
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>(),
    ));
    for line in &lines {
        let fields: Vec<String> = line
            .iter()
            .map(|field| match field {
                Field::Text(text) => text.clone(),
                Field::Number(value) => str_of(value),
            })
            .collect();
        written.push_str(&csv_line(&fields));
    }
    let outcome = save_whole(std::path::Path::new(&path), written.as_bytes(), replace);
    match outcome {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Ok(object(vec![
                ("done", Value::Bool(false)),
                ("refusal", text(ReportRefusal::FileExists.as_str())),
            ]));
        }
        Err(_) => return Ok(save_failed()),
    }
    Ok(object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("rows", Value::Int(Int::from(lines.len() as i64))),
    ]))
}

#[cfg(test)]
mod tests {
    use super::save_whole;

    /// A disk that fills up is stood in for by a lock on the file: it can be opened and emptied, and not written.
    #[test]
    fn an_export_that_cannot_be_finished_leaves_the_one_before() {
        let folder = std::env::temp_dir().join(format!("car-csv-whole-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("usage.csv");
        let names = || std::fs::read_dir(&folder).unwrap().count();
        save_whole(&file, b"first", false).unwrap();
        let again = save_whole(&file, b"second", false).unwrap_err();
        assert_eq!(again.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&file).unwrap(), b"first");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&file)
            .unwrap();
        held.lock().unwrap();
        let done = save_whole(&file, b"second", true);
        held.unlock().unwrap();
        drop(held);
        let now = std::fs::read(&file).unwrap();
        let expected: &[u8] = if done.is_ok() { b"second" } else { b"first" };
        assert_eq!((now.as_slice(), names()), (expected, 1), "{done:?}");
        save_whole(&file, b"third", true).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"third");
        let mut kept = std::fs::metadata(&file).unwrap().permissions();
        kept.set_readonly(true);
        std::fs::set_permissions(&file, kept.clone()).unwrap();
        assert!(save_whole(&file, b"fourth", true).is_err());
        assert_eq!(
            (std::fs::read(&file).unwrap(), names()),
            (b"third".to_vec(), 1)
        );
        // the longest name a folder takes, and a file of someone else's under the first name tried beside it
        let long = folder.join(format!("{}.csv", "u".repeat(251)));
        let other = folder.join(format!("car-{}-0.tmp", std::process::id()));
        std::fs::write(&other, b"other").unwrap();
        save_whole(&long, b"first", false).unwrap();
        save_whole(&long, b"second", true).unwrap();
        assert_eq!(std::fs::read(&long).unwrap(), b"second");
        assert_eq!(std::fs::read(&other).unwrap(), b"other");
        std::fs::remove_file(&other).unwrap();
        std::fs::remove_file(&long).unwrap();
        #[allow(clippy::permissions_set_readonly_false)]
        kept.set_readonly(false);
        std::fs::set_permissions(&file, kept).unwrap();
        // a file that is not there yet is made whether it was to be replaced or not
        save_whole(&folder.join("new.csv"), b"new", true).unwrap();
        assert_eq!(names(), 2);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
