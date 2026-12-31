//! What the local state wrote: written, cloud tasks, a newer engine, who wrote a turn, rescan evidence, eligibility.

use super::*;

impl LocalSource {
    /// `written()`: when this home's newest state and history databases were last written: their files' - and their
    /// write-ahead logs' - modification times, one stat each, nothing opened; None where there is none.
    pub fn written(&self) -> Result<Written> {
        let mut found = [None, None];
        for (slot, kind) in found.iter_mut().zip(["state", "history"]) {
            let path = newest_generation(self.os(), &self.home, kind)?;
            let mut times: Vec<f64> = Vec::new();
            if let Some(path) = path {
                for each in [path.clone(), format!("{path}-wal")] {
                    if let Some(seconds) = std::fs::metadata(&each)
                        .ok()
                        .and_then(|facts| facts.modified().ok())
                        .and_then(|moment| moment.duration_since(std::time::UNIX_EPOCH).ok())
                    {
                        times.push(
                            seconds.as_secs() as f64 + f64::from(seconds.subsec_nanos()) * 1e-9,
                        );
                    }
                }
            }
            *slot = times.into_iter().reduce(f64::max);
        }
        Ok(Written {
            state_written: found[0],
            history_written: found[1],
        })
    }

    /// `cloud_tasks()`: how many cloud tasks the app knows: the entries under its `CLOUD_PREFIX` keys in the home's
    /// GLOBAL_STATE file, a count and nothing of them - or None where the file cannot be read as JSON.
    pub fn cloud_tasks(&self) -> Option<i64> {
        const PREFIX: &str = "cloud-thread-prototype-threads-by-account-v1.";
        const MAX_GLOBAL_STATE: u64 = 16 * 1024 * 1024;
        let path = child(&self.home, car_config::names::APP_STATE);
        if self.os().is_symlink(Path::new(&path)) {
            return None;
        }
        let size = std::fs::metadata(&path).ok()?.len();
        if size > MAX_GLOBAL_STATE {
            return None;
        }
        let text = String::from_utf8(car_machine::pyfile::read(&path).ok()?).ok()?;
        let data = car_machine::compat::loads(&text).ok()?;
        let (mut count, mut stack) = (0i64, vec![(&data, 0u32)]);
        while let Some((value, depth)) = stack.pop() {
            let Value::Object(map) = value else {
                continue;
            };
            if depth > 4 {
                continue;
            }
            for (key, held) in map {
                if key.as_str().is_some_and(|word| word.starts_with(PREFIX)) {
                    count += match held {
                        Value::Array(items) => items.len() as i64,
                        Value::Object(items) => items.len() as i64,
                        _ => 1,
                    };
                } else {
                    stack.push((held, depth + 1));
                }
            }
        }
        Some(count)
    }

    // -------------------------------------------------------------------------------------------- __init__.py
    /// `newer_than_engine(thread_id, kinds, engine_version)`: whether a conversation of one of `kinds` (P18) says a
    /// Codex newer than `engine_version` (the engine's `codex --version`) wrote it - the version skew guard.
    pub fn newer_than_engine(
        &self,
        thread_id: &str,
        kinds: &BTreeSet<String>,
        engine_version: &Value,
    ) -> Result<bool> {
        if kinds.is_empty() {
            return Ok(false);
        }
        let written = match self.written_by(thread_id, kinds)? {
            Some(version) => Value::from(version.as_str()),
            None => Value::Null,
        };
        Ok(eligibility::newer_than_engine(&written, engine_version))
    }

    /// `written_by(thread_id, kinds)`: the Codex version a conversation of one of `kinds` (P18) - a terminal's, VS
    /// Code's, never the app's own - says wrote it: its file's first line's `cli_version`, or None. Read only for a
    /// kind a plug names, so the standard edition, which names none, never reads it.
    pub fn written_by(&self, thread_id: &str, kinds: &BTreeSet<String>) -> Result<Option<String>> {
        let none = BTreeSet::new();
        if kinds.is_empty()
            || self.taken(thread_id, &none, None)?
            || !self.taken(thread_id, kinds, None)?
        {
            return Ok(None);
        }
        let Some(path) = self.rollout_path(thread_id)? else {
            return Ok(None);
        };
        let payload = rollout::session_meta(&path)?;
        Ok(
            match payload.as_ref().and_then(|map| map.get("cli_version")) {
                Some(Value::Str(text)) => text.as_str().map(str::to_owned),
                _ => None,
            },
        )
    }

    /// `_composed(thread_id, row, turn_id, strict)`: whether a conversation an agent made (thread_source
    /// agent_created_thread) is the person's in the turn `turn_id` - else its latest, the one a recovery is about -
    /// which they started from the input box, by the trigger the rollout records for it (issue #54). Unknown, and any
    /// other kind, is False; a strict read that cannot read raises SourceError, so the engine defers.
    fn composed(
        &self,
        thread_id: &str,
        row: &Row,
        turn_id: Option<&str>,
        strict: bool,
    ) -> Result<bool> {
        if row.get("thread_source").text() != Some(AGENT_CREATED_THREAD) {
            return Ok(false);
        }
        let outcome = (|| -> Result<bool> {
            let path =
                rollout::confined(self.os(), &self.home, thread_id, &row.value("rollout_path"))?;
            match path {
                Some(path) => {
                    Ok(rollout::turn_trigger(&path, turn_id)?.as_deref() == Some(COMPOSER))
                }
                None => Ok(false),
            }
        })();
        match outcome {
            Err(Error::Os) if strict => Err(Error::unavailable()),
            Err(Error::Os) => Ok(false),
            other => other,
        }
    }

