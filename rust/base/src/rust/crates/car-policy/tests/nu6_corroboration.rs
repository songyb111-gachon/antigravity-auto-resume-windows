//! v0.6.27 beta (seat nu-a; NO-UPKEEP-PLAN NU6, DECISIONS.md "The no-upkeep plan's questions" Q6): an error tag Codex
//! gives that this version does not know counts as a usage limit only where the usage at the failure's time shows a
//! window spent. The pure rules, at their edges: which failures may be corroborated, what a snapshot and a live
//! reading must show, the hint a corroborated record is registered with, and how a record is told as corroborated.

use car_machine::json::{Map, Value, from_str};
use car_policy::classify::failures::{
    self, CORROBORATED, PRIMARY_HINT, corroborable, corroborated_hint, is_corroborated,
    reading_spent, snapshot_high, snapshot_spent,
};

fn json(text: &str) -> Value {
    from_str(text).expect("JSON")
}

fn map(text: &str) -> Map {
    json(text).into_object().expect("an object")
}

/// A failure `latest_failures` brought, with its `shape` as `failures::shape` makes it.
fn entry(category: &str, info: &str) -> Value {
    let shape = failures::shape(&json(info), &Value::Null);
    let mut found = map(&format!("{{\"category\": \"{category}\"}}"));
    found.insert("shape".into(), shape);
    Value::Object(found)
}

#[test]
fn only_an_unknown_tag_may_be_corroborated() {
    // a tag this version does not know, bare or as a tagged object
    assert_eq!(
        corroborable(&entry("unknown", "\"weeklyLimitReached\""))
            .and_then(|code| code.as_str().map(str::to_owned)),
        Some("weeklyLimitReached".to_owned())
    );
    assert!(
        corroborable(&entry(
            "unknown",
            "{\"type\": \"somethingNew\", \"detail\": 1}"
        ))
        .is_some()
    );
    // a tag naming a decision is still an unknown tag: Q6 names no exception
    assert!(corroborable(&entry("unknown", "\"usageQuotaExceeded\"")).is_some());
    // every tag CODES names is classified as before, never corroborated
    for (code, category) in failures::CODES {
        assert!(
            corroborable(&entry(category, &format!("\"{code}\""))).is_none(),
            "{code}"
        );
        assert!(
            corroborable(&entry("unknown", &format!("\"{code}\""))).is_none(),
            "{code}"
        );
    }
    // unknown without a tag: a status only, nothing, a message only, an unreadable shape, a tag no word
    assert!(corroborable(&entry("unknown", "{\"httpStatusCode\": 600}")).is_none());
    assert!(corroborable(&entry("unknown", "null")).is_none());
    assert!(corroborable(&entry("unknown", "5")).is_none());
    assert!(corroborable(&entry("unknown", "[\"a\"]")).is_none());
    assert!(corroborable(&entry("unknown", "\"not a tag\"")).is_none());
    assert!(corroborable(&entry("unknown", "\"\"")).is_none());
    assert!(corroborable(&entry("unknown", &format!("\"{}\"", "x".repeat(65)))).is_none());
    assert!(corroborable(&entry("unknown", "\"\u{00e9}t\u{00e9}\"")).is_none());
    // a category that is not unknown, or an entry with no shape or no object
    assert!(corroborable(&entry("server_5xx", "\"weeklyLimitReached\"")).is_none());
    assert!(corroborable(&json("{\"category\": \"unknown\"}")).is_none());
    assert!(corroborable(&json("null")).is_none());
    assert!(corroborable(&json("[1]")).is_none());
}

