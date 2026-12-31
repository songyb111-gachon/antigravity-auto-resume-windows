//! Keep an incomplete scan distinct from an empty one.
use super::*;

pub(super) type Folder = (Value, Option<Box<dyn HomeReader>>);

pub(super) fn sources_from(control: &Control, parts: &dyn AppParts) -> Result<Vec<Folder>, Raised> {
    let chains = control.paths.split_chains_file.clone();
    let host = &control.host;
    let primary = match parts.home_reader(host, &chains, &host.codex_home()) {
        Ok(reader) => Some(reader),
        Err(_) if parts.partial_checkup() => None,
        Err(error) => return Err(error.into()),
    };
    let mut found = vec![(Value::Null, primary)];
    if lacks("homes") {
        return Ok(found);
    }
    let named = control
        .get_settings()
        .ok()
        .and_then(|values| values.get(car_policy::settings::homes::FIELD).cloned())
        .unwrap_or(Value::Null);
    if let Value::Array(entries) = &named {
        for (number, entry) in (2i64..).zip(entries) {
            if let Value::Object(entry) = entry
                && let Some(Value::Str(path)) = entry.get("path")
            {
                let path = crate::fail::lossy(path);
                // F19 (AUDIT-v0628): a named home whose reader cannot be made (a path Settings should have refused) is
                // left out, as Rescan leaves it out - v0.6.26 ended the whole check on it.
                let source = parts.home_reader(host, &chains, &path).ok();
                if source.is_some() || parts.partial_checkup() {
                    found.push((Value::from(number), source));
                }
            }
        }
    }
    Ok(found)
}

pub(super) fn keys(
    control: &Control,
    parts: &dyn AppParts,
    home: &str,
    primary: bool,
) -> Option<Vec<String>> {
    if let Some(keys) = parts.record_keys(home, primary) {
        return Some(keys);
    }
    if parts.app() == car_control::parts::codex::APP {
        return None;
    }
    Some(if primary {
        parts.primary_record_keys(home)
    } else {
        car_policy::settings::homes::key(&*control.host.os(), &home.into())
            .into_iter()
            .collect()
    })
}

pub(super) fn verdict(read: &Read, partial: bool, running: bool, total: i64) -> String {
    let summary = summary(&read.rows, running, &Value::from(total));
    if partial
        && matches!(summary.as_str(), "nothing" | "cloud")
        && (read.left.1 > 0
            || read
                .homes
                .iter()
                .any(|home| home.get("readable") != Some(&Value::Bool(true))))
    {
        "unknown".into()
    } else {
        summary
    }
}
