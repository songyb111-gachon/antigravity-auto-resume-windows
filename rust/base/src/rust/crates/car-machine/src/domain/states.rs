//! Recovery states and transitions, checked against the generated vocabulary.

use crate::json::Value;
use crate::pyval::{self, Num, Py, compare, get, is, minus, truthy};
use crate::vocab_gen::domain_vocabulary::FailureCategory;

/// The 27 states a record may be stored in, typed (the generated `domain_vocabulary::RecordState`: `as_str`, `parse`,
/// `ALL`). Seat R1 adds the groups and the moves as `const fn` matches the compiler checks for every state; their
/// words cannot drift from the tag's, because `tests` holds each one to the generated `domain_states` tables.
pub use crate::vocab_gen::domain_vocabulary::RecordState;

/// A switch already released can still hold a submission. Older readers
/// only consult the current switches, so handover needs the same answer.
pub fn held_stop(state: Option<RecordState>, reason: Option<&str>) -> Option<&str> {
    match (state, reason) {
        (_, Some(reason @ ("paused" | "observe_only")))
        | (
            Some(RecordState::SubmissionUnknown),
            Some(reason @ ("paused_unknown" | "observe_only_unknown" | "projection_stale")),
        ) => Some(reason),
        _ => None,
    }
}

impl RecordState {
    /// `WAITING`.
    pub const fn is_waiting(self) -> bool {
        use RecordState::*;
        matches!(
            self,
            WaitingBackoff
                | WaitingForApp
                | WaitingForLoadedThread
                | WaitingForUsage
                | WaitingPoll
                | WaitingReset
                | WaitingRetry
        )
    }

    /// `CLAIMED`.
    pub const fn is_claimed(self) -> bool {
        matches!(self, RecordState::Submitting)
    }

    /// `IN_FLIGHT`.
    pub const fn is_in_flight(self) -> bool {
        matches!(
            self,
            RecordState::Queued | RecordState::WithdrawnUnconfirmed
        )
    }

    /// `OBSERVING`.
    pub const fn is_observing(self) -> bool {
        matches!(self, RecordState::TurnCompleted | RecordState::TurnStarted)
    }

    /// `OUTCOMES`.
    pub const fn is_outcome(self) -> bool {
        use RecordState::*;
        matches!(
            self,
            CompletedNoProgress
                | HandedOver
                | OutcomeUnverified
                | Recovered
                | RecoveryTurnFailed
                | StoppedByUser
        )
    }

    /// `EXHAUSTED`.
    pub const fn is_exhausted(self) -> bool {
        matches!(
            self,
            RecordState::NoProgressExhausted | RecordState::RetryBudgetExhausted
        )
    }

    /// `TERMINAL`: the outcomes, the exhausted, and the ends no turn reached.
    pub const fn is_terminal(self) -> bool {
        use RecordState::*;
        self.is_outcome()
            || self.is_exhausted()
            || matches!(
                self,
                Cancelled
                    | Failed
                    | Resumed
                    | SubmissionUnknown
                    | Superseded
                    | SupersededByUser
                    | TerminalFailure
            )
    }

    /// `V2_STATES`: the states schema 2 knew.
    pub const fn is_v2(self) -> bool {
        use RecordState::*;
        self.is_waiting()
            || self.is_exhausted()
            || matches!(
                self,
                Cancelled
                    | Failed
                    | Queued
                    | Resumed
                    | SubmissionUnknown
                    | Submitting
                    | Superseded
                    | SupersededByUser
                    | TerminalFailure
            )
    }

    /// `POSSIBLY_SENT`: every state but the waits.
    pub const fn possibly_sent(self) -> bool {
        !self.is_waiting()
    }

    /// `WATCHED`.
    pub const fn is_watched(self) -> bool {
        use RecordState::*;
        matches!(
            self,
            Queued | SubmissionUnknown | Submitting | WithdrawnUnconfirmed
        )
    }