#[test]
fn a_snapshot_shows_a_window_spent_only_with_a_reset_not_before_the_failure() {
    // choose_reset's blocked window: a bucket:window limit and a reset
    assert!(snapshot_spent(&map(
        "{\"reset_at\": 1788631600, \"limit_type\": \"codex:primary\", \"uncertain\": false}"
    )));
    assert!(snapshot_spent(&map(
        "{\"reset_at\": 1788631600.5, \"limit_type\": \"codex:secondary\", \"uncertain\": true}"
    )));
    // Seat nufix (REVIEW-nu NUR-N4): another bucket's window (another model's) never corroborates.
    for other in [
        "premium:secondary",
        "other:primary",
        "codex_other_model:primary",
        "codexx:primary",
    ] {
        assert!(
            !snapshot_spent(&map(&format!(
                "{{\"reset_at\": 1788631600, \"limit_type\": \"{other}\", \"uncertain\": false}}"
            ))),
            "{other}"
        );
    }
    // the 90 % hint is evidence to ask, never a window spent
    let high = map(&format!(
        "{{\"reset_at\": 1788631600, \"limit_type\": \"{PRIMARY_HINT}\", \"uncertain\": true}}"
    ));
    assert!(!snapshot_spent(&high));
    assert!(snapshot_high(&high));
    // the unknown hint, a missing reset, a reset no number, a limit no word, an empty hint
    for text in [
        "{\"reset_at\": null, \"limit_type\": \"unknown\", \"uncertain\": true}",
        "{\"reset_at\": null, \"limit_type\": \"codex:primary\", \"uncertain\": true}",
        "{\"reset_at\": \"1788631600\", \"limit_type\": \"codex:primary\"}",
        "{\"reset_at\": true, \"limit_type\": \"codex:primary\"}",
        "{\"reset_at\": 1788631600, \"limit_type\": 5}",
        "{\"reset_at\": 1788631600, \"limit_type\": \"unknown\"}",
        "{}",
    ] {
        assert!(!snapshot_spent(&map(text)), "{text}");
        assert!(!snapshot_high(&map(text)), "{text}");
    }
}

#[test]
fn a_live_reading_shows_a_window_spent_at_one_hundred_percent_with_its_reset() {
    let done = 1_788_628_000.0;
    let reading =
        |windows: &str| json(&format!("{{\"available\": false, \"windows\": {windows}}}"));
    // one window spent, its reset after the failure: that reset
    assert_eq!(
        reading_spent(
            &reading("[{\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": 1788631600}]"),
            done
        ),
        Some(Value::from(1_788_631_600))
    );
    // at the failure's own second counts; one second before does not
    assert_eq!(
        reading_spent(
            &reading("[{\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": 1788628000}]"),
            done
        ),
        Some(Value::from(1_788_628_000))
    );
    assert_eq!(
        reading_spent(
            &reading("[{\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": 1788627999}]"),
            done
        ),
        None
    );
    // past 100 is spent; 99.99 is not
    assert!(
        reading_spent(
            &reading(
                "[{\"bucket\": \"codex\", \"used_percent\": 104.5, \"reset_at\": 1788631600}]"
            ),
            done
        )
        .is_some()
    );
    assert_eq!(
        reading_spent(
            &reading(
                "[{\"bucket\": \"codex\", \"used_percent\": 99.99, \"reset_at\": 1788631600}]"
            ),
            done
        ),
        None
    );
    // two spent: the later reset; one of them with no reset: the conservative poll (None inside)
    assert_eq!(
        reading_spent(
            &reading(
                "[{\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": 1788631600}, {\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": 1789000000}]"
            ),
            done
        ),
        Some(Value::from(1_789_000_000))
    );
    assert_eq!(
        reading_spent(
            &reading(
                "[{\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": 1788631600}, {\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": null}]"
            ),
            done
        ),
        Some(Value::Null)
    );
    // a spent window whose reset went by is passed over; one beside it still counts
    assert_eq!(
        reading_spent(
            &reading(
                "[{\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": 1788000000}, {\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": 1788631600}]"
            ),
            done
        ),
        Some(Value::from(1_788_631_600))
    );
    // Seat nufix (REVIEW-nu NUR-N4): a spent window of another bucket (another model's), or one naming none, never
    // counts; the codex window beside it decides.
    assert_eq!(
        reading_spent(
            &reading(
                "[{\"bucket\": \"other\", \"used_percent\": 100, \"reset_at\": 1788631600}, {\"bucket\": \"premium\", \"used_percent\": 100, \"reset_at\": 1788631600}, {\"used_percent\": 100, \"reset_at\": 1788631600}, {\"bucket\": \"codex\", \"used_percent\": 20, \"reset_at\": 1788631600}]"
            ),
            done
        ),
        None
    );
    assert_eq!(
        reading_spent(
            &reading(
                "[{\"bucket\": \"other\", \"used_percent\": 100, \"reset_at\": 1789999999}, {\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": 1788631600}]"
            ),
            done
        ),
        Some(Value::from(1_788_631_600))
    );
    // nothing spent, no windows, damaged windows, wrong types, no reading
    for text in [
        "{\"available\": true, \"windows\": [{\"bucket\": \"codex\", \"used_percent\": 40, \"reset_at\": 1788631600}]}",
        "{\"available\": false, \"windows\": []}",
        "{\"available\": false}",
        "{\"available\": false, \"windows\": {\"bucket\": \"codex\", \"used_percent\": 100}}",
        "{\"available\": false, \"windows\": [5, null, \"x\", [100]]}",
        "{\"available\": false, \"windows\": [{\"bucket\": \"codex\", \"used_percent\": \"100\", \"reset_at\": 1788631600}]}",
        "{\"available\": false, \"windows\": [{\"bucket\": \"codex\", \"used_percent\": true, \"reset_at\": 1788631600}]}",
        "{\"available\": false, \"windows\": [{\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": \"soon\"}]}",
        "{\"available\": false, \"windows\": [{\"reset_at\": 1788631600}]}",
        "null",
        "[]",
        "\"spent\"",
    ] {
        assert_eq!(reading_spent(&json(text), done), None, "{text}");
    }
    // a huge reading: every window read, the spent one found
    let mut many: Vec<String> = (0..5000)
        .map(|_| {
            "{\"bucket\": \"codex\", \"used_percent\": 12, \"reset_at\": 1788631600}".to_owned()
        })
        .collect();
    many.push(
        "{\"bucket\": \"codex\", \"used_percent\": 100, \"reset_at\": 1788639999}".to_owned(),
    );
    assert_eq!(
        reading_spent(&reading(&format!("[{}]", many.join(","))), done),
        Some(Value::from(1_788_639_999))
    );
}

