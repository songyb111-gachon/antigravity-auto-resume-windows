//! Desktop rescan and reconcile rules (`rescan.py`, `control/actions.py`, `store/actions.py`).
//!
//! Pure: reads no file, process, store or clock. Reuses `delivery`, `steps`, `step_id` and `digest`.

use crate::{
    delivery::{self, Transcript},
    digest::is_digest,
    step_id,
    steps::Step,
};
use std::collections::BTreeSet;

/// Native step type for a user input in the steps database.
pub const STEP_TYPE_USER_INPUT: u64 = 14;
/// Native step type for an error stop in the steps database.
pub const STEP_TYPE_ERROR: u64 = 17;
/// Same upper bound as `steps::latest_error` so a damaged database cannot exhaust memory.
const MAX_STEPS: usize = 1_000_000;
/// Stored states eligible for rescan (`domain/states.py` `WAITING`).
pub const WAITING_STATES: [&str; 7] = [
    "waiting_reset",
    "waiting_poll",
    "waiting_for_app",
    "waiting_for_loaded_thread",
    "waiting_for_usage",
    "waiting_retry",
    "waiting_backoff",
];

/// Why a rescan leaves a waiting Desktop recovery unresolved (`desktop.rescan.reason.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    DuplicateMarker,
    HomeUnknown,
    LaterUserUnproven,
    LatestTurnChanged,
    MessageNotProjected,
    OutOfTime,
    ProjectionStale,
    StopStepMissing,
    TooLarge,
    TranscriptMissing,
    Unreadable,
}

impl Reason {
    /// Every Desktop rescan unresolved reason, in `locales/en.json` order.
    pub const ALL: [Reason; 11] = [
        Reason::DuplicateMarker,
        Reason::HomeUnknown,
        Reason::LaterUserUnproven,
        Reason::LatestTurnChanged,
        Reason::MessageNotProjected,
        Reason::OutOfTime,
        Reason::ProjectionStale,
        Reason::StopStepMissing,
        Reason::TooLarge,
        Reason::TranscriptMissing,
        Reason::Unreadable,
    ];

    /// Reference reason word written in the bridge reply and event journal.
    pub const fn as_str(self) -> &'static str {
        match self {
            Reason::DuplicateMarker => "duplicate_marker",
            Reason::HomeUnknown => "home_unknown",
            Reason::LaterUserUnproven => "later_user_unproven",
            Reason::LatestTurnChanged => "latest_turn_changed",
            Reason::MessageNotProjected => "message_not_projected",
            Reason::OutOfTime => "out_of_time",
            Reason::ProjectionStale => "projection_stale",
            Reason::StopStepMissing => "stop_step_missing",
            Reason::TooLarge => "too_large",
            Reason::TranscriptMissing => "transcript_missing",
            Reason::Unreadable => "unreadable",
        }
    }

    /// Localization key in `locales/en.json`.
    pub const fn text_key(self) -> &'static str {
        match self {
            Reason::DuplicateMarker => "desktop.rescan.reason.duplicate_marker",
            Reason::HomeUnknown => "desktop.rescan.reason.home_unknown",
            Reason::LaterUserUnproven => "desktop.rescan.reason.later_user_unproven",
            Reason::LatestTurnChanged => "desktop.rescan.reason.latest_turn_changed",
            Reason::MessageNotProjected => "desktop.rescan.reason.message_not_projected",
            Reason::OutOfTime => "desktop.rescan.reason.out_of_time",
            Reason::ProjectionStale => "desktop.rescan.reason.projection_stale",
            Reason::StopStepMissing => "desktop.rescan.reason.stop_step_missing",
            Reason::TooLarge => "desktop.rescan.reason.too_large",
            Reason::TranscriptMissing => "desktop.rescan.reason.transcript_missing",
            Reason::Unreadable => "desktop.rescan.reason.unreadable",
        }
    }
}

/// Proof that a waiting recovery is over (`rescan.py`, `store/actions.py` `rescan_apply`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Retired {
    /// This record's own delivery marker appeared in exactly one later complete user input.
    MarkerInTranscript,
    /// A person's completed explicit user input with no product marker appeared after the anchor.
    LaterTurnExists,
}

impl Retired {
    /// Reference reason word (`delivery.CONFIRMED` / `rescan.LATER_TURN`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Retired::MarkerInTranscript => "marker_in_transcript",
            Retired::LaterTurnExists => "later_turn_exists",
        }
    }

    /// Terminal stored state written by `store/actions.py` `rescan_apply`.
    pub const fn target_state(self) -> &'static str {
        match self {
            Retired::MarkerInTranscript => "superseded",
            Retired::LaterTurnExists => "superseded_by_user",
        }
    }
}

/// What a rescan may say of one waiting recovery (`rescan.judge`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Decision {
    Retired(Retired),
    Rechecked,
    Unresolved(Reason),
}

