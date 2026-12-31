//! A second look at one stop.
use super::words::{event, pool, unsaid};
use super::{Desktop, Need, notes::Noted, stop};
use crate::data::git::workspace_head_digest;
use crate::data::steps::Steps;
use crate::data::summaries::Summary;
use crate::data::transcript;
use app_antigravity::cli::Loaded;
use app_antigravity::delivery::Transcript;
use app_antigravity::listing::{Row, is_counted_elsewhere, projection_agrees};
use app_antigravity::readiness::desktop_loaded;
use app_antigravity::relay::document::Identity;
use app_antigravity::steps::{LatestError, is_idle_status};
use app_antigravity::task::{HEAD_UNREADABLE, task_print, workspace_path};
use app_contract::error::{Answer, Read};
use app_contract::evidence::{Check, Later, Ownership, TaskFacts, View};
use app_contract::ids::{HistoryId, TaskPrint};
use app_contract::traits::CheckRequest;

const ERROR: u64 = 17;
const ANSWER: u64 = 15;

impl Desktop<'_> {
    pub(super) fn checked(&self, request: &CheckRequest) -> Read<Check> {
        self.here(request.conversation.scope())?;
        // Before the first read: nothing in the answer is older than this.
        let observed_at = self.now()?;
        let id = request.conversation.id();
        let before = self.relay_run();
        let picture = self.look(&self.summaries()?, id, Need::Everything);
        let summary = picture.summary.as_ref().map(Option::as_ref);
        let steps = picture.steps.as_ref().map(Option::as_ref);
        let text = picture.transcript.as_ref().map(Option::as_ref);
        let newest = stop::newest(id, &picture, observed_at);
        if let Some(notes) = self.notes {
            notes.keep(Noted::of(id, newest.as_ref(), observed_at));
        }
        let standing = newest.and_then(|judged| judged.verdict.ok());

        let owner =
            if let (Ok(None), Ok(None), Ok(None), true) = (summary, steps, text, picture.settled) {
                Answer::Known(Ownership::Gone)
            } else {
                let there = transcript::is_present(&self.home, id);
                let row = summary.ok().flatten().and_then(|one| one.row.as_deref());
                if row.is_some_and(|row| is_counted_elsewhere(row, self.cli_engine, there)) {
                    Answer::Known(Ownership::Elsewhere)
                } else {
                    self.owner(before, summary.ok().flatten())
                }
            };
        let current = match steps {
            Err(fault) => unsaid(*fault),
            Ok(None) => Answer::of(None, "no_history_here"),
            Ok(Some(steps)) => Answer::of(
                steps.latest_turn().and_then(|step| event(id, step)),
                "no_newest_turn",
            ),
        };
        let running = match summary {
            Err(fault) => unsaid(*fault),
            Ok(None) => Answer::of(None, "not_listed"),
            Ok(Some(summary)) => running(summary),
        };
        let cut_off = match summary {
            Err(fault) => unsaid(*fault),
            Ok(Some(summary)) => app_continues(summary),
            Ok(None) => Answer::of(None, "not_listed"),
        };
        let parsed = match text {
            Err(fault) => unsaid(*fault),
            Ok(None) => Answer::of(None, "no_transcript"),
            Ok(Some(text)) => Answer::Known(&text.parsed),
        };
        Ok(Check {
            conversation: request.conversation.clone(),
            stop: request.stop.clone(),
            instance: Answer::of(None, "not_in_its_files"),
            history: Answer::Known(HistoryId::of(id)),
            account: Answer::of(None, "not_in_its_files"),
            pool: match (steps, standing) {
                // They may hold a stop on another model than the last answer's.
                (Err(fault), _) => unsaid(*fault),
                (Ok(Some(steps)), _) if steps.ends_unreadable() => {
                    Answer::of(None, "error_not_readable")
                }
                // A person's message names no model, so the stop's own is the one it was sent to. An error that does not say
                // whose quota is used up opens none (`pools.pool_ready`: "unknown_blocked_pool").
                (_, Some(stop))
                    if event(id, stop.step_index).as_ref() == Some(&request.stop.event) =>
                {
                    let told = &stop.classified;
                    if told.blocked_pool == told.conversation_pool {
                        pool(told.blocked_pool)
                    } else {
                        Answer::of(None, "stopped_pool_not_known")
                    }
                }
                _ => parsed.as_ref().and_then(|one| pool(one.conversation_pool)),
            },
            current,
            owner,
            running,
            later: match steps {
                Err(fault) => unsaid(*fault),
                Ok(None) => Answer::of(None, "no_history_here"),
                Ok(Some(steps)) => {
                    let row = summary.ok().flatten();
                    let after = request.stop.index.get();
                    later(steps, parsed, row, after, picture.settled)
                }
            },
            app_continues: cut_off,
            task: TaskFacts {
                print: match (summary, text) {
                    (Err(fault), _) | (_, Err(fault)) => unsaid(*fault),
                    (Ok(None), _) => Answer::of(None, "not_listed"),
                    (Ok(Some(one)), _) if one.row.is_none() => Answer::of(None, "damaged_row"),
                    (_, Ok(None)) => Answer::of(None, "no_transcript"),
                    (Ok(Some(one)), Ok(Some(text))) => {
                        let row = one.row.as_deref();
                        if !text.parsed.complete {
                            Answer::of(None, "transcript_incomplete")
                        } else if row.is_some_and(Row::is_subagent) {
                            Answer::of(None, "subagent_conversation")
                        } else {
                            let head = workspace_path(row)
                                .map(|ws| workspace_head_digest(&ws))
                                .unwrap_or_else(|| HEAD_UNREADABLE.to_owned());
                            let digest = task_print(row, Some(&text.parsed), &head);
                            Answer::of(
                                digest.as_deref().and_then(TaskPrint::read),
                                "task_unreadable",
                            )
                        }
                    }
                },
                context_tokens: parsed
                    .and_then(|one| Answer::of(one.token_total, "no_token_counts")),
            },
            view: View::Newest,
            observed_at,
        })
    }

    /// Who has it, by the relay's run before and after the conversation was read (`desktop_loaded`).
    fn owner(&self, before: Option<Identity>, summary: Option<&Summary>) -> Answer<Ownership> {
        let Some(relay) = self.relay_status() else {
            let other = self.only_looks.then_some(Ownership::Elsewhere);
            return Answer::of(other, "no_relay_folder");
        };
        let idle = summary.map(Summary::is_idle);
        match desktop_loaded(&relay, before, idle, relay.identity(), Some(false)) {
            Loaded::Loaded => Answer::Known(Ownership::Exact),
            Loaded::NotLoaded => Answer::Known(Ownership::Closed),
            _ => Answer::of(None, "owner_not_known"),
        }
    }
}

