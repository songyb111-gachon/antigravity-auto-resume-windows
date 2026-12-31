use car_codex::usage::parse_usage;
use car_machine::json::{NULL, Value, from_str};

fn unknown(raw: &str) {
    let reply = from_str(raw).unwrap();
    let usage = parse_usage(&reply).unwrap();
    assert_eq!(usage.get("available"), Some(&NULL), "{raw}");
}

#[test]
fn an_unreadable_modern_map_cannot_authorize_the_legacy_window() {
    unknown(r#"{"rateLimitsByLimitId":[],"rateLimits":{"primary":{"usedPercent":20}}}"#);
}

#[test]
fn an_unreadable_limit_flag_cannot_authorize_a_send() {
    unknown(r#"{"rateLimits":{"primary":{"usedPercent":20},"spendControlReached":"true"}}"#);
    unknown(r#"{"rateLimits":{"primary":{"usedPercent":20},"rateLimitReachedType":true}}"#);
    unknown(r#"{"ordinaryUsageAllowed":"true","rateLimits":{"primary":{"usedPercent":20}}}"#);
}

#[test]
fn included_usage_can_resume_when_the_spend_limit_is_reached() {
    let reply = from_str(
        r#"{"ordinaryUsageAllowed":true,"rateLimitsByLimitId":{"codex":{
            "spendControlReached":true,"rateLimitReachedType":null,
            "primary":{"usedPercent":2,"windowDurationMins":300},
            "secondary":{"usedPercent":0,"windowDurationMins":10080}
        }}}"#,
    )
    .unwrap();
    let usage = parse_usage(&reply).unwrap();
    assert_eq!(usage.get("available"), Some(&Value::Bool(true)));
    assert!(matches!(usage.get("windows"), Some(Value::Array(windows)) if windows.len() == 2));
}

#[test]
fn a_permission_codex_could_not_tie_to_the_account_is_a_reply_without_one() {
    // Null beside good windows: the backend named no account, a FedRAMP account is signed in, or the sign-in changed
    // while Codex asked. The windows speak alone, and the spend cap blocks as it does where the field is missing.
    let read = |permission: &str, used: i32, spend: bool| {
        let reply = from_str(&format!(
            r#"{{{permission}"rateLimits":{{"spendControlReached":{spend},"rateLimitReachedType":null,
                "primary":{{"usedPercent":{used},"resetsAt":1800000000}}}}}}"#
        ))
        .unwrap();
        parse_usage(&reply).unwrap()
    };
    for (used, spend, available) in [(2, false, true), (2, true, false), (100, false, false)] {
        let told = read(r#""ordinaryUsageAllowed":null,"#, used, spend);
        assert_eq!(told, read("", used, spend), "{used} {spend}");
        assert_eq!(
            told.get("available"),
            Some(&Value::Bool(available)),
            "{used} {spend}"
        );
    }
}

#[test]
fn included_usage_denial_and_explicit_limits_still_block() {
    const RESET_AT: i32 = 1_800_000_000;
    for (permission, used, limit, spend, expected) in [
        ("false", 2, "null", false, Value::Bool(false)),
        ("null", 2, "null", true, Value::Bool(false)),
        ("true", 100, "null", true, Value::Bool(false)),
        (
            "true",
            2,
            "\"rate_limit_reached\"",
            true,
            Value::Bool(false),
        ),
        (
            "true",
            2,
            "\"workspace_owner_credits_depleted\"",
            true,
            Value::Bool(false),
        ),
    ] {
        let reply = from_str(&format!(
            r#"{{"ordinaryUsageAllowed":{permission},"rateLimits":{{
                "spendControlReached":{spend},"rateLimitReachedType":{limit},
                "primary":{{"usedPercent":{used},"resetsAt":{RESET_AT}}}
            }}}}"#,
        ))
        .unwrap();
        let usage = parse_usage(&reply).unwrap();
        assert_eq!(usage.get("available"), Some(&expected), "{reply:?}");
        if used == 100 {
            assert_eq!(usage.get("reset_at"), Some(&Value::from(RESET_AT)));
        }
    }
}

#[test]
fn a_new_limit_kind_is_not_free() {
    unknown(r#"{"rateLimits":{"primary":{"usedPercent":20},"rateLimitReachedType":"new_cap"}}"#);
}

#[test]
fn an_extra_window_is_not_free() {
    unknown(
        r#"{"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":20},"daily":{"usedPercent":100}}}}"#,
    );
    let list = from_str(
        r#"{"rateLimits":{"secondary":{"usedPercent":1},"windows":[{"usedPercent":100}]}}"#,
    )
    .unwrap();
    let original = from_str(r#"{"rateLimits":{"secondary":{"usedPercent":1}}}"#).unwrap();
    assert_eq!(parse_usage(&list).unwrap(), parse_usage(&original).unwrap());
}

#[test]
fn all_null_stays_unknown_but_one_empty_bucket_does_not_hide_exposed_windows() {
    let raw = r#"{"rateLimitsByLimitId":{"premium":{"primary":null,"secondary":null}}}"#;
    unknown(raw);
    let parsed = parse_usage(&from_str(raw).unwrap()).unwrap();
    assert_eq!(
        parsed.get("reason"),
        Some(&Value::from("usage_no_exposed_windows"))
    );
    let exposed = r#"{"rateLimitsByLimitId":{"premium":{"primary":null,"secondary":null},"codex":{"primary":{"usedPercent":10},"credits":{"balance":3}}}}"#;
    assert_eq!(
        parse_usage(&from_str(exposed).unwrap())
            .unwrap()
            .get("available"),
        Some(&Value::Bool(true))
    );
}

#[test]
fn only_a_new_reached_or_unreadable_window_can_hide_availability() {
    let parse = |extra: &str, percent: i32| {
        let raw = format!(r#"{{"rateLimits":{{"primary":{{"usedPercent":{percent}}}{extra}}}}}"#);
        parse_usage(&from_str(&raw).unwrap()).unwrap()
    };
    for value in [
        r#""name""#,
        "1",
        "false",
        "null",
        "[]",
        r#"[{"usedPercent":100}]"#,
        r#"{"label":1}"#,
        r#"{"usedPercent":40}"#,
        r#"{"usedPercent":0}"#,
        r#"{"usedPercent":99.99,"windowDurationMins":30,"resetsAt":1}"#,
    ] {
        assert_eq!(
            parse(&format!(r#","added":{value}"#), 20),
            parse("", 20),
            "{value}"
        );
    }
    for used in [
        "100", "101", "1e999", "-1e999", "-1", "-0.01", "null", "true", r#""bad""#,
    ] {
        let extra = format!(r#","added":{{"usedPercent":{used}}}"#);
        assert_eq!(parse(&extra, 20).get("available"), Some(&NULL));
        assert_eq!(parse(&extra, 100), parse("", 100));
    }
}

#[test]
fn timing_fields_are_checked_in_every_usage_window() {
    for slot in ["secondary", "daily"] {
        for bad in [
            r#""windowDurationMins":-1"#,
            r#""windowDurationMins":true"#,
            r#""resetsAt":4102444801"#,
            r#""resetsAt":-1"#,
        ] {
            unknown(&format!(
                r#"{{"rateLimits":{{"primary":{{"usedPercent":20}},"{slot}":{{"usedPercent":1,{bad}}}}}}}"#
            ));
        }
    }
}