    /// `rescan_evidence(thread_id, turn_id)`: what the conversation's current file says of the failed turn `turn_id`
    /// (`rollout::superseded_in`), for a person's Rescan and reconcile (v0.6.16, issue #39) while Codex's history is
    /// behind it: the file `eligibility` names, so one confined to the sessions folder whose first line says it is
    /// this conversation's - a split's A_B file too (issue #30). `unreadable` for anything that cannot be read, or for
    /// a conversation not taken up.
    pub fn rescan_evidence(&self, thread_id: &str, turn_id: &str) -> &'static str {
        if !is_uuid(turn_id) {
            return rollout::UNREADABLE;
        }
        match self.eligibility(thread_id, true, None, None, None) {
            Ok((Some(path), _)) => rollout::superseded_in(&path, turn_id, None),
            _ => rollout::UNREADABLE,
        }
    }

    // ------------------------------------------------------------------------------------------- history.py
    /// `_eligibility(thread_id, strict, kinds, turn_id, widened)`: `(its file, None)` for a conversation taken up - a
    /// person's own desktop one (A15), a kind (P18, `kinds`) or label (P19, `widened`) the plug names, else this
    /// tick's - or `(None, why not)`. `strict` (latest) re-raises transient I/O as SourceError, so the engine defers;
    /// agent-made: `turn_id` (#54).
    pub fn eligibility(
        &self,
        thread_id: &str,
        strict: bool,
        kinds: Option<&BTreeSet<String>>,
        turn_id: Option<&str>,
        widened: Option<&BTreeSet<String>>,
    ) -> Result<Verdict> {
        let kinds = kinds.unwrap_or(&self.session_kinds);
        let widened = widened.unwrap_or(&self.widened);
        let not =
            |reason, kind: Option<String>| -> Verdict { (None, Some(Why::new(reason, kind))) };
        if !is_uuid(thread_id) {
            return Ok(not(skips_unknown(), None));
        }
        let Some(row) = self.thread_row(thread_id)? else {
            return Ok(not(skips_unknown(), None));
        };
        self.eligible_row(thread_id, strict, kinds, turn_id, widened, &row)
    }

    pub(super) fn thread_row(&self, thread_id: &str) -> Result<Option<Row>> {
        self.with_db("state", About::Thread(thread_id), |connection| {
            Ok(sql::first(
                connection,
                "SELECT rollout_path,source,thread_source,archived,history_mode FROM threads WHERE id=?",
                &[Param::Text(thread_id)],
            )?)
        })
    }

    pub(super) fn eligible_row(
        &self,
        thread_id: &str,
        strict: bool,
        kinds: &BTreeSet<String>,
        turn_id: Option<&str>,
        widened: &BTreeSet<String>,
        row: &Row,
    ) -> Result<Verdict> {
        let not =
            |reason, kind: Option<String>| -> Verdict { (None, Some(Why::new(reason, kind))) };
        let composed = !widened.contains("agent_created_threads")
            && self.composed(thread_id, row, turn_id, strict)?;
        let problem = eligibility::row_problem(
            &ThreadRow {
                source: row.get("source"),
                archived: row.get("archived"),
                thread_source: row.get("thread_source"),
                history_mode: row.get("history_mode"),
            },
            kinds,
            widened,
            composed,
        )?;
        if let Some(word) = problem {
            return Ok(not(skips_other_kind(), Some(word)));
        }
        let outcome = (|| -> Result<Verdict> {
            let path =
                rollout::confined(self.os(), &self.home, thread_id, &row.value("rollout_path"))?;
            let payload = match &path {
                None => None,
                Some(path) => rollout::session_meta(path)?,
            };
            let Some(payload) = payload else {
                return Ok(not(skips_other_kind(), Some("file".to_owned())));
            };
            if !payload
                .get("id")
                .is_some_and(|held| pyval::is(held, thread_id))
            {
                return Ok(not(skips_other_kind(), Some("file".to_owned())));
            }
            let first = Value::Object(payload.clone());
            let source = row.value("source");
            if !eligibility::originator_taken(&source, &first, kinds, widened)? {
                let word = skips::kind(
                    payload
                        .get("originator")
                        .unwrap_or(&car_machine::json::NULL),
                );
                return Ok(not(skips_other_kind(), Some(format!("originator {word}"))));
            }
            let own = row.value("thread_source");
            let found = eligibility::kind_of(&source, &first, kinds, widened)?;
            if found.is_none()
                || !pyval::eq(
                    payload
                        .get("thread_source")
                        .unwrap_or(&car_machine::json::NULL),
                    &own,
                )
            {
                let word = skips::kind(
                    payload
                        .get("thread_source")
                        .unwrap_or(&car_machine::json::NULL),
                );
                return Ok(not(skips_other_kind(), Some(format!("file {word}"))));
            }
            Ok((path, None))
        })();
        match outcome {
            // Transient (AV scanner, sharing violation) vs a genuinely ineligible thread.
            Err(Error::Os) if strict => Err(Error::unavailable()),
            Err(Error::Os) => Ok(not(skips_other_kind(), Some("file".to_owned()))),
            // F5 (AUDIT-v0628): a first line whose `originator` is a list or a dict (the `TypeError` of looking it up in a
            // set) skips that one rollout as an unreadable file is skipped - v0.6.26 let it out of the call, so one
            // damaged line stopped the read of every conversation in that tick.
            Err(Error::Python("ValueError" | "UnicodeError" | "TypeError")) => {
                Ok(not(skips_other_kind(), Some("file".to_owned())))
            }
            other => other,
        }
    }
}