    /// `PLAIN_MOVES[self]` holds `to`: the moves `Store.update` may make from this state (a state with no entry
    /// moves nowhere). A match over every state, so a new state cannot be left out.
    pub const fn may_move_to(self, to: RecordState) -> bool {
        use RecordState::*;
        match self {
            Queued | SubmissionUnknown => matches!(
                to,
                HandedOver | Queued | SubmissionUnknown | TurnStarted | WithdrawnUnconfirmed
            ),
            Submitting => matches!(
                to,
                Failed
                    | HandedOver
                    | Queued
                    | SubmissionUnknown
                    | Submitting
                    | TurnStarted
                    | WaitingRetry
                    | WithdrawnUnconfirmed
            ),
            TurnCompleted => to.is_outcome() || matches!(to, TurnCompleted),
            TurnStarted => matches!(
                to,
                HandedOver | OutcomeUnverified | StoppedByUser | TurnCompleted | TurnStarted
            ),
            WaitingBackoff
            | WaitingForApp
            | WaitingForLoadedThread
            | WaitingForUsage
            | WaitingPoll
            | WaitingReset
            | WaitingRetry => {
                to.is_waiting()
                    || to.is_exhausted()
                    || matches!(to, Superseded | SupersededByUser | TerminalFailure)
            }
            WithdrawnUnconfirmed => matches!(
                to,
                Cancelled
                    | Failed
                    | SubmissionUnknown
                    | Superseded
                    | SupersededByUser
                    | TurnStarted
                    | WithdrawnUnconfirmed
            ),
            Recovered | CompletedNoProgress | HandedOver | RecoveryTurnFailed | StoppedByUser
            | OutcomeUnverified | RetryBudgetExhausted | NoProgressExhausted | Resumed
            | Cancelled | Superseded | SupersededByUser | Failed | TerminalFailure => false,
        }
    }

    /// `may_be_queued(state, queue_id)` for a typed state: claimed, queued, taken back without proof, or an uncertain
    /// submission that still owns a queue row.
    pub const fn may_be_queued(self, owns_queue_row: bool) -> bool {
        self.is_claimed()
            || self.is_in_flight()
            || (matches!(self, RecordState::SubmissionUnknown) && owns_queue_row)
    }
}

/// A record may stay in place or follow a listed transition.
pub const fn plain_move(old: RecordState, new: RecordState) -> bool {
    old as u8 == new as u8 || old.may_move_to(new)
}

/// A Windows start this many seconds after a turn was seen starting ended it.
pub const BOOT_MARGIN: f64 = 5.0;

/// Each caller's window of a plausible time, in seconds since 1970 (low, high). They do not agree, and that is
/// kept as it is.
pub const EPOCH_STORE: (i64, i64) = (0, 253_402_300_799);
pub const EPOCH_CODEX: (i64, i64) = (946_684_800, 4_102_444_800);
pub const EPOCH_USAGE: (i64, i64) = (1, 4_102_444_800);

/// The state a value names: an unhashable value raises (`state in frozenset`), any other value that is not one of the
/// 27 words is no state.
fn state_of(state: &Value) -> Py<Option<RecordState>> {
    pyval::hashable(state)?;
    Ok(pyval::text(state).and_then(RecordState::parse))
}

/// `may_be_queued(state, queue_id)`: claimed, queued, taken back without proof, or an uncertain submission that
/// still owns a queue row. The shim of [`RecordState::may_be_queued`].
pub fn may_be_queued(state: &Value, queue_id: &Value) -> Py<bool> {
    let owns_queue_row = !matches!(queue_id, Value::Null);
    Ok(state_of(state)?.is_some_and(|state| state.may_be_queued(owns_queue_row)))
}

