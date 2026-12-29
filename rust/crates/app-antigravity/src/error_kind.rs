//! Category precedence and closed diagnostic tags (errors.py).
use crate::errors::{Category, Reason};
use serde_json::Value;
fn truth(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

pub(crate) fn kind(
    code: Option<u64>,
    reason: Option<&str>,
    meta: &serde_json::Map<String, Value>,
) -> (Category, Reason) {
    use Category::*;
    use Reason::*;
    match reason {
        Some(
            "PREPAID_BALANCE_EXHAUSTED"
            | "INSUFFICIENT_G1_CREDITS_BALANCE"
            | "BILLING_ACCOUNT_SPEND_LIMIT_EXCEEDED"
            | "PROJECT_SPEND_CAP_EXCEEDED"
            | "USER_SPEND_CAP_EXCEEDED",
        ) => return (TerminalPolicy, CreditsOrSpend),
        Some(
            "VALIDATION_REQUIRED"
            | "TOS_VIOLATION"
            | "TOS_VIOLATION_CONTACT_SUPPORT"
            | "WORKSPACE_TOS_VIOLATION_CONTACT_SUPPORT",
        ) => return (TerminalPermission, VerificationRequired),
        _ => (),
    }
    if ["appeal_url", "validation_url"]
        .iter()
        .any(|k| meta.get(*k).is_some_and(truth))
    {
        return (TerminalPermission, VerificationRequired);
    }
    if matches!(code, Some(16 | 401)) {
        return (TerminalAuth, Unauthenticated);
    }
    if code == Some(7)
        || code == Some(403)
            && matches!(
                reason,
                Some("MODEL_CAPACITY_EXHAUSTED" | "PREFILL_QUEUE_OVERLOADED")
            )
    {
        return (TerminalPermission, PermissionDenied);
    }
    match reason {
        Some("MODEL_NOT_FOUND") => (TerminalInvalid, NotFound),
        Some("NON_RETRYABLE_QUOTA_EXCEEDED" | "TURN_BUDGET_EXCEEDED") => {
            (TerminalFailure, TerminalError)
        }
        Some("QUOTA_EXHAUSTED") if code == Some(429) => (UsageLimit, QuotaExhausted),
        Some("MODEL_CAPACITY_EXHAUSTED" | "PREFILL_QUEUE_OVERLOADED") => {
            (Server5xx, CapacityExhausted)
        }
        Some("RATE_LIMIT_EXCEEDED") if matches!(code, Some(429 | 8)) => {
            (RateLimitTransient, RateLimitExceeded)
        }
        Some(_) => (Unknown, UnknownErrorReason),
        None => match code {
            None => (Unknown, MissingErrorCode),
            Some(1) => (TerminalUser, Canceled),
            Some(5 | 404) => (TerminalInvalid, NotFound),
            Some(3 | 9 | 11 | 12 | 400 | 413 | 422) => (TerminalInvalid, InvalidArgument),
            Some(6 | 10 | 15) => (TerminalFailure, TerminalError),
            Some(8) => (RateLimitTransient, ResourceExhausted),
            Some(13 | 14 | 500..=599) => (Server5xx, ServerError),
            Some(4) => (Timeout, DeadlineExceeded),
            Some(429) => (Unknown, QuotaReasonMissing),
            _ => (Unknown, UnknownErrorCode),
        },
    }
}

pub(crate) fn tag(code: Option<u64>, reason: Option<&str>) -> Option<String> {
    fn valid(s: &str) -> bool {
        s.len() <= 64
            && s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && s.bytes().all(|c| c.is_ascii_alphanumeric())
    }
    if let Some(reason) = reason {
        if reason.len() > 64
            || !reason
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
            || !reason
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return None;
        }
        if valid(reason) {
            return Some(reason.to_owned());
        }
        let result: String = reason
            .split('_')
            .filter(|s| !s.is_empty())
            .map(|s| {
                let mut chars = s.chars();
                let first = chars
                    .next()
                    .map_or(String::new(), |c| c.to_ascii_uppercase().to_string());
                first + &chars.as_str().to_ascii_lowercase()
            })
            .collect();
        return valid(&result).then_some(result);
    }
    let code = code?;
    if code >= 1_000_000 {
        return None;
    }
    Some(if (1..=16).contains(&code) {
        format!("GRPC{code}")
    } else if (100..=599).contains(&code) {
        format!("HTTP{code}")
    } else {
        format!("Code{code}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_precedes_capacity() {
        let cases: Value =
            serde_json::from_str(include_str!("../tests/golden/models.json")).unwrap();
        for c in cases["kinds"].as_array().unwrap() {
            let (category, reason) = kind(c[0].as_u64(), c[1].as_str(), &serde_json::Map::new());
            assert_eq!(category.as_str(), c[2]);
            assert_eq!(reason.as_str(), c[3]);
        }
    }
}
