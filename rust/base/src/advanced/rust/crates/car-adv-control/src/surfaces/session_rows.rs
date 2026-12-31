//! Session badges and the reason a pending conversation must wait for VS Code.
use super::*;
use car_codex::system::{Platform, System};

#[derive(Debug, PartialEq)]
enum Writer {
    Agents(String),
    Other,
}

fn writer(
    users: &[Value],
    identity: impl FnOnce(&Value) -> Option<Value>,
    version: impl FnOnce(&str) -> Option<String>,
) -> Option<Writer> {
    let [Value::Object(held)] = users else {
        return None;
    };
    let Value::Object(live) = &identity(held.get("pid")?)? else {
        return None;
    };
    if live.get("created")? != held.get("created")? {
        return None;
    }
    let Value::Str(path) = live.get("path")? else {
        return None;
    };
    Some(version(path.as_str()?).map_or(Writer::Other, Writer::Agents))
}

/// A rollout records where the chat began. Only a live writer lock can
/// establish where it is open now. Read the process again to rule out PID reuse.
fn current_writer(source: &Reader, thread: &Value) -> Option<Writer> {
    let Reader::Local(local) = source else {
        return None;
    };
    if !car_machine::domain::ids::is_uuid(thread) {
        return None;
    }
    let lock = std::path::Path::new(&local.home)
        .join("thread-writer-locks")
        .join(format!("{}.lock", crate::state::py::py_str(thread)));
    let system = Platform::new();
    let users = system
        .resource_users(&[lock.to_string_lossy().into_owned()])
        .ok()?;
    writer(
        &users,
        |pid| system.process_identity(pid).ok(),
        |path| car_codex::pairing::agent_host_version(&system, path),
    )
}

/// The columns `surfaces::rows` and [`add`] read of a listed record: the status is asked at every look, and the
/// newest [`ROWS_READ`] whole records are 1.5 MB.
pub(super) const LISTED: &[&str] = &[
    "interruption_id",
    "home_key",
    "thread_id",
    "state",
    "last_error",
    "category",
    "gate_eval",
];

pub(super) fn add(
    runtime: &dyn Live,
    listed: &[Map],
    shown: &mut Map,
    kinds_wanted: bool,
    background: bool,
) {
    let Some(source) = Reader::of(runtime) else {
        return;
    };
    let mut found = Map::new();
    let mut needed = Vec::new();
    let mut paused = Vec::new();
    let mut held = Vec::new();
    for row in listed {
        if pyval::truthy(&get(row, "home_key")) {
            continue;
        }
        let thread = get(row, "thread_id");
        let id = get(row, "interruption_id");
        let kind = if kinds_wanted {
            let Some(kind) = kind_of(&source, &thread) else {
                return;
            };
            if let Some(kind) = kind {
                found.insert(Str::new(&crate::state::py::py_str(&id)), text(kind));
            }
            kind
        } else {
            None
        };
        let state = get(row, "state");
        let host = kind == Some("agent_host");
        let error = get(row, "last_error");
        let pending =
            crate::control::kit::among(&state, car_machine::vocab_gen::domain_states::WAITING);
        let writer = if kinds_wanted
            && (pending || is(&state, "queued"))
            && (host || is(&error, "held_by_other_session") || is(&state, "queued"))
        {
            current_writer(&source, &thread)
        } else {
            None
        };
        let sdk = match &writer {
            Some(Writer::Agents(version)) => Some(version.as_str()),
            _ => None,
        };
        if pending
            && kinds_wanted
            && writer != Some(Writer::Other)
            && runtime.agents_wait(&thread, sdk, host)
        {
            paused.push(id);
        } else if sdk.is_some() {
            held.push(id);
        } else if background
            && (is(&state, "waiting_for_app") || is(&error, "notLoaded"))
            && (host
                || crate::codex::home::requires_vscode(source.home().as_ref(), &thread)
                    == Some(true))
        {
            needed.push(id);
        }
    }
    if !found.is_empty() {
        shown.insert(Str::new("kinds"), Value::Object(found));
    }
    for (name, ids) in [
        ("agent_host_wait", paused),
        ("agent_host_held", held),
        ("vscode_required", needed),
    ] {
        if !ids.is_empty() {
            shown.insert(Str::new(name), Value::Array(ids));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_host_held_requires_a_current_sole_writer() {
        let process = |created: i64| {
            let mut row = Map::new();
            row.insert("pid".into(), Value::from(7_i64));
            row.insert("created".into(), Value::from(created));
            row.insert("path".into(), Value::from("engine"));
            Value::Object(row)
        };
        let check = |users: &[Value], created, sdk: Option<&str>| {
            writer(
                users,
                |_| Some(process(created)),
                |_| sdk.map(str::to_owned),
            )
        };
        assert_eq!(check(&[], 2, Some("1")), None);
        assert_eq!(check(&[process(1)], 2, Some("1")), None);
        assert_eq!(check(&[process(2), process(1)], 2, Some("1")), None);
        assert_eq!(check(&[process(2)], 2, None), Some(Writer::Other));
        assert_eq!(
            check(&[process(2)], 2, Some("1")),
            Some(Writer::Agents("1".into()))
        );
    }
}
