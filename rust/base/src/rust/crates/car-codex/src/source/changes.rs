//! Extra evidence for the minute self-check only. Never used to grant eligibility.
use super::*;
use crate::values::{DESKTOP_ORIGINATORS, INTERNAL_THREAD_SOURCES, OWN_THREAD_SOURCES};
use car_machine::pyval::text;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scan {
    Plain,
    Remember,
    Check,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HistoryChange {
    None,
    DesktopMode,
    NeedsHistory,
}

fn timestamp(value: &Value) -> Option<f64> {
    match value {
        Value::Float(x) if x.is_finite() => Some(*x),
        Value::Int(n) => n.as_i64().map(|n| n as f64),
        _ => None,
    }
}

fn internal(word: &str) -> bool {
    INTERNAL_THREAD_SOURCES.contains(&word)
        || matches!(word, "exec" | "review" | "internal" | "mcp" | "codex_exec")
        || word.to_ascii_lowercase().contains("subagent")
}

fn label_changed(value: &Value) -> Option<bool> {
    let word = match value {
        Value::Null => return Some(false),
        _ => text(value)?,
    };
    if internal(word) || word.is_empty() {
        return None;
    }
    Some(!OWN_THREAD_SOURCES.contains(&Some(word)))
}

impl LocalSource {
    pub(super) fn inspect_row(
        &self,
        id: &str,
        turn: Option<&str>,
        row: &Row,
        change: Option<&mut HistoryChange>,
    ) -> Result<Verdict> {
        let verdict =
            self.eligible_row(id, false, &self.session_kinds, turn, &self.widened, row)?;
        if let Some(change) = change
            && let Some(why) = &verdict.1
            && why.reason == skips_other_kind()
            && let Some(kind) = why.kind.as_deref()
            && !matches!(kind, "archived" | "file")
            && (!kind.starts_with("originator ") || crate::unknown::unknown_label(kind).is_some())
        {
            *change = self.change(id, row).unwrap_or(HistoryChange::None);
        }
        Ok(verdict)
    }

    fn change(&self, id: &str, row: &Row) -> Option<HistoryChange> {
        if !matches!(row.get("archived"), Cell::Int(0) | Cell::Real(0.0)) {
            return None;
        }
        let source = row.get("source").text()?;
        if matches!(source, "" | "cli") || internal(source) {
            return None;
        }
        let own = row.value("thread_source");
        let thread = label_changed(&own)?;
        let mode = row.get("history_mode").text().filter(|s| !s.is_empty())? != "paginated";
        let path =
            rollout::confined(self.os(), &self.home, id, &row.value("rollout_path")).ok()??;
        let payload = Value::Object(rollout::session_meta(&path).ok()??);
        let Value::Object(first) = &payload else {
            return None;
        };
        if text(first.get("id")?)? != id {
            return None;
        }
        let file = text(first.get("source")?)?;
        if file.is_empty() || internal(file) {
            return None;
        }
        let label = first
            .get("thread_source")
            .unwrap_or(&car_machine::json::NULL);
        let changed = label_changed(label)?;
        if !thread && !changed && !pyval::eq(&own, label) {
            return None;
        }
        let author = text(first.get("originator")?)?;
        if author.is_empty() || (internal(author) && author != "codex_exec") {
            return None;
        }
        let new_author = !crate::unknown::known_originator(author);
        let new_file = !matches!(file, "vscode" | "cli");
        // A known part of the header must still fit an app conversation.
        // A handoff can be a previous conversation, never a new desktop one.
        let possible = eligibility::APPS.iter().any(|kind| {
            eligibility::shape(kind).is_some_and(|shape| {
                (new_file || file == shape.first_source)
                    && (new_author || shape.originators.contains(&author))
                    && (!eligibility::FORKS_ONLY.contains(kind) || eligibility::forked(&payload))
            })
        });
        if !possible {
            return None;
        }
        if source != "vscode" || new_file || thread || changed || new_author {
            Some(HistoryChange::NeedsHistory)
        } else if mode {
            Some(if DESKTOP_ORIGINATORS.contains(&author) {
                HistoryChange::DesktopMode
            } else {
                HistoryChange::NeedsHistory
            })
        } else {
            None
        }
    }

    // A bounded witness for a turn accepted before it reached the store.
    pub(super) fn accepted(&self, id: &str, turn: &str) {
        let mut owners = self
            .owners
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if owners.accepted.get(id).is_some_and(|old| old == turn) {
            return;
        }
        owners.accepted.shift_remove(id);
        if owners.accepted.len() >= OWNERS_HELD {
            owners.accepted.shift_remove_index(0);
        }
        owners.accepted.insert(id.to_owned(), turn.to_owned());
    }

    pub(super) fn mark_change(&self, entry: &mut Map, change: HistoryChange) {
        if change == HistoryChange::None {
            return;
        }
        let (Some(id), Some(turn)) = (text(&entry["thread_id"]), text(&entry["turn_id"])) else {
            return;
        };
        let known = change == HistoryChange::DesktopMode
            || self
                .owners
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .accepted
                .get(id)
                .is_some_and(|old| old != turn);
        // False still needs proof from this home's recovery records.
        entry.insert("changed_history".into(), Value::Bool(known));
    }

    /// The minute check alone needs private evidence beside the ordinary skip reason.
    pub fn watch_skips(
        &self,
        since: &Value,
        before: &Value,
        known: &BTreeSet<String>,
    ) -> Result<Map> {
        let mut result =
            self.passed_over_with(since, before, false, known, None, None, Scan::Check)?;
        if let Some(Value::Array(rows)) = result.get_mut("passed")
            && rows
                .iter()
                .any(|row| matches!(row, Value::Object(m) if m.contains_key("changed_history")))
        {
            // Cached ownership is only a candidate. A failed cross-check leaves
            // the skip in Diagnostics and supplies no evidence for a warning.
            let current = self.current_changes(rows).unwrap_or_default();
            for row in rows {
                if let Value::Object(m) = row
                    && m.contains_key("changed_history")
                    && !m
                        .get("thread_id")
                        .and_then(text)
                        .is_some_and(|id| current.contains(id))
                {
                    m.insert("history_outdated".into(), Value::Bool(true));
                }
            }
        }
        Ok(result)
    }

    // Only on a suspected change. Include successful and still-running turns,
    // which the failed-turn scan cannot see. Limit both the state lookup and
    // session header reads, and never promote an id outside this window.
    fn current_changes(&self, rows: &[Value]) -> Result<BTreeSet<String>> {
        let Some(start) = rows
            .iter()
            .filter_map(|row| match row {
                Value::Object(m) if m.contains_key("changed_history") => {
                    m.get("completed_at").and_then(timestamp)
                }
                _ => None,
            })
            .min_by(f64::total_cmp)
        else {
            return Ok(BTreeSet::new());
        };
        // Reserve a place in the bounded check for the newest unfamiliar label.
        // Only that conversation's own activity can supersede its failed turn.
        let label = rows
            .iter()
            .filter_map(|row| {
                let Value::Object(m) = row else { return None };
                let kind = crate::unknown::unknown_label(text(m.get("kind")?)?)?;
                Some((
                    timestamp(m.get("completed_at")?)?,
                    kind,
                    text(m.get("thread_id")?)?,
                ))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let priority = label.as_ref().map_or("", |x| x.2);
        let activity = self.scan("history", |db| {
            Ok(sql::query(
                db,
                "SELECT thread_id,max(coalesce(completed_at,started_at)) AS recent
             FROM thread_turns WHERE coalesce(completed_at,started_at)>=?
             GROUP BY thread_id ORDER BY thread_id = ? DESC, recent DESC LIMIT 513",
                &[Param::Real(start), Param::Text(priority)],
            )?)
        })?;
        let mut current = BTreeSet::new();
        if activity.is_empty() {
            return Ok(current);
        }
        let mut times = std::collections::BTreeMap::new();
        for row in &activity {
            if let Some(id) = row.get("thread_id").text()
                && let Some(at) = timestamp(&row.value("recent"))
            {
                times.insert(id, at);
            }
        }
        let mut cutoff = if activity.len() > 512 {
            timestamp(&activity[512].value("recent")).unwrap_or(f64::INFINITY)
        } else {
            f64::NEG_INFINITY
        };
        let args: Vec<_> = activity
            .iter()
            .take(512)
            .map(|row| row.get("thread_id").param())
            .collect();
        let marks = vec!["?"; args.len()].join(",");
        let state=self.with_db("state", About::DatabaseOnly,|db| Ok(sql::query(db,&format!(
            "SELECT id,rollout_path,source,thread_source,archived,history_mode FROM threads WHERE id IN ({marks})"),&args)?))?;
        let empty = BTreeSet::new();
        for row in &state {
            let Some(id) = row.get("id").text() else {
                continue;
            };
            let Some(&at) = times.get(id) else { continue };
            if self
                .eligible_row(id, false, &empty, None, &empty, row)?
                .1
                .is_none()
            {
                // Ties cannot establish that the change is newer.
                cutoff = cutoff.max(at);
            } else if self.change(id, row).is_some() {
                current.insert(id.to_owned());
            }
        }
        current.retain(|id| {
            let at = times[id.as_str()];
            if let Some((failed, _, thread)) = &label
                && id == thread
            {
                at == *failed
            } else {
                at > cutoff
            }
        });
        Ok(current)
    }

    /// What `look` finds (`owner(turns_id, turn_id)`), remembered where `remember` is set and both ids are text.
    pub(super) fn owner_for(
        &self,
        turns_id: Option<&str>,
        turn_id: Option<&str>,
        scan: Scan,
        look: impl FnOnce(Option<&mut HistoryChange>) -> Result<Owned>,
    ) -> Result<Observed> {
        let (Scan::Check | Scan::Remember, Some(thread), Some(turn)) = (scan, turns_id, turn_id)
        else {
            return Ok((look(None)?, HistoryChange::None));
        };
        let owners = || {
            self.owners
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        let key = (thread.to_owned(), turn.to_owned());
        let now = rollout::monotonic();
        {
            let mut held = owners();
            held.scoped(&self.widened, &self.session_kinds);
            if let Some(found) = held.get(&key, now) {
                return Ok(found);
            }
        }
        let mut change = HistoryChange::None;
        let found = (look(Some(&mut change))?, change);
        owners().put(key, now, found.clone());
        Ok(found)
    }
}
