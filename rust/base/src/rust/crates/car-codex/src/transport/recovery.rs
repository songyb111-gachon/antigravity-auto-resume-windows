//! A recovery keeps the main's identity through the launch guard. A server named by
//! the databases is diagnostic and may be different on the very next look.
use super::*;
use car_platform::paths::normcase;

#[derive(Default)]
pub(super) struct Writer {
    hint: Option<(String, f64)>,
    thread: Option<String>,
    // Round-robin over due blocked conversations, one lock per backoff.
    after: Option<String>,
    candidate: Option<String>,
}

// Only a veto survives a look. Permission always needs a fresh read.
// The server on recovery_identity is deliberately null. Use the fresh pairing.
pub(super) struct LockCheck {
    folder: String,
    app: Value,
    started: u64,
    at: f64,
}

fn created(row: &Value) -> Option<u64> {
    let Value::Int(time) = index(row, "created").ok()? else {
        return None;
    };
    u64::try_from(time.as_i64()?).ok().filter(|at| *at > 0)
}

impl Backend {
    /// The last checked image. Never reopen it just to compare a reading.
    pub fn usage_image(&self) -> Option<(String, u64, u64)> {
        self.version_signature
            .map(|(size, modified)| (self.codex_exe.clone(), size, modified))
    }

    /// `app_unmatched_reason`.
    pub fn app_unmatched_reason(&self) -> &'static str {
        if self.app_look_why == Some("named_engine") {
            UNMATCHED_NAMED_ENGINE
        } else {
            UNMATCHED
        }
    }

    fn missing_locks(&mut self, folder: &str, app: &Value, thread: &str) -> bool {
        let Ok(server) = index(app, "server") else {
            return false;
        };
        let started = if matches!(server, Value::Null) {
            // Several possible servers. Evidence must postdate every candidate.
            self.rows()
                .unwrap_or_default()
                .iter()
                .filter(|row| pairing::engine_row(self.system.as_ref(), row))
                .try_fold(0, |latest, row| Some(latest.max(created(row)?)))
                .filter(|at| *at > 0)
        } else {
            created(server)
        };
        let Some(started) = started else { return false };
        let now = self.system.monotonic();
        if let Some(check) = &self.lock_check
            && check.folder == folder
            && check.app == *app
            && check.started == started
            && (0.0..pairing::INVENTORY_SECONDS).contains(&(now - check.at))
        {
            return true;
        }
        let missing = check_folder(folder, started, || {
            crate::source::LocalSource::new(
                Arc::new(crate::system::PolicyOs),
                &self.codex_home,
                None,
            )
            .ok()?
            .written_without_lock(thread, folder, started)
        });
        self.lock_check = missing.then(|| LockCheck {
            folder: folder.into(),
            app: app.clone(),
            started,
            at: now,
        });
        missing
    }

    fn lock_folder(&self) -> String {
        winpath::join(&self.codex_home, "thread-writer-locks")
    }

    fn lock_path(&self, thread_id: &str) -> String {
        winpath::path_str(&winpath::join(
            &self.lock_folder(),
            &format!("{thread_id}.lock"),
        ))
    }

    pub(super) fn users(&self, thread_id: &str) -> Result<Vec<Value>> {
        self.system.resource_users(&[self.lock_path(thread_id)])
    }

    /// `loaded(thread_id, app_identity)`: "loaded", "notLoaded", "elsewhere" or "unknown".
    pub fn loaded(&mut self, thread_id: &str, app_identity: &Value) -> Result<&'static str> {
        self.session_holder = None;
        match self.loaded_inner(thread_id, app_identity) {
            Ok(word) => Ok(word),
            Err(
                Error::Adapter(_)
                | Error::Os
                | Error::Python("ValueError" | "KeyError" | "TypeError"),
            ) => Ok("unknown"),
            Err(other) => Err(other),
        }
    }

    fn loaded_inner(&mut self, thread_id: &str, app_identity: &Value) -> Result<&'static str> {
        canonical_uuid(thread_id)?;
        self.compatible()?;
        if !pyval::truthy(app_identity)
            || (self.named_engine && self.app_look_why == Some("named_engine"))
        {
            return Ok("unknown");
        }
        let folder = self.lock_folder();
        // A home without the folder has never said which conversation is open.
        if !std::path::Path::new(&folder).is_dir() {
            return Ok("unknown");
        }
        let system = self.system.as_ref();
        let rows = pairing::inventory(system)?;
        let (writer, users) =
            pairing::conversation_writer(system, &rows, app_identity, &self.lock_path(thread_id))?;
        if let Some(path) = writer {
            if path.to_lowercase() == self.codex_exe.to_lowercase() {
                return Ok("loaded");
            }
            // The unscoped inventory cannot name a build across several
            // roots. Keep only a short-lived hint from the verified lock.
            let descendants = match pairing::server_engines(system, &rows) {
                Err(Error::Adapter("desktop_main_missing_or_ambiguous")) => Vec::new(),
                result => result?,
            };
            self.writer.hint = (!descendants
                .iter()
                .any(|p| p.to_lowercase() == path.to_lowercase()))
            .then(|| (path.clone(), system.monotonic()));
            if self.require_holder || self.writer.hint.is_some() {
                self.writer.thread = Some(thread_id.into());
            }
            self.served_elsewhere = vec![path];
            return Ok("unknown");
        }
        let Some(app) = self
            .app_identity()?
            .filter(|app| pairing::same_process(app, app_identity))
        else {
            return Ok("unknown");
        };
        if users.is_empty() {
            return Ok(if !self.missing_locks(&folder, &app, thread_id) {
                "notLoaded"
            } else {
                "unknown"
            });
        }
        if users.len() == 1
            && self.server_holds == Some(true)
            && pairing::session_kind(
                self.system.as_ref(),
                self.rows.as_deref(),
                &users[0],
                &self.codex_exe,
            )?
        {
            self.session_holder = Some((
                index(&users[0], "pid")?.clone(),
                index(&users[0], "created")?.clone(),
            ));
            return Ok("elsewhere");
        }
        Ok("unknown")
    }

    /// A single thread to recheck, only for the build it identified.
    pub fn writer_for(&self, image: &str) -> Option<&str> {
        let (path, _) = self.writer.hint.as_ref()?;
        if normcase(path) != normcase(image) {
            return None;
        }
        self.writer.thread.as_deref()
    }

    pub fn seek_writer(&mut self, thread: &str) {
        if self.require_holder && !self.named_engine && canonical_uuid(thread).is_ok() {
            let after = self.writer.after.as_deref().unwrap_or("");
            if self
                .writer
                .candidate
                .as_deref()
                .is_none_or(|old| (thread <= after, thread) < (old <= after, old))
            {
                self.writer.candidate = Some(thread.to_owned());
            }
        }
    }

    // A later home-wide look may lose the path. Keep one thread to ask
    // about again, never the answer that it was loaded.
    pub fn home_writer_pending(&self) -> bool {
        self.writer.candidate.is_some()
            || self.writer.thread.is_some()
            || self.served_elsewhere.len() == 1
    }

    /// Reprove the exact lock, or the desktop engine holding this home's databases.
    pub fn home_writer(&mut self, config: &car_config::Os) -> Option<Self> {
        if !self.require_holder || self.named_engine || !self.home_writer_pending() {
            return None;
        }
        let system = self.system.as_ref();
        let rows = pairing::inventory(system).ok()?;
        let blocked = self.writer.candidate.take();
        if blocked.is_some() {
            self.writer.after.clone_from(&blocked);
        }
        let writer = blocked
            .as_ref()
            .or(self.writer.thread.as_ref())
            .and_then(|thread| {
                let lock = self.lock_path(thread);
                let main = pairing::live_main(system, &rows, || {
                    system.resource_users(std::slice::from_ref(&lock))
                })
                .ok()?;
                pairing::conversation_writer(system, &rows, &main, &lock)
                    .ok()?
                    .0
            });
        let path = if let Some(path) = writer.as_ref() {
            path
        } else {
            let [hint] = self.served_elsewhere.as_slice() else {
                self.writer.thread = None;
                return None;
            };
            pairing::bind_desktop(system, &rows, hint, &self.codex_home, true, &mut Map::new())
                .ok()?;
            hint
        };
        if car_config::paths::engine_refused(config, path) {
            return None;
        }
        let mut next = Self::new(
            Arc::clone(&self.system),
            &self.codex_home,
            path,
            true,
            &self.product_version,
        );
        if next.codex_home != self.codex_home
            || next.codex_exe.to_lowercase() != path.to_lowercase()
            || next.codex_exe.to_lowercase() == self.codex_exe.to_lowercase()
            || car_config::paths::engine_refused(config, &next.codex_exe)
        {
            return None;
        }
        next.compatible().ok()?;
        Some(next)
    }

    // Keep a writer's build across other looks until engine_moved takes it.
    pub(super) fn retain_writer(&mut self, mut previous: Vec<String>) {
        if let Some((path, at)) = &self.writer.hint
            && previous.iter().any(|p| normcase(p) == normcase(path))
            && (0.0..=pairing::INVENTORY_SECONDS).contains(&(self.system.monotonic() - at))
        {
            self.served_elsewhere = vec![path.clone()];
        } else if self.app_look == Some("matched")
            && let Some(rows) = self.rows()
            && let Ok(paths) = pairing::server_engines(self.system.as_ref(), rows)
        {
            previous.retain(|path| paths.iter().any(|p| normcase(p) == normcase(path)));
            self.served_elsewhere = previous;
        }
    }

    pub fn recovery_identity(&mut self, thread: Option<&str>) -> Result<Value> {
        self.app_with_writer(thread).map(|(app, _)| app)
    }

    /// The second result is true only when this very call proved the conversation loaded.
    /// Hand it directly to the adjacent gate, never keep it on the shared backend.
    pub fn app_with_writer(&mut self, thread: Option<&str>) -> Result<(Value, bool)> {
        let pair = self.app_identity()?;
        self.recovery_from(pair, thread)
    }

    // Reuse this exact inventory when a reader also needs the diagnostic pair.
    pub(crate) fn recovery_from(
        &mut self,
        pair: Option<Value>,
        thread: Option<&str>,
    ) -> Result<(Value, bool)> {
        if let Some(mut app) = pair
            && let Value::Object(map) = &mut app
        {
            map.insert("server".into(), Value::Null);
            return Ok((app, false));
        }
        // A second home without a database holder, or several app roots,
        // must prove this very conversation.
        // Never carry the proof over to another thread or a home-wide query.
        let (Some(id), Some("unmatched"), Some(rows)) =
            (thread, self.app_look, self.rows.as_deref())
        else {
            return Ok((Value::Null, false));
        };
        let Ok(mut app) = pairing::live_main(self.system.as_ref(), rows, || {
            canonical_uuid(id)?;
            // Only multiple roots ask here. Without the folder, loaded cannot
            // prove a writer even if we could choose a root.
            if !std::path::Path::new(&self.lock_folder()).is_dir() {
                return Ok(Vec::new());
            }
            self.users(id)
        }) else {
            return Ok((Value::Null, false));
        };
        if self.loaded(id, &app)? != "loaded" {
            return Ok((Value::Null, false));
        }
        self.app_look = Some("matched");
        self.app_look_why = None;
        self.served_elsewhere.clear();
        self.server_holds = Some(false);
        if let Value::Object(map) = &mut app {
            map.insert("server".into(), Value::Null);
        }
        Ok((app, true))
    }
}

// Only desktop writes without corresponding locks can contradict an idle folder.
fn check_folder(folder: &str, started: u64, read: impl FnOnce() -> Option<bool>) -> bool {
    match std::fs::symlink_metadata(folder) {
        Ok(dir) if dir.is_dir() && dir.file_attributes() & 0x400 == 0 => {
            if dir.creation_time().max(dir.last_write_time()) >= started {
                return false;
            }
        }
        _ => return true,
    }
    read().unwrap_or(true)
}

#[test]
fn a_touched_directory_needs_zero_database_reads() {
    let mut reads = 0;
    assert!(!check_folder(".", 1, || {
        reads += 1;
        Some(true)
    }));
    assert_eq!(reads, 0);
}