/// Inspection needs the check's answer without fingerprinting an external workspace.
pub fn app_continues(summary: &Summary) -> Answer<bool> {
    match summary.row.as_ref() {
        None => Answer::of(None, "not_listed"),
        Some(row) if row.summary.summary_unreadable => Answer::of(None, "summary_unreadable"),
        Some(row) if row.killed == Some(true) || row.summary.cut_off => Answer::Known(true),
        Some(row) => Answer::of(row.killed, "no_flag"),
    }
}

/// Whether anything runs in it. No is only what the part calls fully idle; yes is only what one of its columns says.
fn running(summary: &Summary) -> Answer<bool> {
    if summary.is_idle() {
        return Answer::Known(false);
    }
    let Some(row) = &summary.row else {
        return Answer::of(None, "damaged_row");
    };
    let facts = &row.summary;
    let some = |value: Option<u64>| value.is_some_and(|number| number != 0);
    let runs = is_idle_status(&row.status) == Some(false)
        || row.not_fully_idle == Some(true)
        || some(facts.summary_not_fully_idle)
        || some(facts.background_task_count);
    // A subagent's conversation is never called idle by the part: its work is its parent's.
    Answer::of(runs.then_some(true), "state_not_known")
}

/// What came after the step `after`. Something that was seen is there, in whatever state the files were. That nothing came
/// takes all three of them, whole, of one moment and telling the same.
fn later(
    steps: &Steps,
    parsed: Answer<&Transcript>,
    summary: Option<&Summary>,
    after: i64,
    settled: bool,
) -> Answer<Later> {
    if steps.latest == LatestError::Unknown {
        return Answer::of(None, "steps_have_no_order");
    }
    let at = |step: u64| i64::try_from(step);
    let mut same = steps.all.iter().filter(|step| at(step.index) == Ok(after));
    let stands = same.any(|step| step.step_type == ERROR);
    if !stands {
        // Its place holds something else, or nothing: the history was taken back to before it.
        return if settled {
            Answer::Known(Later::Other)
        } else {
            Answer::of(None, "changed_while_read")
        };
    }
    let behind = |step: Option<u64>| step.is_some_and(|step| at(step).is_ok_and(|at| at > after));
    let users = steps.users_after(after);
    if let Answer::Known(parsed) = &parsed {
        let mut later = parsed
            .users
            .iter()
            .filter(|user| behind(user.step_index))
            .peekable();
        if later.peek().is_some() {
            let complete = later.clone().all(|user| user.content_complete);
            let ours = later.any(|user| !user.markers.is_empty());
            return if ours {
                Answer::Known(Later::Ours)
            } else if parsed.complete && complete {
                Answer::Known(Later::Other)
            } else {
                Answer::of(None, "transcript_incomplete")
            };
        }
    }
    if !users.is_empty() {
        // Somebody wrote, and the transcript does not show yet who.
        return Answer::of(None, "transcript_behind");
    }
    let went_on = steps.all.iter().any(|step| {
        matches!(step.step_type, ANSWER | ERROR) && at(step.index).is_ok_and(|at| at > after)
    });
    let told = parsed.holds(|one| one.turns.iter().any(|turn| behind(turn.step_index)));
    if went_on || told {
        return Answer::Known(Later::Native);
    }
    parsed.and_then(|parsed| {
        if !settled {
            Answer::of(None, "changed_while_read")
        } else if !parsed.complete {
            Answer::of(None, "transcript_incomplete")
        } else if !projection_agrees(summary.and_then(|one| one.row.as_deref()), Some(parsed)) {
            Answer::of(None, "projection_stale")
        } else {
            Answer::Known(Later::Nothing)
        }
    })
}
