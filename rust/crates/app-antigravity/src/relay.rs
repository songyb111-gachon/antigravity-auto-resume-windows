//! The file protocol between the watcher and the plugin's sidecar inside Antigravity (`antigravity/relay.py`,
//! `antigravity/transport.py`, `sidecars/relay/run_relay.py`): documents, names, expiry and both ends' steps.
//!
//! The watcher drops one request file. The relay takes it by an atomic rename, leaves a marker with the request's
//! ID, checks everything again, leaves a second marker named after the durable reservation, and only then starts
//! `agentapi send-message`. Nothing here touches a file: the caller does what a step says and reports what happened.
//!
//! Three meanings, never two: `Accepted`, `NotStarted` (proved), `Unclear`. An end nobody can prove is `Unclear`.
pub mod crash;
pub mod document;
pub mod name;
pub mod seen;
pub mod watcher;
pub mod worker;

/// Longest text a request may carry, in characters, within the Windows command line limit (`relay.MAX_TEXT`).
pub const MAX_TEXT: usize = 4096;
/// Largest document either end reads (`relay.MAX_RECORD`).
pub const MAX_RECORD: usize = 64 * 1024;
/// How long the relay waits for its child (`relay.SEND_TIMEOUT`).
pub const SEND_TIMEOUT: f64 = 20.0;
/// How long a request stays valid (`relay.MAX_REQUEST_AGE`).
pub const MAX_REQUEST_AGE: f64 = 30.0;
/// How long after a request was written "nothing was sent" can still be shown: half of what a marker is kept for
/// (`name::FileKind::kept_for`). A relay's marker of the same request can be gone later than that, and with it the one
/// sign that an earlier copy of the request was sent.
pub const PROOF_LASTS: f64 = 30.0 * 60.0;
/// How often a running relay renews its heartbeat (`relay.BEAT_INTERVAL`).
pub const BEAT_INTERVAL: f64 = 2.0;
/// A heartbeat older than this says nothing about now (`relay.STALE_AFTER`).
pub const STALE_AFTER: f64 = 4.0 * BEAT_INTERVAL;

/// Why the relay, or the watcher before it wrote anything, did not start a child (`relay._PRELAUNCH_REFUSALS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Refusal {
    AgentapiUnavailable,
    AppExited,
    Consent,
    ConversationId,
    ConversationUnavailable,
    Disabled,
    DropFolder,
    Format,
    Launch,
    Model,
    RelayChanged,
    RequestId,
    Stopping,
    Text,
    Timestamp,
    Unbound,
}
impl Refusal {
    /// Every refusal, for tables and tests.
    pub const ALL: [Self; 16] = [
        Self::AgentapiUnavailable,
        Self::AppExited,
        Self::Consent,
        Self::ConversationId,
        Self::ConversationUnavailable,
        Self::Disabled,
        Self::DropFolder,
        Self::Format,
        Self::Launch,
        Self::Model,
        Self::RelayChanged,
        Self::RequestId,
        Self::Stopping,
        Self::Text,
        Self::Timestamp,
        Self::Unbound,
    ];
    /// The word after `refused:`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AgentapiUnavailable => "agentapi_unavailable",
            Self::AppExited => "app_exited",
            Self::Consent => "consent",
            Self::ConversationId => "conversation_id",
            Self::ConversationUnavailable => "conversation_unavailable",
            Self::Disabled => "disabled",
            Self::DropFolder => "drop_folder",
            Self::Format => "format",
            Self::Launch => "launch",
            Self::Model => "model",
            Self::RelayChanged => "relay_changed",
            Self::RequestId => "request_id",
            Self::Stopping => "stopping",
            Self::Text => "text",
            Self::Timestamp => "timestamp",
            Self::Unbound => "unbound",
        }
    }
    /// Whether no waiting can cure it: the two ends do not match, or `agentapi` cannot be started
    /// (`engine.impossible.RELAY_REFUSAL_OUTCOMES`).
    pub fn incurable(self) -> bool {
        matches!(
            self,
            Self::AgentapiUnavailable
                | Self::Format
                | Self::Launch
                | Self::RequestId
                | Self::Unbound
        )
    }
}