/// `still_followed(row, now, window)`: whether an uncertain submission is still followed at `now`.
pub fn still_followed(row: &Value, now: &Value, window: &Value) -> Py<bool> {
    if !is(get(row, "state")?, "submission_unknown") {
        return Ok(false);
    }
    if !matches!(get(row, "queue_id")?, Value::Null) {
        return Ok(true);
    }
    let submitted = get(row, "submitted_at")?;
    let detected = get(row, "detected_at")?;
    let sent = if truthy(submitted) {
        submitted
    } else if truthy(detected) {
        detected
    } else {
        now
    };
    let elapsed = minus(now, sent)?;
    let limit = Num::of(window).ok_or("TypeError")?.as_f64();
    Ok(elapsed <= limit)
}

/// `epoch(value, low, high, integer=, exact=, finite=)`: whether `value` is a plausible time. A boolean is never a
/// time; `finite` asks `math.isfinite` first, which raises OverflowError for an int too large to be a float.
pub fn epoch(value: &Value, low: i64, high: i64, integer: bool, finite: bool) -> Py<bool> {
    if !matches!(value, Value::Int(_) | Value::Float(_)) {
        return Ok(false);
    }
    if integer && !matches!(value, Value::Int(_)) {
        return Ok(false);
    }
    if finite && !pyval::is_finite(value)? {
        return Ok(false);
    }
    let number = Num::of(value).ok_or("TypeError")?;
    let inside = compare(Num::Whole(low as i128), number).is_some_and(|order| order.is_le())
        && compare(number, Num::Whole(high as i128)).is_some_and(|order| order.is_le());
    Ok(inside)
}

/// `waiting_state(record, now)`: the wait a record goes back to when it returns to waiting at `now`.
pub fn waiting_state(record: &Value, now: &Value) -> Py<&'static str> {
    if is(
        get(record, "category")?,
        FailureCategory::UsageLimit.as_str(),
    ) {
        let reset = get(record, "reset_at")?;
        let ahead = !matches!(reset, Value::Null) && pyval::greater(reset, now)?;
        return Ok(if ahead {
            "waiting_reset"
        } else {
            "waiting_poll"
        });
    }
    Ok("waiting_backoff")
}