impl Decision {
    /// Outcome word (`store/actions.py` `RETIRED`, `RECHECKED`, `UNRESOLVED`).
    pub const fn outcome_str(self) -> &'static str {
        match self {
            Decision::Retired(_) => "retired",
            Decision::Rechecked => "rechecked",
            Decision::Unresolved(_) => "unresolved",
        }
    }

    /// Reason word, or `None` when rechecked.
    pub const fn reason_str(self) -> Option<&'static str> {
        match self {
            Decision::Retired(why) => Some(why.as_str()),
            Decision::Rechecked => None,
            Decision::Unresolved(why) => Some(why.as_str()),
        }
    }
}

/// Result of reading the conversation's steps database (`source.conversation_steps`).
#[derive(Debug, Clone, Copy)]
pub enum StepsRead<'a> {
    Read(&'a [Step]),
    Unreadable,
}

/// Result of reading the conversation's full transcript (`source.read_conversation`).
#[derive(Debug, Clone, Copy)]
pub enum TranscriptRead<'a> {
    Read(&'a Transcript),
    Missing,
    TooLarge,
    Unreadable,
}

/// Stored identity and marker facts of the waiting recovery being rescanned.
#[derive(Debug, Clone, Copy)]
pub struct Record<'a> {
    pub interruption_id: Option<&'a str>,
    pub conversation: Option<&'a str>,
    pub turn_id: Option<&'a str>,
    pub anchor_step: Option<i64>,
    /// Any markers stored directly on the record (e.g. `row["marker"]`).
    pub markers: &'a [&'a str],
}

/// All facts `judge` needs for one waiting Desktop recovery.
#[derive(Debug, Clone, Copy)]
pub struct Evidence<'a> {
    pub record: Record<'a>,
    /// Whether the record's home belongs to the current Desktop folder (`rescan.judge_for`).
    pub home_known: Option<bool>,
    /// Optional monotonic deadline (`rescan.judge`); `None` means no time limit.
    pub deadline: Option<f64>,
    /// Current monotonic clock reading when `deadline` is set.
    pub monotonic: Option<f64>,
    pub steps: StepsRead<'a>,
    pub transcript: TranscriptRead<'a>,
    /// Whether the steps database and transcript stood still together while read (`Picture.settled`).
    pub history_settled: Option<bool>,
    /// Whether the conversation's summary projection stayed caught up (`engine.fresh_throughout`).
    pub fresh_throughout: Option<bool>,
    /// Whether the engine still calls this record the latest valid interruption (`engine.valid_interruption`).
    pub valid_interruption: Option<bool>,
}

/// Valid delivery markers this record may carry (`rescan.proofs([row])` filtered to `delivery::is_marker`).
pub fn record_markers(interruption_id: Option<&str>, extra: &[&str]) -> Vec<String> {
    let mut found = BTreeSet::new();
    if let Some(key) = interruption_id {
        if is_digest(key) {
            if let Some(prefix) = key.get(..16) {
                let short = format!("[antigravity-auto-resume:{prefix}]");
                if delivery::is_marker(&short) {
                    found.insert(short);
                }
            }
        }
        let full = format!("[antigravity-auto-resume:{key}]");
        if delivery::is_marker(&full) {
            found.insert(full);
        }
    }
    for marker in extra {
        if delivery::is_marker(marker) {
            found.insert((*marker).to_owned());
        }
    }
    found.into_iter().collect()
}

