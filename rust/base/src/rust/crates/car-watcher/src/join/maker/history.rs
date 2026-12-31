//! One previous observation, owned by the watcher's existing minute check.
use super::*;
use crate::join::int;
use car_codex::pairing;
use car_codex::source::{HistorySample, LocalSource};
use car_engine::impossible::{Look, history_wait, recovery_facts_with_history};

pub(super) fn pids(users: &[Value]) -> Vec<i64> {
    let mut found: Vec<i64> = users
        .iter()
        .filter_map(|user| match user {
            Value::Object(map) => map.get("pid").and_then(int),
            _ => None,
        })
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

pub(super) fn older(
    system: &dyn System,
    files: &[car_codex::paths::DatabaseFiles],
) -> Vec<Vec<i64>> {
    let mut older: Vec<Vec<i64>> = Vec::new();
    for file in files {
        let Some(path) = &file.newest else { continue };
        let Ok(users) = system.resource_users(std::slice::from_ref(path)) else {
            continue;
        };
        if !users.is_empty() {
            continue;
        }
        let others = &file.older;
        if others.is_empty() {
            older.push(Vec::new());
        } else if let Ok(users) = system.resource_users(others) {
            older.push(pids(&users));
        }
    }
    older
}

#[derive(Default)]
pub(super) struct Watch {
    previous: Option<HistorySample>,
    owner: Option<(i64, i64)>,
}

impl Watch {
    // A stopped history may never produce a pending record. In that case
    // require an independently bound server and its exact conversation lock.
    // Do not touch the backend's discovery hints or start an engine probe.
    pub(super) fn silent(&mut self, transport: &Transport, system: &dyn System) -> Option<bool> {
        let before = self.previous.take();
        let owner = self.owner.take();
        let (home, exe) = {
            let backend = transport.0.try_lock().ok()?;
            (backend.codex_home.clone(), backend.codex_exe.clone())
        };
        let source = LocalSource::new(Arc::new(car_control::host::PlatformOs), &home, None).ok()?;
        let now = self
            .previous
            .insert(source.history_sample(std::iter::empty())?);
        let before = before?;
        if !now.stalled_since(&before, |_| true) {
            return None;
        }
        let rows = pairing::inventory(system).ok()?;
        let app = pairing::bind_desktop(system, &rows, &exe, &home, true, &mut Map::new()).ok()?;
        let live = server(&app)?;
        // Only a second suspicious interval with the same writer proves the stall.
        let owned = now.stalled_since(&before, |id| {
            owns(&home, id, live, |path| system.resource_users(&[path]).ok())
        });
        if owned {
            self.owner = Some(live);
        }
        Some(owned && owner == Some(live))
    }

    pub(super) fn facts(
        &mut self,
        look: &Look,
        home: &str,
        identity: Option<&Value>,
        waiting: &[(Option<String>, Option<String>)],
        mut users: impl FnMut(String) -> Option<Vec<Value>>,
    ) -> BTreeMap<&'static str, Option<bool>> {
        let sample = || {
            let pid = look.server?;
            if !look.matched || !look.database_holders?.contains(&pid) {
                return None;
            }
            let (live, created) = server(identity?)?;
            if live != pid {
                return None;
            }
            let ids = waiting.iter().filter_map(|(id, reason)| {
                id.as_deref()
                    .filter(|_| reason.as_deref().is_some_and(history_wait))
            });
            let source =
                LocalSource::new(Arc::new(car_control::host::PlatformOs), home, None).ok()?;
            Some((pid, created, source.history_sample(ids)?))
        };
        let current = sample();
        let stalled = match (&self.previous, &current) {
            (Some(before), Some((pid, created, now))) => {
                let live = (*pid, *created);
                self.owner == Some(live)
                    && now.stalled_since(before, |id| owns(home, id, live, &mut users))
            }
            _ => false,
        };
        self.owner = current.as_ref().map(|(pid, created, _)| (*pid, *created));
        self.previous = current.map(|(_, _, sample)| sample);
        recovery_facts_with_history(look, stalled)
    }
}

fn owns(
    home: &str,
    id: &str,
    (pid, created): (i64, i64),
    users: impl FnOnce(String) -> Option<Vec<Value>>,
) -> bool {
    let locks = car_codex::paths::child(home, "thread-writer-locks");
    let path = car_codex::paths::child(&locks, &format!("{id}.lock"));
    let Some(owners) = users(path) else {
        return false;
    };
    let [Value::Object(row)] = owners.as_slice() else {
        return false;
    };
    row.get("pid").and_then(int) == Some(pid) && row.get("created").and_then(int) == Some(created)
}

pub(super) fn server(identity: &Value) -> Option<(i64, i64)> {
    let Value::Object(app) = identity else {
        return None;
    };
    let Value::Object(server) = app.get("server")? else {
        return None;
    };
    Some((
        int(server.get("pid")?)?,
        int(server.get("created")?).filter(|n| *n > 0)?,
    ))
}

#[cfg(test)]
mod tests;
