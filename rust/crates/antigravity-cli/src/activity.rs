//! Whether anything may still run or wait in `agy`'s store (`CliSource.activity`).
//! Shares history agreement, running-row judgment and queued-step counts with `antigravity-io`.
use super::*;
use antigravity_io::reader::activity::{
    Agreement, history_agrees, queued_steps_of, unknown_activity,
};
use app_antigravity::{listing::Row, task::is_activity_epoch};
use std::collections::{BTreeMap, BTreeSet};

/// Only the store, the lock observation and the run count enter the activity decision.
struct StoreActivity<'a> {
    home: Home,
    lock: &'a dyn Fn(&ConversationId) -> store::LockFile,
    live: &'a dyn Fn() -> usize,
}

/// No program, Restart Manager or private state is needed to inspect a store.
pub fn inspect_activity(home: &Home, request: &ActivityRequest, now: f64) -> Read<Activity> {
    StoreActivity {
        home: home.clone(),
        lock: &|id| lock_with(home, id, Some(&|_| None)),
        live: &|| 0,
    }
    .read(request, now)
}

impl StoreActivity<'_> {
    /// Whether an `agy` process holds `start` or an ancestor conversation open (`CliSource._open`).
    /// Lazily inspects presence locks along the parent chain using `store::is_open`.
    /// When a named parent's row is absent, probes that parent's lock directly and otherwise leaves
    /// the ancestry unknown (`None`) rather than closed.
    fn is_open<'b>(
        &self,
        start: &'b ConversationId,
        by_id: &BTreeMap<&'b str, (&'b ConversationId, &'b Row)>,
        locks: &mut BTreeMap<String, store::LockFile>,
    ) -> Option<bool> {
        let mut chain = Vec::new();
        let mut seen = BTreeSet::new();
        let mut current = Some(start.as_str());
        while let Some(key) = current {
            if !seen.insert(key) {
                break;
            }
            let Some(&(cid, row)) = by_id.get(key) else {
                if let Some(parent_cid) = ConversationId::read(PRODUCT, key) {
                    let state = *locks
                        .entry(key.to_owned())
                        .or_insert_with(|| (self.lock)(&parent_cid));
                    // Even if this parent's lock is not held, its row is missing so its own parent is unknown.
                    chain.push(store::Member {
                        conversation: key,
                        parent: Some(""),
                        lock: state,
                    });
                }
                break;
            };
            let state = *locks
                .entry(key.to_owned())
                .or_insert_with(|| (self.lock)(cid));
            // A subagent (nesting_depth != 0) with no named parent has an unfollowable ancestry.
            let parent = match row.parent.as_deref() {
                Some(p) => Some(p),
                None if row.nesting_depth != 0 => Some(""),
                None => None,
            };
            chain.push(store::Member {
                conversation: key,
                parent,
                lock: state,
            });
            if matches!(
                state,
                store::LockFile::There {
                    held: Some(true) | None
                } | store::LockFile::Unsafe
            ) {
                break;
            }
            current = parent;
        }
        store::is_open(start.as_str(), &chain)
    }
}

impl ActivityReader for Cli<'_> {
    fn activity(&self, request: &ActivityRequest) -> Read<Activity> {
        if request.scope != self.scope {
            return Err(no("another_home"));
        }
        StoreActivity {
            home: self.home.clone(),
            lock: &|id| self.lock(id),
            live: &|| self.live_count(),
        }
        .read(request, self.now()?.seconds())
    }
}
impl StoreActivity<'_> {
    fn read(&self, request: &ActivityRequest, now: f64) -> Read<Activity> {
        if !is_activity_epoch(now) {
            return Ok(unknown_activity("clock_not_set"));
        }
        let (all, whole) = summaries(&self.home)?.all().map_err(told)?;
        if !whole {
            return Ok(unknown_activity("more_conversations"));
        }
        if all.iter().any(|one| one.row.is_none()) {
            return Ok(unknown_activity("damaged_row"));
        }
        let rows: Vec<(&ConversationId, &Row)> = all
            .iter()
            .filter_map(|one| {
                let row = one.row.as_deref()?;
                listing::is_shown_for_cli(row, true).then_some((&one.id, row))
            })
            .collect();
        let own_ids: BTreeSet<&ConversationId> = request
            .own
            .iter()
            .filter(|conv| conv.scope() == &request.scope)
            .map(Conversation::id)
            .collect();
        // A conversation opened and never written to has a row and no history: nothing of it can be behind.
        let begun: Vec<(&ConversationId, &Row)> = rows
            .iter()
            .copied()
            .filter(|(id, _)| {
                if own_ids.contains(id) {
                    return true;
                }
                let (db, text) = paths(&self.home, id);
                store::history_exists(present(&db), present(&text))
            })
            .collect();
        match history_agrees(&self.home, &request.scope, &begun, request, now) {
            Agreement::Agrees => {}
            Agreement::Behind => return Ok(unknown_activity("history_behind")),
            Agreement::Unreadable(reason) => return Ok(unknown_activity(reason)),
        }
        let booted = request.since_boot.seconds();
        if !is_activity_epoch(booted) {
            return Ok(unknown_activity("boot_time_unknown"));
        }
        if rows.iter().any(|(_, row)| row.summary.summary_unreadable) {
            return Ok(unknown_activity("summary_unreadable"));
        }
        let by_id: BTreeMap<&str, (&ConversationId, &Row)> = rows
            .iter()
            .map(|&(id, row)| (id.as_str(), (id, row)))
            .collect();
        let mut locks: BTreeMap<String, store::LockFile> = BTreeMap::new();
        let mut working: u32 = 0;
        let mut running_unknown = None;
        for &(id, row) in &rows {
            if listing::is_running(row, now, booted) {
                match self.is_open(id, &by_id, &mut locks) {
                    Some(true) => match working.checked_add(1) {
                        Some(next) => working = next,
                        None => {
                            running_unknown = Some("too_many_running");
                            break;
                        }
                    },
                    Some(false) => {}
                    None => {
                        running_unknown = Some("lock_unknown");
                        break;
                    }
                }
            }
        }
        let running = match running_unknown {
            Some(reason) => Answer::of(None, reason),
            None => {
                let live = (self.live)();
                let total = u32::try_from(live)
                    .ok()
                    .and_then(|n| n.checked_add(working));
                Answer::of(total, "too_many_running")
            }
        };
        let mut queued: u32 = 0;
        let mut pending_unknown = None;
        for &(id, row) in &begun {
            let (db, _) = paths(&self.home, id);
            if !db_safe(&db) {
                pending_unknown = Some("unsafe_steps");
                break;
            }
            let waits = match queued_steps_of(&self.home, id, row, booted) {
                Ok(n) => n,
                Err(reason) => {
                    pending_unknown = Some(reason);
                    break;
                }
            };
            if waits > 0 {
                match self.is_open(id, &by_id, &mut locks) {
                    Some(true) => match queued.checked_add(waits) {
                        Some(next) => queued = next,
                        None => {
                            pending_unknown = Some("too_many_queued");
                            break;
                        }
                    },
                    Some(false) => {}
                    None => {
                        pending_unknown = Some("lock_unknown");
                        break;
                    }
                }
            }
        }
        let pending = match pending_unknown {
            Some(reason) => Answer::of(None, reason),
            None => Answer::Known(queued),
        };
        Ok(Activity { running, pending })
    }
}
