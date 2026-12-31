//! Decoded golden inputs. Counts preserve multiplicities after projecting
//! away everything the classifier does not read.
use car_policy::classify::rules::{Facts, Rule, Rule::*, decide};
use car_policy::settings::{self, products::*};

const GROK: &[Rule] = &[
    When(|f| f.has("damaged"), "unknown"),
    Tags(&[
        ("0", "unknown"),               // UNSPECIFIED
        ("1", "terminal_auth"),         // BAD_API_KEY
        ("2", "terminal_auth"),         // NOT_LOGGED_IN
        ("3", "terminal_auth"),         // INVALID_AUTH_ID
        ("4", "terminal_permission"),   // NOT_HIGH_ENOUGH_PERMISSIONS
        ("5", "terminal_invalid"),      // BAD_MODEL_NAME
        ("6", "terminal_auth"),         // USER_NOT_FOUND
        ("7", "rate_limit_transient"),  // FREE_USER_RATE_LIMIT_EXCEEDED
        ("8", "rate_limit_transient"),  // PRO_USER_RATE_LIMIT_EXCEEDED
        ("9", "usage_limit"),           // FREE_USER_USAGE_LIMIT
        ("10", "usage_limit"),          // PRO_USER_USAGE_LIMIT
        ("11", "terminal_auth"),        // AUTH_TOKEN_NOT_FOUND
        ("12", "terminal_auth"),        // AUTH_TOKEN_EXPIRED
        ("13", "unknown"),              // OPENAI
        ("14", "unknown"),              // OPENAI_RATE_LIMIT_EXCEEDED
        ("18", "terminal_auth"),        // AGENT_REQUIRES_LOGIN
        ("20", "terminal_invalid"),     // MAX_TOKENS
        ("21", "terminal_user"),        // USER_ABORTED_REQUEST
        ("22", "rate_limit_transient"), // GENERIC_RATE_LIMIT_EXCEEDED
        ("23", "terminal_permission"),  // PRO_USER_ONLY
        ("25", "timeout"),              // TIMEOUT
        ("28", "rate_limit_transient"), // GPT_4_VISION_PREVIEW_RATE_LIMIT
        ("29", "unknown"),              // CUSTOM_MESSAGE
        ("30", "terminal_failure"),     // OUTDATED_CLIENT
        ("31", "terminal_invalid"),     // CLAUDE_IMAGE_TOO_LARGE
        ("33", "terminal_invalid"),     // FILE_NOT_FOUND
        ("34", "unknown"),              // API_KEY_RATE_LIMIT
        ("35", "terminal_user"),        // DEBOUNCED
        ("36", "terminal_invalid"),     // BAD_REQUEST
        ("37", "terminal_invalid"),     // REPOSITORY_SERVICE_REPOSITORY_IS_NOT_INITIALIZED
        ("38", "terminal_auth"),        // UNAUTHORIZED
        ("39", "terminal_invalid"),     // NOT_FOUND
        ("40", "terminal_failure"),     // DEPRECATED
        ("41", "unknown"),              // RESOURCE_EXHAUSTED
        ("42", "terminal_auth"),        // BAD_USER_API_KEY
        ("43", "terminal_invalid"),     // CONVERSATION_TOO_LONG
        ("44", "usage_limit"),          // USAGE_PRICING_REQUIRED
        ("45", "usage_limit"),          // USAGE_PRICING_REQUIRED_CHANGEABLE
        ("46", "terminal_auth"),        // GITHUB_NO_USER_CREDENTIALS
        ("47", "terminal_auth"),        // GITHUB_USER_NO_ACCESS
        ("48", "terminal_permission"),  // GITHUB_APP_NO_ACCESS
        ("49", "terminal_permission"),  // GITHUB_MULTIPLE_OWNERS
        ("50", "usage_limit"),          // RATE_LIMITED
        ("51", "usage_limit"),          // RATE_LIMITED_CHANGEABLE
        ("52", "unknown"),              // CUSTOM
        ("53", "terminal_policy"),      // HOOKS_BLOCKED
        ("54", "terminal_policy"),      // SUSPICIOUS_USAGE_BLOCKED
        ("55", "timeout"),              // EXTENSION_HOST_TIMEOUT
        ("56", "network_transient"),    // NETWORK_ERROR
        ("57", "unknown"),              // PROVIDER_ERROR
        ("58", "terminal_policy"),      // MODEL_BLOCKED
        ("59", "server_5xx"),           // INTERNAL
        ("60", "terminal_permission"),  // MAX_MODE_REQUIRED
        ("61", "terminal_invalid"),     // MODEL_NO_LONGER_SUPPORTED
        ("62", "terminal_permission"),  // PRICING_WARNING
        ("63", "unknown"),              // SLOW_POOL
        ("64", "terminal_policy"),      // UNSUPPORTED_REGION
        ("65", "terminal_policy"),      // ACCOUNT_CLOSED
        ("66", "terminal_policy"),      // TENANT_RESTRICTION_VIOLATION
        ("67", "terminal_permission"),  // FREE_TIER_UPGRADE_REQUIRED
        ("68", "unknown"),              // RUN_LIMIT_REACHED
    ]),
    When(
        |f| f.has("final") && matches!(f.status, Some(4 | 8 | 13 | 14)),
        "unknown",
    ),
    Status(1, 1, "unknown"),              // Canceled
    Status(2, 2, "unknown"),              // Unknown
    Status(3, 3, "terminal_invalid"),     // InvalidArgument
    Status(4, 4, "timeout"),              // DeadlineExceeded
    Status(5, 5, "terminal_invalid"),     // NotFound
    Status(6, 6, "terminal_invalid"),     // AlreadyExists
    Status(7, 7, "terminal_permission"),  // PermissionDenied
    Status(8, 8, "rate_limit_transient"), // ResourceExhausted
    Status(9, 9, "terminal_invalid"),     // FailedPrecondition
    Status(10, 10, "unknown"),            // Aborted
    Status(11, 11, "terminal_invalid"),   // OutOfRange
    Status(12, 12, "terminal_failure"),   // Unimplemented
    Status(13, 13, "server_5xx"),         // Internal
    Status(14, 14, "server_5xx"),         // Unavailable
    Status(15, 15, "unknown"),            // DataLoss
    Status(16, 16, "terminal_auth"),      // Unauthenticated
];