/// How one request ended, as either end says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    /// The child ended with code 0. The marker in the transcript still has to prove delivery.
    Sent,
    /// The child was still running after `SEND_TIMEOUT` and was ended.
    Timeout,
    /// Nobody can say whether a child ran.
    Unanswered,
    /// The child ran and ended with another code.
    Failed(i64),
    /// The request's time had passed before a child was started.
    Expired,
    /// The watcher removed its own request before any relay took it. Never read from a receipt.
    Withdrawn,
    Refused(Refusal),
}
/// What an outcome proves. `Unclear` can hide a send, so nothing may be sent again for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Meaning {
    Accepted,
    NotStarted,
    Unclear,
}
impl Outcome {
    /// What the outcome proves (`relay.NOT_STARTED`, `transport.AntigravityBackend.send`).
    pub fn meaning(self) -> Meaning {
        match self {
            Self::Sent => Meaning::Accepted,
            Self::Expired | Self::Withdrawn | Self::Refused(_) => Meaning::NotStarted,
            Self::Timeout | Self::Unanswered | Self::Failed(_) => Meaning::Unclear,
        }
    }
    /// The reference's word.
    pub fn text(self) -> String {
        match self {
            Self::Sent => "sent".to_owned(),
            Self::Timeout => "timeout".to_owned(),
            Self::Unanswered => "unanswered".to_owned(),
            Self::Failed(code) => format!("failed:{code}"),
            Self::Expired => "expired".to_owned(),
            Self::Withdrawn => "withdrawn".to_owned(),
            Self::Refused(why) => format!("refused:{}", why.as_str()),
        }
    }
    /// An outcome a receipt may carry (`relay._receipt_outcome`). `withdrawn` is none: only the watcher's own
    /// removal of the file proves it.
    pub fn from_receipt(text: &str) -> Option<Self> {
        match text {
            "sent" => Some(Self::Sent),
            "timeout" => Some(Self::Timeout),
            "unanswered" => Some(Self::Unanswered),
            "expired" => Some(Self::Expired),
            _ => {
                if let Some(word) = text.strip_prefix("refused:") {
                    return Refusal::ALL
                        .into_iter()
                        .find(|why| why.as_str() == word)
                        .map(Self::Refused);
                }
                let code = text.strip_prefix("failed:")?;
                let digits = code.strip_prefix('-').unwrap_or(code);
                (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| code.parse().ok().map(Self::Failed))?
            }
        }
    }
    /// What the engine is told of it (`transport.AntigravityBackend.send`).
    pub fn answer(self) -> SendAnswer {
        match self.meaning() {
            Meaning::Accepted => SendAnswer::Accepted,
            Meaning::NotStarted => SendAnswer::NotStarted(NotStarted::Relay(self)),
            Meaning::Unclear => SendAnswer::Unknown,
        }
    }
}

/// What the engine learns of one send (`transport.AntigravityBackend.send`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendAnswer {
    Accepted,
    /// Proved: nothing was sent, and the same recovery may be tried again.
    NotStarted(NotStarted),
    /// It may have been sent. Only the transcript can settle it.
    Unknown,
}
/// Where a send that never started stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotStarted {
    /// The text does not carry exactly one short marker, or the conversation ID is none.
    Preflight,
    Relay(Outcome),
}
impl SendAnswer {
    /// The `outcome` word of the reference's answer.
    pub fn outcome(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::NotStarted(_) => "not_started",
            Self::Unknown => "unknown",
        }
    }
    /// The `error_code` word of the reference's answer.
    pub fn error_code(self) -> Option<String> {
        match self {
            Self::Accepted => None,
            Self::NotStarted(NotStarted::Preflight) => Some("relay_preflight_failed".to_owned()),
            Self::NotStarted(NotStarted::Relay(Outcome::Refused(Refusal::Consent))) => {
                Some("queue_consent_refused".to_owned())
            }
            Self::NotStarted(NotStarted::Relay(outcome)) => {
                Some(format!("relay_{}", outcome.text().replace(':', "_")))
            }
            Self::Unknown => Some("relay_result_unknown".to_owned()),
        }
    }
}
