//! Seat nufix (REVIEW-nu NUR-3; DECISIONS.md "REVIEW-nu's findings"): the limit type a corroborated failure is registered
//! with always fits the store's field - car-store `validate.rs` takes at most 160 code points, none below 32 nor 127 -
//! whatever the reading or the snapshot named; it is cut between whole characters, never inside one.

use car_machine::json::Value;
use car_policy::classify::failures::{CORROBORATED, LIMIT_TYPE_POINTS, corroborated_hint};

fn limit(hint: &car_machine::json::Map) -> String {
    match hint.get("limit_type") {
        Some(Value::Str(text)) => text.as_str().expect("text").to_owned(),
        other => panic!("{other:?}"),
    }
}

fn fits(text: &str) -> bool {
    text.chars().count() <= LIMIT_TYPE_POINTS
        && text
            .chars()
            .all(|each| each as u32 >= 32 && each as u32 != 127)
}

#[test]
fn a_long_reading_makes_a_limit_type_the_store_takes() {
    assert_eq!(LIMIT_TYPE_POINTS, 160);
    // 24 spent windows of distinct lengths, as car-codex `usage::parse_usage` joins them: 167 characters.
    let joined: Vec<String> = (0..24).map(|each| format!("{}m", 10_001 + each)).collect();
    let joined = joined.join(",");
    assert!(joined.len() + CORROBORATED.len() > LIMIT_TYPE_POINTS);
    let made = limit(&corroborated_hint(&Value::from(1_788_631_600), &joined));
    assert!(fits(&made), "{made}");
    assert_eq!(made.chars().count(), LIMIT_TYPE_POINTS);
    assert!(made.starts_with(CORROBORATED));
    assert!(format!("{CORROBORATED}{joined}").starts_with(&made));
    // A short one is untouched.
    assert_eq!(
        limit(&corroborated_hint(&Value::Null, "300m")),
        format!("{CORROBORATED}300m")
    );
    // Exactly at the bound, one under and one over.
    for extra in [0usize, 1, 2] {
        let text = "x".repeat(LIMIT_TYPE_POINTS - CORROBORATED.len() - 1 + extra);
        let made = limit(&corroborated_hint(&Value::Null, &text));
        assert!(fits(&made));
        assert_eq!(
            made.chars().count(),
            (CORROBORATED.len() + text.len()).min(LIMIT_TYPE_POINTS)
        );
    }
}

#[test]
fn it_is_cut_between_whole_characters_and_holds_no_control_character() {
    // Characters of two, three and four bytes across the bound: whole characters kept, none split.
    for wide in ["\u{00e9}", "\u{d55c}", "\u{1f600}"] {
        let text = wide.repeat(200);
        let made = limit(&corroborated_hint(&Value::Null, &text));
        assert!(fits(&made));
        assert_eq!(made.chars().count(), LIMIT_TYPE_POINTS);
        assert!(
            made[CORROBORATED.len()..]
                .chars()
                .all(|each| each.to_string() == wide)
        );
    }
    // A bucket name Codex wrote with control characters (the snapshot's `bucket:window`).
    let made = limit(&corroborated_hint(
        &Value::Null,
        "co\u{0}dex\u{1f}:\u{7f}primary\n",
    ));
    assert!(fits(&made), "{made:?}");
    assert_eq!(made, format!("{CORROBORATED}co?dex?:?primary?"));
    // Empty.
    assert_eq!(limit(&corroborated_hint(&Value::Null, "")), CORROBORATED);
}
