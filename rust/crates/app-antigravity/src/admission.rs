//! A wider rule may ask for a retry. The structured error still decides whether it is allowed.
use crate::error_kind::{kind, tag};
use crate::errors::{Category, ErrorShape, Form, Pool};
use crate::step_id::is_uuid;

const CODES: &[&str] = &[
    "usageLimitExceeded",
    "rateLimitExceeded",
    "serverOverloaded",
    "internalServerError",
    "httpConnectionFailed",
    "responseStreamConnectionFailed",
    "responseStreamDisconnected",
    "contextWindowExceeded",
    "sessionBudgetExceeded",
    "badRequest",
    "cyberPolicy",
    "misalignmentPolicyViolation",
    "unauthorized",
    "responseTooManyFailedAttempts",
    "threadRollbackFailed",
    "sandboxError",
    "activeTurnNotSteerable",
];

const REASONS: &[&str] = &[
    "PREPAID_BALANCE_EXHAUSTED",
    "INSUFFICIENT_G1_CREDITS_BALANCE",
    "BILLING_ACCOUNT_SPEND_LIMIT_EXCEEDED",
    "PROJECT_SPEND_CAP_EXCEEDED",
    "USER_SPEND_CAP_EXCEEDED",
    "VALIDATION_REQUIRED",
    "TOS_VIOLATION",
    "TOS_VIOLATION_CONTACT_SUPPORT",
    "WORKSPACE_TOS_VIOLATION_CONTACT_SUPPORT",
    "MODEL_NOT_FOUND",
    "NON_RETRYABLE_QUOTA_EXCEEDED",
    "TURN_BUDGET_EXCEEDED",
    "MODEL_CAPACITY_EXHAUSTED",
    "PREFILL_QUEUE_OVERLOADED",
    "QUOTA_EXHAUSTED",
    "RATE_LIMIT_EXCEEDED",
];

/// Whether a rule for an unknown tag could never match (errors.known_tag).
pub fn known_tag(name: &str) -> bool {
    if CODES.contains(&name)
        || REASONS
            .iter()
            .any(|r| tag(None, Some(r)).as_deref() == Some(name))
    {
        return true;
    }
    let number = name
        .strip_prefix("GRPC")
        .or_else(|| name.strip_prefix("HTTP"))
        .filter(|s| s.len() <= 3)
        .and_then(|s| s.parse::<u64>().ok());
    number.is_some()
        && tag(number, None).as_deref() == Some(name)
        && kind(number, None, &serde_json::Map::new()).0 != Category::Unknown
}

/// A false match leaves a decision with the person. Missing one could retry a refusal.
pub fn decision_tag(name: &str) -> bool {
    let lower = name.to_lowercase();
    [
        "policy",
        "budget",
        "quota",
        "limit",
        "permission",
        "forbidden",
        "denied",
        "deny",
        "refus",
        "approv",
        "auth",
        "sign",
        "login",
        "credential",
        "token",
        "cancel",
        "abort",
        "interrupt",
        "user",
        "billing",
        "payment",
        "credit",
        "plan",
        "safety",
        "violation",
        "moderat",
        "blocked",
        "sandbox",
        "context",
        "spend",
        "balance",
        "prepaid",
        "exhaust",
        "tos",
        "terms",
        "verif",
        "validat",
        "eligib",
        "licens",
        "region",
    ]
    .iter()
    .any(|part| lower.contains(part))
}

pub struct Facts<'a> {
    pub shape: &'a ErrorShape,
    pub category: Category,
    pub conversation_pool: Pool,
    pub blocked_pool: Pool,
    pub turn_id: &'a str,
    pub ordinal: Option<u64>,
    pub retry_after: Option<u64>,
}

/// This fence is independent of whether the person enabled the corresponding rule.
pub fn admits(f: &Facts<'_>, answer: &str) -> bool {
    let s = f.shape;
    let valid = |wait: Option<u64>| wait.is_none_or(|n| (1..=86_400).contains(&n));
    if !s.antigravity
        || s.form != Form::Tagged
        || f.conversation_pool == Pool::Unknown
        || !is_uuid(f.turn_id)
        || f.ordinal.is_none()
        || !valid(s.asked_wait)
    {
        return false;
    }
    if answer == "capacity" {
        return f.category == Category::Server5xx
            && f.blocked_pool == f.conversation_pool
            && matches!(
                s.capacity_reason.as_deref(),
                Some("MODEL_CAPACITY_EXHAUSTED" | "PREFILL_QUEUE_OVERLOADED")
            )
            && valid(f.retry_after);
    }
    if f.category == Category::Unknown
        && matches!(
            answer,
            "admit"
                | "as_network_transient"
                | "as_timeout"
                | "as_rate_limit_transient"
                | "as_server_5xx"
                | "as_stream_interrupted"
        )
    {
        return s
            .code
            .as_deref()
            .is_some_and(|code| !CODES.contains(&code) && !decision_tag(code))
            && !matches!(s.status, Some(400..=499))
            && !matches!(s.grpc, Some(7 | 8 | 16));
    }
    answer == "admit"
        && f.category == Category::TerminalAuth
        && (s.grpc == Some(16) || s.status == Some(401))
}