#[test]
fn a_corroborated_record_carries_its_mark_and_is_told_by_it() {
    let hint = corroborated_hint(&Value::from(1_788_631_600), "codex:primary");
    assert_eq!(hint.get("reset_at"), Some(&Value::from(1_788_631_600)));
    assert_eq!(
        hint.get("limit_type"),
        Some(&Value::from(
            format!("{CORROBORATED}codex:primary").as_str()
        ))
    );
    assert_eq!(hint.get("uncertain"), Some(&Value::Bool(true)));
    // a reset no number is the conservative poll
    for reset in ["null", "\"x\"", "true", "[1]"] {
        let hint = corroborated_hint(&json(reset), "300m");
        assert_eq!(hint.get("reset_at"), Some(&Value::Null), "{reset}");
    }
    let mut row = map("{\"category\": \"usage_limit\"}");
    row.insert("limit_type".into(), hint["limit_type"].clone());
    assert!(is_corroborated(&row));
    // a usage limit Codex named, any other category, a limit no word: not corroborated
    assert!(!is_corroborated(&map(
        "{\"category\": \"usage_limit\", \"limit_type\": \"codex:primary\"}"
    )));
    assert!(!is_corroborated(&map(
        "{\"category\": \"usage_limit\", \"limit_type\": \"codex:primary_hint\"}"
    )));
    assert!(!is_corroborated(&map(
        "{\"category\": \"unknown\", \"limit_type\": \"corroborated:codex:primary\"}"
    )));
    assert!(!is_corroborated(&map(
        "{\"category\": \"usage_limit\", \"limit_type\": null}"
    )));
    assert!(!is_corroborated(&map("{\"category\": \"usage_limit\"}")));
    assert!(!is_corroborated(&map("{}")));
}

#[test]
fn a_refusal_is_never_corroborated_as_a_limit() {
    for code in [
        "permissionDenied",
        "approvalRequired",
        "userCancelled",
        "requestAborted",
        "contentPolicy",
    ] {
        assert!(
            corroborable(&entry("unknown", &format!(r#""{code}""#))).is_none(),
            "{code}"
        );
    }
}
