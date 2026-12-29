//! Whether anything may still run or wait in this Antigravity home, for the power action
//! (`source.activity`, `_history_agrees`, `_pending_relay_requests`, `history.count_queued_steps`).
//! Every folder is read only, and anything that cannot be read stays unknown, never zero.
use super::Desktop;
use super::words::{PRODUCT, word};
use crate::data::steps::Conversation as StepsDb;
use crate::data::summaries::MAX_CONVERSATIONS;
use crate::data::transcript;
use crate::files::{self, Fault, Sharing};
use crate::relay::MAX_NAMES;
use app_antigravity::listing::{self, Desktop as DesktopState, Row, projection_agrees};
use app_antigravity::relay::MAX_RECORD;
use app_antigravity::relay::document::{LEGACY, ROUTED};
use app_antigravity::relay::name::is_request_id;
use app_antigravity::task::{
    ACTIVITY_RECENT_SECONDS, is_activity_epoch, is_pending_relay_entry, is_recent_file,
    is_recent_summary, request_created_at,
};
use app_contract::error::{Answer, Read};
use app_contract::evidence::Activity;
use app_contract::ids::ConversationId;
use app_contract::traits::{ActivityReader, ActivityRequest};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

enum Agreement {
    Agrees,
    Behind,
    Unreadable(&'static str),
}

impl Desktop<'_> {
    fn history_agrees(
        &self,
        summaries: &[(&ConversationId, &Row)],
        request: &ActivityRequest,
        now: f64,
    ) -> Agreement {
        let by_id: BTreeMap<&ConversationId, &Row> = summaries.iter().copied().collect();
        let mut wanted = BTreeSet::new();
        for conv in &request.own {
            if conv.scope() != &self.scope {
                return Agreement::Behind;
            }
            let id = conv.id();
            if !wanted.insert(id) {
                continue;
            }
            let Some(&row) = by_id.get(id) else {
                return Agreement::Behind;
            };
            match transcript::read(&self.home, id) {
                Err(fault) => return Agreement::Unreadable(word(fault)),
                Ok(None) => return Agreement::Behind,
                Ok(Some(text)) => {
                    if !projection_agrees(Some(row), Some(&text.parsed)) {
                        return Agreement::Behind;
                    }
                }
            }
        }
        for &(id, row) in summaries {
            if wanted.contains(id) {
                continue;
            }
            let file_mtime = match transcript::mtime(&self.home, id) {
                Ok(mtime) => mtime,
                Err(fault) => return Agreement::Unreadable(word(fault)),
            };
            if row.is_subagent() && file_mtime.is_none() {
                continue;
            }
            let summary_recent = is_recent_summary(row.modified_at(), now, ACTIVITY_RECENT_SECONDS);
            let file_recent =
                file_mtime.is_some_and(|at| is_recent_file(at, now, ACTIVITY_RECENT_SECONDS));
            if summary_recent || file_recent {
                match transcript::read(&self.home, id) {
                    Err(fault) => return Agreement::Unreadable(word(fault)),
                    Ok(None) => return Agreement::Behind,
                    Ok(Some(text)) => {
                        if !projection_agrees(Some(row), Some(&text.parsed)) {
                            return Agreement::Behind;
                        }
                    }
                }
            }
        }
        let brain = self.home.brain();
        match fs::symlink_metadata(&brain) {
            Err(error) if Fault::of(&error) == Fault::NotFound => return Agreement::Agrees,
            Err(error) => return Agreement::Unreadable(word(Fault::of(&error))),
            Ok(meta) if files::is_link(&meta) => return Agreement::Unreadable("not_a_plain_file"),
            Ok(meta) if !meta.is_dir() => return Agreement::Unreadable("not_a_plain_file"),
            Ok(_) => {}
        }
        let (entries, whole) = match files::list(&brain, MAX_CONVERSATIONS) {
            Ok(found) => found,
            Err(fault) => return Agreement::Unreadable(word(fault)),
        };
        if !whole {
            return Agreement::Unreadable("more_conversations");
        }
        for entry in entries {
            let Some(cid) = ConversationId::read(PRODUCT, &entry.name) else {
                continue;
            };
            if by_id.contains_key(&cid) {
                continue;
            }
            match transcript::mtime(&self.home, &cid) {
                Ok(None) => {}
                Ok(Some(at)) if is_recent_file(at, now, ACTIVITY_RECENT_SECONDS) => {
                    return Agreement::Behind;
                }
                Ok(Some(_)) => {}
                Err(fault) => return Agreement::Unreadable(word(fault)),
            }
        }
        Agreement::Agrees
    }

    /// Count unfinished relay requests and taken claims created since `booted`, strictly read-only.
    fn pending_relay_requests(&self, booted: f64) -> Result<u32, &'static str> {
        let Some(root) = self.relay_root.as_deref() else {
            return Err("no_relay_folder");
        };
        match fs::symlink_metadata(root) {
            Err(error) if Fault::of(&error) == Fault::NotFound => return Ok(0),
            Err(error) => return Err(word(Fault::of(&error))),
            Ok(meta) if files::is_link(&meta) || !meta.is_dir() => return Err("not_a_plain_file"),
            Ok(_) => {}
        }
        let mut count = 0u32;
        for name in [ROUTED, LEGACY] {
            count = count
                .checked_add(count_request_dir(&root.join(name), booted)?)
                .ok_or("too_many_requests")?;
        }
        count = count
            .checked_add(count_claims_dir(&root.join("claims"), booted)?)
            .ok_or("too_many_requests")?;
        Ok(count)
    }

    fn queued_steps_total(
        &self,
        summaries: &[(&ConversationId, &Row)],
        booted: f64,
    ) -> Result<u32, &'static str> {
        let mut total = 0u32;
        let folder_exists = self.home.conversations().is_dir();
        for &(id, row) in summaries {
            match StepsDb::open(&self.home, id) {
                Err(Fault::NotFound) if folder_exists => {}
                Err(fault) => return Err(word(fault)),
                Ok(open) => {
                    let waits = open.queued_steps(booted, row.modified_at()).map_err(word)?;
                    total = total.checked_add(waits).ok_or("too_many_queued")?;
                }
            }
        }
        Ok(total)
    }
}

