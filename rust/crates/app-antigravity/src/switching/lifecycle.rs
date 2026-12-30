//! Lifecycle transitions and answer verification for recorded pool switches
//! (`PoolSwitch.moved`, `_verify_answer`, `tick`).
use crate::text;

/// Lifecycle state of one row in the switch ledger (`pool_switches`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowState {
    Submitting,
    Cancelled,
    Sent,
    Verified,
    Mismatched,
}
impl RowState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Submitting => "submitting",
            Self::Cancelled => "cancelled",
            Self::Sent => "sent",
            Self::Verified => "verified",
            Self::Mismatched => "mismatched",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Cancelled | Self::Verified | Self::Mismatched)
    }

    /// Where the continuation of a wrap-up takes its switch (`PoolSwitch._wrapped`): the new row state, and the record state
    /// to [`verify`] the answer under, by the short marker of the row's interruption. Neither while it waits, or while
    /// how it ended is unknown. A continuation that is not there is the caller's: nothing changes.
    pub fn wrapped(
        self,
        finished: bool,
        reason: Option<&str>,
        launching: bool,
    ) -> (Option<Self>, Option<&'static str>) {
        match reason.filter(|_| finished) {
            None if !finished => (self.launched(launching), None),
            Some("unknown") => (self.launched(launching), None),
            Some("delivered") => (None, Some("turn_started")),
            _ => (Some(Self::Cancelled), None),
        }
    }
    fn launched(self, launching: bool) -> Option<Self> {
        (launching && self == Self::Submitting).then_some(Self::Sent)
    }
}

/// Current state of an interruption's switch entry before a record state transition (`PoolSwitch.moved`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchRow<'a> {
    None,
    Pending { to_model: &'a str },
    Recorded(RowState),
}

/// Whether `record_state` is one of core's waiting states (`domain.states.WAITING`).
pub fn is_waiting_state(record_state: &str) -> bool {
    matches!(
        record_state,
        "waiting_reset"
            | "waiting_poll"
            | "waiting_for_app"
            | "waiting_for_loaded_thread"
            | "waiting_for_usage"
            | "waiting_retry"
            | "waiting_backoff"
    )
}

/// Whether `record_state` triggers answer-model verification (`poolswitch._VERIFY_STATES`).
pub fn is_verify_state(record_state: &str) -> bool {
    matches!(
        record_state,
        "turn_started" | "turn_completed" | "recovered" | "recovery_turn_failed" | "handed_over"
    )
}

/// Compute the next ledger row state when a recovery record moves to `record_state` (`PoolSwitch.moved`, `tick`).
/// Returns `None` when no ledger transition applies (or when `record_state` should proceed to [`verify`]).
pub fn moved(
    row_state: SwitchRow<'_>,
    record_state: &str,
    sending_model: Option<&str>,
) -> Option<RowState> {
    match (row_state, record_state) {
        (SwitchRow::Pending { to_model }, "submitting") if sending_model == Some(to_model) => {
            Some(RowState::Submitting)
        }
        (SwitchRow::Recorded(RowState::Submitting), state) if is_waiting_state(state) => {
            Some(RowState::Cancelled)
        }
        (SwitchRow::Recorded(RowState::Submitting), "queued") => Some(RowState::Sent),
        _ => None,
    }
}

/// Switch row facts needed to verify the model that answered the continuation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    pub state: RowState,
    pub to_model: &'a str,
    pub returning: bool,
}

/// Which tray notice is due after answer verification (`models.switched_notice`, `mismatch_notice`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Switched,
    Mismatch,
}
impl Notice {
    pub fn kind(self) -> &'static str {
        match self {
            Self::Switched => "model_switched",
            Self::Mismatch => "model_mismatch",
        }
    }
}

/// Tripwire reason that turns `pool_switch` off (`vocabulary.OffReason.WRONG_MODEL_ANSWERED`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffReason {
    WrongModelAnswered,
}
impl OffReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WrongModelAnswered => "wrong_model_answered",
        }
    }
}

/// Result of comparing the transcript's answer model with a recorded switch row (`PoolSwitch._verify_answer`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Unchanged,
    Verified {
        answer_model: String,
        mark_returned: bool,
        count: &'static str,
        notice: Option<Notice>,
    },
    Mismatched {
        answer_model: String,
        count: &'static str,
        notice: Notice,
        trip: OffReason,
    },
}
impl Verdict {
    pub fn row_state(&self) -> Option<RowState> {
        match self {
            Self::Unchanged => None,
            Self::Verified { .. } => Some(RowState::Verified),
            Self::Mismatched { .. } => Some(RowState::Mismatched),
        }
    }

    pub fn mark_returned(&self) -> bool {
        matches!(
            self,
            Self::Verified {
                mark_returned: true,
                ..
            }
        )
    }

    pub fn trip(&self) -> Option<OffReason> {
        match self {
            Self::Mismatched { trip, .. } => Some(*trip),
            _ => None,
        }
    }

    pub fn notice(&self) -> Option<Notice> {
        match self {
            Self::Verified { notice, .. } => *notice,
            Self::Mismatched { notice, .. } => Some(*notice),
            Self::Unchanged => None,
        }
    }
}

/// Verify the answer model observed in the transcript against `row` (`PoolSwitch._verify_answer`).
/// Missing, blank, or already-settled rows change nothing.
pub fn verify(row: &Row<'_>, answer_model: Option<&str>) -> Verdict {
    if row.state.is_terminal() {
        return Verdict::Unchanged;
    }
    let Some(actual) = answer_model.map(text::strip).filter(|s| !s.is_empty()) else {
        return Verdict::Unchanged;
    };
    if actual == row.to_model {
        Verdict::Verified {
            answer_model: actual.to_owned(),
            mark_returned: row.returning,
            count: if row.returning {
                "returned"
            } else {
                "switched"
            },
            notice: (!row.returning).then_some(Notice::Switched),
        }
    } else {
        Verdict::Mismatched {
            answer_model: actual.to_owned(),
            count: "wrong_model",
            notice: Notice::Mismatch,
            trip: OffReason::WrongModelAnswered,
        }
    }
}
