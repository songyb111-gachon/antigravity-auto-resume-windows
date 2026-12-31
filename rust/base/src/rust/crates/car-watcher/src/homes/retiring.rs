use super::*;

// A previous version could watch several homes in the original schema.
// A forgotten path alone is no reason to convert an otherwise idle store.
pub(super) fn cancel_removed(store: &Store, key: &str, now: f64, waiting: &[String]) -> Res<i64> {
    if store.schema_version()? == car_store::SCHEMA_VERSION
        && (!store.records_in(waiting, Some(key))?.is_empty() || in_flight(store, key, now)?)
    {
        store.prepare_folders()?;
    }
    Ok(store.cancel_home(key, now, REMOVED)?)
}

pub(super) fn in_flight(store: &Store, key: &str, now: f64) -> Res<bool> {
    let watched: Vec<_> = WATCHED
        .iter()
        .chain(OBSERVING)
        .map(|s| (*s).to_owned())
        .collect();
    for row in store.records_in(&watched, Some(key))? {
        if follow(&row, now)? {
            return Ok(true);
        }
    }
    Ok(false)
}
fn follow(row: &Map, now: f64) -> Res<bool> {
    let state = row.get("state").cloned().unwrap_or(Value::Null);
    let queue = row.get("queue_id").cloned().unwrap_or(Value::Null);
    Ok(OBSERVING.iter().any(|s| car_machine::pyval::is(&state, s))
        || car_store::machine::may_be_queued(&state, &queue)?
        || car_machine::domain::states::still_followed(
            &Value::Object(row.clone()),
            &Value::Float(now),
            &Value::Float(car_store::actions::UNKNOWN_WINDOW),
        )
        .map_err(|class| Fault::named(class, ""))?)
}
#[test]
fn retiring_keeps_a_late_receipt_until_the_follow_boundary() {
    let row = Map::from([
        ("state".into(), "submission_unknown".into()),
        ("submitted_at".into(), 10.into()),
        ("queue_id".into(), Value::Null),
        ("detected_at".into(), 1.into()),
    ]);
    assert!(follow(&row, 86410.).unwrap());
    assert!(!follow(&row, 86411.).unwrap());
}

use std::collections::{BTreeMap, BTreeSet};

// Keep the running view even when the optional receipts are busy. No timer:
// retry a failed read or write at an ordinary later settings check.
#[derive(Default)]
pub(super) struct Saved {
    entries: BTreeMap<String, String>,
    removing: BTreeSet<String>,
    loaded: bool,
    pub(super) busy: bool,
    dirty: bool,
    retry: Option<f64>,
    retry_owners: Option<f64>,
}