fn count_request_dir(dir: &Path, booted: f64) -> Result<u32, &'static str> {
    match fs::symlink_metadata(dir) {
        Err(error) if Fault::of(&error) == Fault::NotFound => return Ok(0),
        Err(error) => return Err(word(Fault::of(&error))),
        Ok(meta) if files::is_link(&meta) || !meta.is_dir() => return Err("not_a_plain_file"),
        Ok(_) => {}
    }
    let (entries, whole) = files::list(dir, MAX_NAMES).map_err(word)?;
    if !whole {
        return Err("too_many_requests");
    }
    let mut count = 0u32;
    for entry in entries {
        let Some(stem) = entry.name.strip_suffix(".json") else {
            continue;
        };
        if !is_request_id(stem) {
            continue;
        }
        if !entry.plain_file {
            return Err("not_a_plain_file");
        }
        let raw = match files::read(&dir.join(&entry.name), MAX_RECORD, Sharing::Everyone) {
            Ok(raw) => raw,
            Err(Fault::NotFound) => continue,
            Err(fault) => return Err(word(fault)),
        };
        let created = request_created_at(&raw);
        let live = is_pending_relay_entry(created, entry.written_at, booted)
            .ok_or("request_time_unknown")?;
        if live {
            count = count.checked_add(1).ok_or("too_many_requests")?;
        }
    }
    Ok(count)
}

fn count_claims_dir(dir: &Path, booted: f64) -> Result<u32, &'static str> {
    match fs::symlink_metadata(dir) {
        Err(error) if Fault::of(&error) == Fault::NotFound => return Ok(0),
        Err(error) => return Err(word(Fault::of(&error))),
        Ok(meta) if files::is_link(&meta) || !meta.is_dir() => return Err("not_a_plain_file"),
        Ok(_) => {}
    }
    let (entries, whole) = files::list(dir, MAX_NAMES).map_err(word)?;
    if !whole {
        return Err("too_many_requests");
    }
    let mut count = 0u32;
    for entry in entries {
        if !entry.name.ends_with(".part") {
            continue;
        }
        if !entry.plain_file {
            return Err("not_a_plain_file");
        }
        let live =
            is_pending_relay_entry(None, entry.written_at, booted).ok_or("claim_time_unknown")?;
        if live {
            count = count.checked_add(1).ok_or("too_many_requests")?;
        }
    }
    Ok(count)
}

fn unknown_activity(reason: &'static str) -> Activity {
    Activity {
        running: Answer::of(None, reason),
        pending: Answer::of(None, reason),
    }
}

impl ActivityReader for Desktop<'_> {
    fn activity(&self, request: &ActivityRequest) -> Read<Activity> {
        self.here(&request.scope)?;
        let now = self.now()?.seconds();
        if !is_activity_epoch(now) {
            return Ok(unknown_activity("clock_not_set"));
        }
        let (all, whole) = self.listed()?;
        if !whole {
            return Ok(unknown_activity("more_conversations"));
        }
        if all.iter().any(|one| one.row.is_none()) {
            return Ok(unknown_activity("damaged_row"));
        }
        let summaries: Vec<(&ConversationId, &Row)> = all
            .iter()
            .filter_map(|one| {
                let row = one.row.as_deref()?;
                let there = transcript::is_present(&self.home, &one.id);
                (!listing::is_counted_elsewhere(row, self.cli_engine, there))
                    .then_some((&one.id, row))
            })
            .collect();
        match self.history_agrees(&summaries, request, now) {
            Agreement::Agrees => {}
            Agreement::Behind => return Ok(unknown_activity("history_behind")),
            Agreement::Unreadable(reason) => return Ok(unknown_activity(reason)),
        }
        let booted = request.since_boot.seconds();
        if !is_activity_epoch(booted) {
            return Ok(unknown_activity("boot_time_unknown"));
        }
        let relay_started = self.relay_run().map(|id| id.started_at);
        let processes = self.desktop_processes.as_ref().and_then(|reader| reader());
        let state = DesktopState::read(processes.as_deref(), relay_started);
        let running = match state.running {
            Some(false) => Answer::Known(0),
            Some(true) => {
                if summaries.iter().any(|(_, row)| row.summary.summary_unreadable) {
                    Answer::of(None, "summary_unreadable")
                } else {
                    let count = summaries
                        .iter()
                        .filter(|(_, row)| listing::is_running(row, now, booted))
                        .count();
                    Answer::of(u32::try_from(count).ok(), "too_many_running")
                }
            }
            None => Answer::of(None, "app_state_unknown"),
        };
        let pending = match self.pending_relay_requests(booted) {
            Err(reason) => Answer::of(None, reason),
            Ok(relay_queued) => match self.queued_steps_total(&summaries, booted) {
                Err(reason) => Answer::of(None, reason),
                Ok(step_queued) => Answer::of(
                    relay_queued.checked_add(step_queued),
                    "too_many_queued",
                ),
            },
        };
        Ok(Activity { running, pending })
    }
}
