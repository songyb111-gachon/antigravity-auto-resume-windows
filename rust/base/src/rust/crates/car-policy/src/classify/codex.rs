//! Codex vocabulary and precedence. Only transient tags yield to HTTP refusals.
use super::failures::Quota;
use super::rules::{Rule, Rule::*, lookup};
use super::vocab_gen::failures::{TRANSIENT, USAGE_LIMIT};

pub(super) const CAPACITY: &str = "serverOverloaded";
pub(super) const AUTH: &str = "unauthorized";
pub(super) const EXHAUSTED: &str = "responseTooManyFailedAttempts";
pub(super) const TAG_LIMIT: usize = 64;
pub(super) const MESSAGE_LIMIT: usize = 4096;
pub(super) const LIMIT_WORDS: &[&str] = &["quota", "limit", "budget"];
pub(super) const QUOTA: Quota = Quota {
    bucket: "codex",
    spent: 100,
};

/// `CODES`: the `CodexErrorInfo` variants this engine build defines, and the category each is.
pub const CODES: &[(&str, &str)] = &[
    ("usageLimitExceeded", USAGE_LIMIT),
    ("rateLimitExceeded", "rate_limit_transient"),
    (CAPACITY, "server_5xx"),
    ("internalServerError", "server_5xx"),
    ("httpConnectionFailed", "network_transient"),
    ("responseStreamConnectionFailed", "stream_interrupted"),
    ("responseStreamDisconnected", "stream_interrupted"),
    ("contextWindowExceeded", "terminal_invalid"),
    ("sessionBudgetExceeded", "terminal_invalid"),
    ("badRequest", "terminal_invalid"),
    ("cyberPolicy", "terminal_policy"),
    ("misalignmentPolicyViolation", "terminal_policy"),
    (AUTH, "terminal_auth"),
    (EXHAUSTED, "terminal_failure"),
    ("threadRollbackFailed", "terminal_failure"),
    ("sandboxError", "terminal_failure"),
    ("activeTurnNotSteerable", "terminal_failure"),
];

/// Keys a tagged-enum payload may use to name its variant.
pub(super) const TAG_KEYS: &[&str] = &["type", "kind", "tag", "variant", "code"];
pub(super) const STATUS_KEYS: &[&str] = &[
    "httpStatusCode",
    "http_status_code",
    "status",
    "statusCode",
    "status_code",
];

/// `_MESSAGE_PATTERNS`: consulted only when no structured code exists; each `\b(...)\b` over the lowered message.
pub(super) const MESSAGE_PATTERNS: &[(&[&str], &str)] = &[
    (&["deadline exceeded", "timed out", "timeout"], "timeout"),
    (
        &[
            "connection reset",
            "connection refused",
            "connection closed",
            "broken pipe",
        ],
        "network_transient",
    ),
    (
        &[
            "name resolution",
            "dns error",
            "dns failure",
            "temporary failure in name resolution",
        ],
        "network_transient",
    ),
    (&["tls handshake", "handshake failed"], "network_transient"),
    (
        &[
            "stream disconnected",
            "stream ended unexpectedly",
            "incomplete stream",
        ],
        "stream_interrupted",
    ),
];

/// `_RETRY_AFTER_KEYS`.
pub(super) const RETRY_AFTER_KEYS: &[&str] = &[
    "retryAfterSeconds",
    "retry_after_seconds",
    "retryAfter",
    "retry_after",
];
/// `MAX_RETRY_AFTER`: a week, the longest window of usage Codex has. A longer number is no wait a server names but a
/// damaged one (milliseconds, a date), and taken as a wait it would park the task for good.
pub const MAX_RETRY_AFTER: i64 = 7 * 86400;

pub(super) const REFUSALS: &[&str] = &[
    "permission denied",
    "access denied",
    "approval required",
    "approval denied",
    "user cancelled",
    "user canceled",
    "cancelled by user",
    "canceled by user",
    "cancelled by the user",
    "canceled by the user",
    "content policy",
    "invalid request",
    "bad request",
    "context length",
    "context window exceeded",
    "unauthorized",
    "forbidden",
];
/// The prefix of a corroborated record's `limit_type`: what tells it from a usage limit Codex named, so a later look
/// at its turn - which still reads unknown in Codex's history - keeps it as the one to recover.
pub const CORROBORATED: &str = "corroborated:";
/// How soon after a failure a live usage reading still speaks for the failure's time. The rollout's snapshot,
/// written by Codex before the failure, speaks for it whenever it is read.
pub const CORROBORATION_SECONDS: f64 = 900.0;
/// The reset hint's limit_type for a codex window high enough to plausibly be the block (`payload::choose_reset`):
/// evidence enough to ask the live usage, never enough alone.
pub const PRIMARY_HINT: &str = "codex:primary_hint";

/// The limit type of a codex-bucket window `payload::choose_reset` names (`codex:<window>`): the one bucket NU6 reads.
pub const CODEX_WINDOW: &str = "codex:";

pub(super) const STRUCTURED: &[Rule] = &[
    When(
        |f| f.tag == Some(EXHAUSTED) && f.status == Some(429),
        "rate_limit_transient",
    ),
    When(
        |f| transient(f.tag) && matches!(f.status, Some(400 | 422)),
        "terminal_invalid",
    ),
    When(
        |f| transient(f.tag) && matches!(f.status, Some(401 | 403)),
        "terminal_auth",
    ),
    When(
        |f| transient(f.tag) && f.status == Some(429),
        "rate_limit_transient",
    ),
    Tags(CODES),
    Status(408, 408, "timeout"),
    Status(425, 425, "timeout"),
    Status(429, 429, "rate_limit_transient"),
    Status(500, 599, "server_5xx"),
    Status(401, 401, "terminal_auth"),
    Status(403, 403, "terminal_auth"),
    Status(400, 499, "terminal_invalid"),
];

fn transient(tag: Option<&str>) -> bool {
    tag.and_then(|t| lookup(CODES, t))
        .is_some_and(|name| TRANSIENT.contains(&name))
}

pub const PROMPT_SEND_LIMIT: usize = 30000;

pub const SEND_ARGV_ROOM: usize = 600;
