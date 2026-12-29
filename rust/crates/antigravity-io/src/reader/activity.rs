//! Whether anything may still run or wait in this Antigravity home, for the power action
//! (`source.activity`, `_history_agrees`, `_pending_relay_requests`, `history.count_queued_steps`).
//! Every folder is read only, and anything that cannot be read stays unknown, never zero.
use super::Desktop;
use super::words::{PRODUCT, word};
use crate::data::Home;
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
use app_contract::evidence::{Activity, Scope};
use app_contract::ids::ConversationId;
use app_contract::traits::{ActivityReader, ActivityRequest};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub enum Agreement {
    Agrees,
    Behind,
    Unreadable(&'static str),
}

/// Whether summaries and transcripts agree for `request.own` and every recent conversation (`source._history_agrees`).
pub fn history_agrees(
    home: &Home,
    scope: &Scope,
    summaries: &[(&ConversationId, &Row)],
    request: &ActivityRequest,
    now: f64,
) -> Agreement {
    let by_id: BTreeMap<&ConversationId, &Row> = summaries.iter().copied().collect();
    let mut wanted = BTreeSet::new();
    for conv in &request.own {
        if conv.scope() != scope {
            return Agreement::Behind;
        }
        let id = conv.id();
        if !wanted.insert(id) {
            continue;
        }
        let Some(&row) = by_id.get(id) else {
            return Agreement::Behind;
        };
        match transcript::read(home, id) {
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
        let file_mtime = match transcript::mtime(home, id) {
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
            match transcript::read(home, id) {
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
    let brain = home.brain();
    match fs::symlink_metadata(&brain) {
        Ok(meta) if meta.is_dir() && !files::is_link(&meta) => {}
        // One that was moved and left a link behind is not walked: the listed conversations were read through it.
        Ok(_) => return Agreement::Agrees,
        Err(error) if Fault::of(&error) == Fault::NotFound => return Agreement::Agrees,
        Err(error) => return Agreement::Unreadable(word(Fault::of(&error))),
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
        match transcript::mtime(home, &cid) {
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

/// Count steps with status 11 (QUEUED) since `booted` for one conversation (`history.count_queued_steps`).
pub fn queued_steps_of(
    home: &Home,
    id: &ConversationId,
    row: &Row,
    booted: f64,
) -> Result<u32, &'static str> {
    match StepsDb::open(home, id) {
        Err(Fault::NotFound) => Ok(0),
        Err(fault) => Err(word(fault)),
        Ok(open) => open.queued_steps(booted, row.modified_at()).map_err(word),
    }
}

impl Desktop<'_> {
    /// Count unfinished relay requests and taken claims created since `booted`, strictly read-only.
    fn pending_relay_requests(&self, booted: f64) -> Result<u32, &'static str> {
        let Some(root) = self.relay_root.as_deref() else {
            return Err("no_relay_folder");
        };
        match files::plain_folder(root, false) {
            Err(Fault::NotFound) => return Ok(0),
            found => found.map_err(word)?,
        }
        Ok(count_request_dir(&root.join(ROUTED), booted)?
            + count_request_dir(&root.join(LEGACY), booted)?
            + count_claims_dir(&root.join("claims"), booted)?)
    }

    fn queued_steps_total(
        &self,
        summaries: &[(&ConversationId, &Row)],
        booted: f64,
    ) -> Result<u32, &'static str> {
        let mut total = 0u32;
        for &(id, row) in summaries {
            let waits = queued_steps_of(&self.home, id, row, booted)?;
            total = total.checked_add(waits).ok_or("too_many_queued")?;
        }
        Ok(total)
    }
}

/// The names in a folder of the relay's. One that is not there holds none.
fn names(dir: &Path) -> Result<Vec<files::Entry>, &'static str> {
    match files::plain_folder(dir, false) {
        Err(Fault::NotFound) => return Ok(Vec::new()),
        found => found.map_err(word)?,
    }
    match files::list(dir, MAX_NAMES).map_err(word)? {
        (entries, true) => Ok(entries),
        _ => Err("too_many_requests"),
    }
}

/// The requests nobody has taken. One that cannot be read is as old as its file.
fn count_request_dir(dir: &Path, booted: f64) -> Result<u32, &'static str> {
    let mut count = 0;
    for entry in names(dir)? {
        if !entry.name.strip_suffix(".json").is_some_and(is_request_id) {
            continue;
        }
        let raw = files::read(&dir.join(&entry.name), MAX_RECORD, Sharing::Everyone);
        if raw == Err(Fault::NotFound) {
            continue;
        }
        let created = raw.ok().and_then(|raw| request_created_at(&raw));
        count += u32::from(
            is_pending_relay_entry(created, entry.written_at, booted)
                .ok_or("request_time_unknown")?,
        );
    }
    Ok(count)
}

/// The requests a relay took and has not finished.
fn count_claims_dir(dir: &Path, booted: f64) -> Result<u32, &'static str> {
    let mut count = 0;
    for entry in names(dir)? {
        if entry.name.ends_with(".part") {
            count += u32::from(
                is_pending_relay_entry(None, entry.written_at, booted)
                    .ok_or("claim_time_unknown")?,
            );
        }
    }
    Ok(count)
}

pub fn unknown_activity(reason: &'static str) -> Activity {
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
        match history_agrees(&self.home, &self.scope, &summaries, request, now) {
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
                if summaries
                    .iter()
                    .any(|(_, row)| row.summary.summary_unreadable)
                {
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
                Ok(step_queued) => {
                    Answer::of(relay_queued.checked_add(step_queued), "too_many_queued")
                }
            },
        };
        Ok(Activity { running, pending })
    }
}