/// Decide one waiting Desktop recovery (`rescan.judge` + `rescan._desktop_judge`).
///
/// Nothing is retired without positive proof after the exact anchor stop step; any missing,
/// unreadable, stale or ambiguous fact returns `Decision::Unresolved`.
pub fn judge(evidence: &Evidence<'_>) -> Decision {
    if evidence.home_known != Some(true) {
        return Decision::Unresolved(Reason::HomeUnknown);
    }
    if let Some(deadline) = evidence.deadline {
        let Some(now) = evidence.monotonic else {
            return Decision::Unresolved(Reason::OutOfTime);
        };
        if !deadline.is_finite() || !now.is_finite() || now > deadline {
            return Decision::Unresolved(Reason::OutOfTime);
        }
    }
    let Some(conversation) = evidence
        .record
        .conversation
        .filter(|id| step_id::is_uuid(id))
    else {
        return Decision::Unresolved(Reason::StopStepMissing);
    };
    let Some(anchor) = evidence
        .record
        .anchor_step
        .and_then(|step| u64::try_from(step).ok())
    else {
        return Decision::Unresolved(Reason::StopStepMissing);
    };
    let Some(expected_turn_id) = step_id::step_turn_id(conversation, anchor) else {
        return Decision::Unresolved(Reason::StopStepMissing);
    };
    if evidence.record.turn_id != Some(expected_turn_id.as_str()) {
        return Decision::Unresolved(Reason::StopStepMissing);
    }

    let StepsRead::Read(steps) = evidence.steps else {
        return Decision::Unresolved(Reason::Unreadable);
    };
    if steps.len() > MAX_STEPS {
        return Decision::Unresolved(Reason::Unreadable);
    }
    // Duplicate indices leave step chronology ambiguous, matching `steps::latest_error`.
    let mut seen_steps = BTreeSet::new();
    if !steps.iter().all(|step| seen_steps.insert(step.index)) {
        return Decision::Unresolved(Reason::Unreadable);
    }
    if !steps
        .iter()
        .any(|step| step.index == anchor && step.step_type == STEP_TYPE_ERROR)
    {
        return Decision::Unresolved(Reason::StopStepMissing);
    }

    let parsed = match evidence.transcript {
        TranscriptRead::Read(parsed) => parsed,
        TranscriptRead::Missing => return Decision::Unresolved(Reason::TranscriptMissing),
        TranscriptRead::TooLarge => return Decision::Unresolved(Reason::TooLarge),
        TranscriptRead::Unreadable => return Decision::Unresolved(Reason::Unreadable),
    };

    // A torn cross-file read cannot prove retirement or currentness.
    if evidence.history_settled != Some(true) {
        return Decision::Unresolved(Reason::ProjectionStale);
    }

    let mut has_newer_step = false;
    let mut inputs = BTreeSet::new();
    for step in steps {
        if step.index > anchor {
            has_newer_step = true;
            if step.step_type == STEP_TYPE_USER_INPUT {
                inputs.insert(step.index);
            }
        }
    }
    let Ok(anchor_i64) = i64::try_from(anchor) else {
        return Decision::Unresolved(Reason::StopStepMissing);
    };
    let Some(users) = delivery::user_input_after(parsed, anchor_i64) else {
        if !inputs.is_empty() {
            return Decision::Unresolved(Reason::MessageNotProjected);
        }
        if has_newer_step || parsed.last_step_index.is_some_and(|last| last > anchor) {
            return Decision::Unresolved(Reason::LaterUserUnproven);
        }
        return Decision::Unresolved(Reason::ProjectionStale);
    };

    if inputs.len() != users.len()
        || !inputs.iter().eq(users.keys())
        || users.values().any(Option::is_none)
    {
        return Decision::Unresolved(Reason::MessageNotProjected);
    }

    if !inputs.is_empty() {
        let ours: BTreeSet<String> =
            record_markers(evidence.record.interruption_id, evidence.record.markers)
                .into_iter()
                .collect();
        let mut marker_matches = 0usize;
        for user in users.values().flatten() {
            if user.source.as_deref() == Some("USER_EXPLICIT")
                && user.markers.iter().any(|marker| ours.contains(marker))
            {
                marker_matches = marker_matches.saturating_add(1);
            }
        }
        if marker_matches == 1 {
            return Decision::Retired(Retired::MarkerInTranscript);
        }
        if marker_matches > 1 {
            return Decision::Unresolved(Reason::DuplicateMarker);
        }
        for user in users.values().flatten() {
            if user.source.as_deref() == Some("USER_EXPLICIT")
                && user.status.as_deref() == Some("DONE")
                && user.markers.is_empty()
            {
                return Decision::Retired(Retired::LaterTurnExists);
            }
        }
        return Decision::Unresolved(Reason::LaterUserUnproven);
    }

    if has_newer_step || parsed.last_step_index.is_some_and(|last| last > anchor) {
        return Decision::Unresolved(Reason::LaterUserUnproven);
    }
    if evidence.fresh_throughout != Some(true) {
        return Decision::Unresolved(Reason::ProjectionStale);
    }
    match evidence.valid_interruption {
        Some(true) => Decision::Rechecked,
        Some(false) => Decision::Unresolved(Reason::LatestTurnChanged),
        None => Decision::Unresolved(Reason::Unreadable),
    }
}

/// One stored record considered by `control/actions.py` `rescan_pending`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaitingRow<'a> {
    pub interruption_id: &'a str,
    pub conversation: &'a str,
    pub state: &'a str,
    pub detected_at: f64,
    pub cancel_requested: bool,
    pub submitted: bool,
    pub queued: bool,
}

/// Whether `state` is one of `domain/states.py` `WAITING`.
pub fn is_waiting_state(state: &str) -> bool {
    WAITING_STATES.contains(&state)
}

/// Whether `rescan_pending` includes `row`: waiting, uncancelled, unsent and unqueued.
pub fn is_rescan_eligible(row: &WaitingRow<'_>) -> bool {
    is_waiting_state(row.state) && !row.cancel_requested && !row.submitted && !row.queued
}

/// Order in which `control/actions.py` `rescan_pending` judges eligible waiting records
/// (`store/records.py` `all_records`: `ORDER BY detected_at, interruption_id`).
///
/// Several records of one conversation are judged independently in this order: retiring one
/// record writes only `WHERE interruption_id=?` (`store/actions.py` `rescan_apply`) and never
/// retires, cancels or skips any sibling record of the same conversation.
pub fn scan_order<'a>(rows: &[WaitingRow<'a>]) -> Vec<&'a str> {
    let mut eligible: Vec<&WaitingRow<'a>> =
        rows.iter().filter(|row| is_rescan_eligible(row)).collect();
    eligible.sort_by(|a, b| {
        a.detected_at
            .total_cmp(&b.detected_at)
            .then_with(|| a.interruption_id.cmp(b.interruption_id))
    });
    eligible
        .into_iter()
        .map(|row| row.interruption_id)
        .collect()
}