impl Saved {
    pub(super) fn load(
        &mut self,
        store: &Store,
        removed: &mut BTreeSet<String>,
        os: &dyn car_policy::settings::os::Os,
        now: f64,
    ) -> bool {
        if self.retry_owners.is_none_or(|at| now >= at) && store.retry_folder_receipts().is_err() {
            self.retry_owners = Some(now + 30.);
        }
        if self.loaded || self.retry.is_some_and(|at| now < at && at <= now + 30.) {
            return false;
        }
        let rows = match store.watched_folders() {
            Ok(rows) => rows,
            Err(_) => {
                // Any unreadable list may hold a confirmed removal. Follow
                // receipts, but start nothing until the list can be read.
                self.busy = true;
                self.retry = Some(now + 30.);
                return false;
            }
        };
        self.busy = false;
        self.loaded = true;
        self.retry = None;
        for (key, path, removing) in rows {
            if !valid(&path)
                || configured::key(os, &Str::from(path.as_str())).as_deref() != Ok(&key)
            {
                continue;
            }
            if self.entries.len() < Store::WATCHED_LIMIT || self.entries.contains_key(&key) {
                self.entries.insert(key.clone(), path);
                if removing {
                    self.removing.insert(key.clone());
                    removed.insert(key);
                }
            }
        }
        true
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = &String> {
        self.entries.keys()
    }

    pub(super) fn keep(&mut self, key: &str, path: &str) {
        if self.entries.get(key).is_some_and(|known| known == path)
            || self.entries.len() >= Store::WATCHED_LIMIT
            || !valid(path)
            || !car_store::machine::ids::is_digest_text(key)
        {
            return;
        }
        self.entries.insert(key.into(), path.into());
        self.dirty = true;
    }

    pub(super) fn removing(&self, key: &str) -> bool {
        self.removing.contains(key)
    }

    // Under the settings hold, before cancellation can fail. A damaged
    // settings list cannot set this bit.
    pub(super) fn removals(&mut self, store: &Store, keys: &BTreeSet<String>, now: f64) {
        let before = self.removing.len();
        self.removing.extend(
            keys.iter()
                .filter(|key| self.entries.contains_key(*key))
                .cloned(),
        );
        if self.removing.len() != before {
            self.dirty = true;
            self.retry = None;
            self.save(store, now);
        }
    }

    pub(super) fn settled(&mut self, key: &str) {
        self.dirty |= self.removing.remove(key);
    }

    fn save(&mut self, store: &Store, now: f64) {
        if !self.loaded || !self.dirty || self.retry.is_some_and(|at| now < at) {
            return;
        }
        let rows = self
            .entries
            .iter()
            .map(|(key, path)| (key.as_str(), path.as_str(), self.removing(key)));
        if store.save_watched_folders(rows).is_ok() {
            self.dirty = false;
            self.retry = None;
        } else {
            self.retry = Some(now + RETRY_SECONDS);
        }
    }
}

fn valid(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
        && path.chars().count() <= configured::PATH_MAX
        && !path.chars().any(char::is_control)
}

impl Homes {
    pub(super) fn finish_retiring(&mut self, app: &mut dyn HomesApp, store: &Store) -> Res<()> {
        let mut index = 0;
        while index < self.runs.len() {
            let key = self.runs[index].key.clone();
            let present = find(&self.previous, &key).is_some();
            let run = &mut self.runs[index];
            if run.retiring && !in_flight(store, &key, app.now())? {
                self.saved.settled(&key);
                if present {
                    run.retiring = false;
                    run.engine.set_retiring(false);
                    index += 1;
                    continue;
                }
                let mut gone = self.runs.remove(index);
                self.tried.retain(|(each, _)| each != &key);
                gone.close();
                app.info("a removed Codex home has nothing in flight any more; its lock is let go");
                continue;
            }
            index += 1;
        }
        Ok(())
    }

    pub(super) fn resume_retiring(
        &mut self,
        app: &mut dyn HomesApp,
        store: &Rc<Store>,
        wanted: &[(String, (String, Value))],
        now: f64,
        exe: Option<&str>,
    ) -> Res<()> {
        // Only on startup, a removal or a failed reopen. A running home
        // already checks settlement in sync, and drops its entry on close.
        let missing: Vec<_> = self
            .saved
            .entries
            .iter()
            .filter(|(key, _)| {
                find(wanted, key).is_none() && !self.runs.iter().any(|run| &run.key == *key)
            })
            .map(|(key, path)| (key.clone(), path.clone()))
            .collect();
        for (key, path) in missing {
            if find(&self.tried, &key).is_some_and(|at| now - at < RETRY_SECONDS) {
                continue;
            }
            if !in_flight(store, &key, app.now())? {
                self.saved.settled(&key);
                self.saved.entries.remove(&key);
                self.saved.dirty = true;
                continue;
            }
            if exe.is_none() {
                continue;
            }
            put(&mut self.tried, &key, now);
            let os = app.path_os();
            let text = Str::from(path.as_str());
            let entry = Value::Object(Map::from([
                ("path".into(), path.as_str().into()),
                ("alias".into(), "retiring".into()),
            ]));
            if !configured::well_formed(&*os, &Value::Array(vec![entry]))
                || configured::key(&*os, &text).as_deref() != Ok(key.as_str())
            {
                continue;
            }
            match guarded(|| self.start(app, store, &key, &path, &car_machine::json::NULL, exe)) {
                Ok("watched") => {
                    let run = self.runs.last_mut().expect("just started");
                    run.retiring = true;
                    run.engine.set_retiring(true);
                }
                Err(error) if error.is_newer() => return Err(error),
                Err(error) => app.record_failure("other Codex homes", &error),
                _ => {}
            }
        }
        for run in &self.runs {
            self.saved.keep(&run.key, &run.path);
        }
        self.saved.save(store, now);
        self.tried
            .retain(|(key, _)| find(wanted, key).is_some() || self.saved.entries.contains_key(key));
        Ok(())
    }
}