const ANTIGRAVITY_ERRORS: &[Rule] = &[
    Tags(&[
        ("PREPAID_BALANCE_EXHAUSTED", "terminal_policy"),
        ("INSUFFICIENT_G1_CREDITS_BALANCE", "terminal_policy"),
        ("BILLING_ACCOUNT_SPEND_LIMIT_EXCEEDED", "terminal_policy"),
        ("PROJECT_SPEND_CAP_EXCEEDED", "terminal_policy"),
        ("USER_SPEND_CAP_EXCEEDED", "terminal_policy"),
        ("VALIDATION_REQUIRED", "terminal_permission"),
        ("TOS_VIOLATION", "terminal_permission"),
        ("TOS_VIOLATION_CONTACT_SUPPORT", "terminal_permission"),
        (
            "WORKSPACE_TOS_VIOLATION_CONTACT_SUPPORT",
            "terminal_permission",
        ),
    ]),
    When(|f| f.has("verify"), "terminal_permission"),
    Status(16, 16, "terminal_auth"),
    Status(401, 401, "terminal_auth"),
    Status(7, 7, "terminal_permission"),
    When(
        |f| f.status == Some(403) && capacity(f),
        "terminal_permission",
    ),
    Tags(&[
        ("MODEL_NOT_FOUND", "terminal_invalid"),
        ("NON_RETRYABLE_QUOTA_EXCEEDED", "terminal_failure"),
        ("TURN_BUDGET_EXCEEDED", "terminal_failure"),
    ]),
    When(
        |f| f.tag == Some("QUOTA_EXHAUSTED") && f.status == Some(429),
        "usage_limit",
    ),
    When(|f| capacity(f) && !f.has("long"), "server_5xx"),
    When(
        |f| {
            f.tag == Some("RATE_LIMIT_EXCEEDED")
                && matches!(f.status, Some(429 | 8))
                && !f.has("long")
        },
        "rate_limit_transient",
    ),
    When(|f| f.tag.is_some(), "unknown"),
    Status(1, 1, "terminal_user"),
    When(
        |f| matches!(f.status, Some(5 | 404 | 3 | 9 | 11 | 12 | 400 | 413 | 422)),
        "terminal_invalid",
    ),
    When(
        |f| matches!(f.status, Some(6 | 10 | 15)),
        "terminal_failure",
    ),
    When(|f| f.has("long"), "unknown"),
    Status(8, 8, "rate_limit_transient"),
    Status(13, 14, "server_5xx"),
    Status(500, 599, "server_5xx"),
    Status(4, 4, "timeout"),
];

fn capacity(f: &Facts<'_>) -> bool {
    matches!(
        f.tag,
        Some("MODEL_CAPACITY_EXHAUSTED" | "PREFILL_QUEUE_OVERLOADED")
    )
}

// stop::category_of, given a plan-limit record and its matched row.
const CLAUDE_STOP: &[Rule] = &[
    When(
        |f| !f.has("off") || f.has("conflict") || f.has("spend"),
        "terminal_policy",
    ),
    When(
        |f| {
            f.has("rejected")
                && matches!(f.status, None | Some(429))
                && f.tag
                    .is_some_and(|s| s == "five_hour" || s.starts_with("seven_day"))
        },
        "usage_limit",
    ),
];

fn replay(table: &[Rule], data: &str) -> usize {
    let mut count = 0;
    for line in data.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let flags: Vec<_> = fields[2].split(',').collect();
        let facts = Facts {
            tag: (fields[0] != "-").then_some(fields[0]),
            status: (fields[1] != "-").then(|| fields[1].parse().unwrap()),
            flags: &flags,
        };
        assert_eq!(decide(table, &facts), fields[3], "{line}");
        count += fields[4].parse::<usize>().unwrap();
    }
    count
}

