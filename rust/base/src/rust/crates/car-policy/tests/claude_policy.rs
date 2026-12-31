//! app-claude/src/failures.rs, after ownership and text recognition.
//! Keep API error rows separate from the desktop plan stop.
use car_policy::classify::rules::{Facts, Rule, Rule::*, decide};

fn server(f: &Facts<'_>) -> bool {
    f.tag == Some("server_error")
}

const API: &[Rule] = &[
    When(|f| f.has("not_main_api"), "unknown"),
    When(|f| f.has("dlp_request_denied"), "terminal_policy"),
    When(|f| f.has("spend"), "terminal_spend"),
    When(
        |f| f.has("quota") || f.has("usage_limit_reached") || f.has("plan_limit"),
        "usage_limit",
    ),
    Tags(&[
        ("authentication_failed", "terminal_auth"),
        ("verification_required", "terminal_auth"),
        ("oauth_org_not_allowed", "terminal_org"),
        ("account_on_hold", "terminal_org"),
        ("billing_error", "terminal_billing"),
        ("invalid_request", "terminal_invalid"),
        ("model_not_found", "terminal_model"),
        ("cloud_credential_error", "terminal_cloud"),
    ]),
    When(|f| f.has("terminal_cloud"), "terminal_cloud"),
    When(|f| f.has("terminal_policy"), "terminal_policy"),
    When(|f| f.has("terminal_auth"), "terminal_auth"),
    When(|f| f.has("terminal_invalid"), "terminal_invalid"),
    When(|f| f.has("terminal_billing"), "terminal_billing"),
    When(|f| f.has("terminal_model"), "terminal_model"),
    When(|f| f.has("terminal_org"), "terminal_org"),
    When(|f| f.has("malformed"), "unknown"),
    Status(401, 401, "terminal_auth"),
    Status(402, 402, "terminal_billing"),
    Status(403, 403, "terminal_policy"),
    Status(404, 404, "terminal_invalid"),
    Status(413, 413, "terminal_invalid"),
    When(
        |f| server(f) && (f.status == Some(529) || f.has("overloaded_error")),
        "overloaded",
    ),
    When(
        |f| server(f) && (f.status == Some(504) || f.has("timeout_error")),
        "timeout",
    ),
    When(
        |f| server(f) && (matches!(f.status, Some(500..=599)) || f.has("api_error")),
        "server_5xx",
    ),
    When(|f| server(f) && f.has("connection_failed"), "network"),
    When(
        |f| {
            f.tag == Some("rate_limit")
                && f.status == Some(429)
                && f.has("throttle")
                && !f.has("details")
                && !f.has("bad_quota")
        },
        "throttle",
    ),
    When(
        |f| f.tag == Some("overloaded") && (f.status == Some(529) || f.has("overloaded")),
        "overloaded",
    ),
    When(
        |f| !matches!(f.tag, None | Some("unknown")) && !(server(f) && f.status.is_none()),
        "unknown",
    ),
    When(|f| f.has("timeout"), "timeout"),
    When(|f| f.has("network"), "network"),
    When(|f| f.has("stream_interrupted"), "stream_interrupted"),
    When(|f| f.has("overloaded"), "overloaded"),
    When(|f| f.has("tool_call_unparsed"), "tool_call_unparsed"),
];

#[test]
fn api_golden() {
    for (tag, status, flag, expected) in [
        ("server_error", Some(529), "", "overloaded"),
        ("server_error", Some(500), "", "server_5xx"),
        ("server_error", Some(504), "", "timeout"),
        ("server_error", None, "network", "network"),
        ("server_error", None, "", "unknown"),
        (
            "server_error",
            Some(500),
            "terminal_cloud",
            "terminal_cloud",
        ),
        ("rate_limit", Some(429), "throttle", "throttle"),
        ("rate_limit", Some(429), "", "unknown"),
        ("rate_limit", Some(429), "spend", "terminal_spend"),
        ("authentication_failed", Some(529), "", "terminal_auth"),
        ("unknown", None, "", "unknown"),
        ("unknown", None, "stream_interrupted", "stream_interrupted"),
        ("unknown", None, "timeout", "timeout"),
        ("unknown", None, "tool_call_unparsed", "tool_call_unparsed"),
    ] {
        assert_eq!(
            decide(
                API,
                &Facts {
                    tag: Some(tag),
                    status,
                    flags: &[flag]
                }
            ),
            expected
        );
    }
}

#[test]
fn api_collisions() {
    let mut seed = 742933_u64;
    for _ in 0..620 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let status = 500 + i128::from(seed % 100);
        let (tag, flag, expected) = match (seed >> 16) % 6 {
            0 => ("billing_error", "", "terminal_billing"),
            1 => ("server_error", "quota", "usage_limit"),
            2 => ("server_error", "not_main_api", "unknown"),
            3 => ("server_error", "terminal_cloud", "terminal_cloud"),
            _ => (
                "server_error",
                "",
                match status {
                    529 => "overloaded",
                    504 => "timeout",
                    _ => "server_5xx",
                },
            ),
        };
        assert_eq!(
            decide(
                API,
                &Facts {
                    tag: Some(tag),
                    status: Some(status),
                    flags: &[flag]
                }
            ),
            expected
        );
    }
}