/// `ended_by_boot(started, booted)`: whether Windows started after a turn began, by more than `BOOT_MARGIN`.
pub fn ended_by_boot(started: &Value, booted: &Value) -> Py<bool> {
    let (low, high) = EPOCH_STORE;
    if !epoch(started, low, high, false, true)? || !epoch(booted, low, high, false, true)? {
        return Ok(false);
    }
    let started = Num::of(started).ok_or("TypeError")?.as_f64();
    let booted = Num::of(booted).ok_or("TypeError")?.as_f64();
    Ok(booted > started + BOOT_MARGIN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::from_str;
    use crate::vocab_gen::domain_states as table;

    fn move_values(old: &Value, new: &Value) -> Py<bool> {
        if pyval::eq(old, new) {
            return Ok(true);
        }
        Ok(match (state_of(old)?, state_of(new)?) {
            (Some(from), Some(to)) => plain_move(from, to),
            _ => false,
        })
    }

    fn v(text: &str) -> Value {
        from_str(text).unwrap()
    }

    #[test]
    fn moves_and_queues() {
        assert!(move_values(&v("\"queued\""), &v("\"turn_started\"")).unwrap());
        assert!(!move_values(&v("\"failed\""), &v("\"queued\"")).unwrap());
        assert!(may_be_queued(&v("\"submitting\""), &Value::Null).unwrap());
        assert!(!may_be_queued(&v("\"submission_unknown\""), &Value::Null).unwrap());
        assert!(may_be_queued(&v("[]"), &Value::Null).is_err());
    }

    fn members(group: &[&str]) -> Vec<RecordState> {
        let mut found: Vec<RecordState> = group
            .iter()
            .map(|word| RecordState::parse(word).expect("a state word"))
            .collect();
        found.sort();
        found
    }

    fn having(test: fn(RecordState) -> bool) -> Vec<RecordState> {
        let mut found: Vec<RecordState> = RecordState::ALL
            .iter()
            .copied()
            .filter(|each| test(*each))
            .collect();
        found.sort();
        found
    }

    #[test]
    fn the_typed_groups_are_the_tags_tables() {
        assert_eq!(members(table::STATES), having(|_| true));
        assert_eq!(members(table::WAITING), having(RecordState::is_waiting));
        assert_eq!(members(table::CLAIMED), having(RecordState::is_claimed));
        assert_eq!(members(table::IN_FLIGHT), having(RecordState::is_in_flight));
        assert_eq!(members(table::OBSERVING), having(RecordState::is_observing));
        assert_eq!(members(table::OUTCOMES), having(RecordState::is_outcome));
        assert_eq!(members(table::EXHAUSTED), having(RecordState::is_exhausted));
        assert_eq!(members(table::TERMINAL), having(RecordState::is_terminal));
        assert_eq!(members(table::V2_STATES), having(RecordState::is_v2));
        assert_eq!(
            members(table::POSSIBLY_SENT),
            having(RecordState::possibly_sent)
        );
        assert_eq!(members(table::WATCHED), having(RecordState::is_watched));
    }

    #[test]
    fn every_typed_move_is_the_tags_and_the_value_shims() {
        let mut allowed = 0;
        for old in RecordState::ALL {
            let listed = table::PLAIN_MOVES.get(old.as_str());
            for new in RecordState::ALL {
                let in_table = listed.is_some_and(|moves| {
                    moves
                        .items()
                        .iter()
                        .any(|each| each.as_str() == Some(new.as_str()))
                });
                assert_eq!(old.may_move_to(*new), in_table, "{old:?} -> {new:?}");
                let shim = move_values(&Value::lit(old.as_str()), &Value::lit(new.as_str()));
                assert_eq!(shim, Ok(plain_move(*old, *new)), "{old:?} -> {new:?}");
                allowed += usize::from(plain_move(*old, *new));
                for queue_id in [Value::Null, Value::lit("q")] {
                    assert_eq!(
                        may_be_queued(&Value::lit(old.as_str()), &queue_id),
                        Ok(old.may_be_queued(!matches!(queue_id, Value::Null))),
                        "{old:?}"
                    );
                }
            }
        }
        // 27 stays, and the moves the table lists between two different states.
        assert_eq!(allowed, 27 + 2 * 4 + 7 + 6 + 4 + 7 * 11 + 6);
        assert_eq!(move_values(&v("\"nope\""), &v("\"queued\"")), Ok(false));
        assert_eq!(move_values(&v("\"queued\""), &v("\"nope\"")), Ok(false));
        assert_eq!(move_values(&v(r#""nope""#), &v(r#""nope""#)), Ok(true));
        assert_eq!(move_values(&v("[1]"), &v("[1]")), Ok(true));
        // An unhashable value raises what hashing it raises.
        let unhashable = pyval::hashable(&v("[1]")).map(|()| false);
        assert!(unhashable.is_err());
        assert_eq!(move_values(&v(r#""nope""#), &v(r#""nope""#)), Ok(true));
        assert_eq!(move_values(&v("[1]"), &v("\"queued\"")), unhashable);
        assert_eq!(move_values(&v("1"), &v("\"queued\"")), Ok(false));
        assert_eq!(may_be_queued(&v("{}"), &Value::Null), unhashable);
        assert_eq!(may_be_queued(&v("7"), &Value::Null), Ok(false));
    }

    #[test]
    fn epochs() {
        let (low, high) = EPOCH_CODEX;
        assert!(epoch(&v("1700000000"), low, high, false, true).unwrap());
        assert!(!epoch(&v("true"), low, high, false, true).unwrap());
        assert!(epoch(&v("1e999"), low, high, false, true).is_ok());
        let huge = "9".repeat(400);
        assert_eq!(
            epoch(&v(&huge), low, high, false, true),
            Err("OverflowError")
        );
        assert_eq!(epoch(&v(&huge), low, high, false, false), Ok(false));
    }
}