#[test]
fn antigravity_errors() {
    assert_eq!(
        replay(
            ANTIGRAVITY_ERRORS,
            include_str!("policy_cases/antigravity.tsv")
        ),
        782
    );
}

#[test]
fn grok_codes() {
    assert_eq!(replay(GROK, include_str!("policy_cases/grok.tsv")), 1724);
}

#[test]
fn claude_plan_stops() {
    assert_eq!(
        replay(CLAUDE_STOP, include_str!("policy_cases/claude.tsv")),
        633
    );
}

#[test]
fn swap_precedence() {
    let facts = Facts {
        tag: Some("44"),
        status: Some(8),
        flags: &["final"],
    };
    assert_eq!(decide(GROK, &facts), "usage_limit");
    assert_eq!(decide(ANTIGRAVITY_ERRORS, &facts), "unknown");
    assert_eq!(decide(CLAUDE_STOP, &facts), "terminal_policy");
    assert_eq!(decide(GROK, &Facts { tag: None, ..facts }), "unknown");
    assert_eq!(
        decide(
            GROK,
            &Facts {
                tag: None,
                flags: &[],
                ..facts
            }
        ),
        "rate_limit_transient"
    );
}

#[test]
fn settings_applicability() {
    assert_eq!(CODEX.fields().count(), settings::FIELDS.len());
    for (name, expected) in [
        (
            "codex_homes",
            [Use::Absent, Use::Historical, Use::Historical],
        ),
        ("codex_exe", [Use::Historical; 3]),
        (
            "recover_stream_interrupted",
            [Use::Historical, Use::Historical, Use::Active],
        ),
        (
            "recover_network_transient",
            [Use::Historical, Use::Active, Use::Historical],
        ),
        ("recover_timeout", [Use::Active; 3]),
    ] {
        let field = settings::FIELDS.iter().find(|f| f.name == name).unwrap();
        assert_eq!(
            [ANTIGRAVITY, settings::products::GROK, CLAUDE].map(|p| p.usage(field)),
            expected
        );
    }
}

#[test]
fn codex_precedence_and_messages() {
    use car_machine::json::{Value, from_str};
    use car_policy::classify::failures::{classify, wait_seconds};
    for (tag, status, expected) in [
        ("responseTooManyFailedAttempts", 429, "rate_limit_transient"),
        ("serverOverloaded", 401, "terminal_auth"),
        ("serverOverloaded", 422, "terminal_invalid"),
        ("serverOverloaded", 429, "rate_limit_transient"),
        ("serverOverloaded", 404, "server_5xx"),
        ("usageLimitExceeded", 403, "usage_limit"),
        ("new", 425, "timeout"),
        ("new", 499, "terminal_invalid"),
    ] {
        let info = from_str(&format!(r#"{{"kind":"{tag}","status":{status}}}"#)).unwrap();
        assert_eq!(classify(&info, &Value::Null), expected);
    }
    assert_eq!(
        classify(&Value::Null, &Value::from("permission denied: timeout")),
        "unknown"
    );
    assert_eq!(classify(&Value::Null, &Value::from("timeout")), "timeout");
    assert_eq!(wait_seconds(&Value::from(604800)), Some(604800));
    assert_eq!(wait_seconds(&Value::from(604801)), None);
}

#[test]
fn bucket_and_reset_choice() {
    use car_machine::json::{Value, from_str};
    use car_policy::classify::failures::{Quota, reading_spent};
    let data = from_str(
        r#"{"windows":[
        {"bucket":"codex","used_percent":100,"reset_at":10},
        {"bucket":"codex","used_percent":100,"reset_at":20},
        {"bucket":"other","used_percent":100,"reset_at":null}
    ]}"#,
    )
    .unwrap();
    assert_eq!(reading_spent(&data, 10.0), Some(Value::from(20)));
    assert_eq!(reading_spent(&data, 21.0), None);
    assert_eq!(
        Quota {
            bucket: "other",
            spent: 100
        }
        .reading_spent(&data, 10.0),
        Some(Value::Null)
    );
}

#[test]
fn stored_defaults_and_notice_gates() {
    use car_machine::json::{Value, from_str};
    for product in [ANTIGRAVITY, settings::products::GROK, CLAUDE] {
        let values = product.defaults();
        assert_eq!(values.get("start_with_app"), Some(&Value::Bool(false)));
        assert!(!values.contains_key("start_with_codex"));
        assert!(!values.contains_key("codex_homes"));
        assert!(!values.contains_key("codex_exe"));
        assert_eq!(values.get("max_recovery_attempts"), Some(&Value::from(4)));
    }
    let values = CODEX.defaults();
    assert_eq!(settings::defaults(), THIS.defaults());
    assert_eq!(values.get("start_with_codex"), Some(&Value::Bool(false)));
    assert!(values.contains_key("codex_exe"));
    assert!(!CODEX.offered(CODEX.fields().find(|f| f.name == CODEX.start).unwrap()));
    let stay = from_str(r#"{"notices_stay":["failed"]}"#).unwrap();
    assert!(settings::notice_kinds::stays("unknown", &stay));
    assert!(!settings::notice_kinds::stays("resumed", &stay));
}
