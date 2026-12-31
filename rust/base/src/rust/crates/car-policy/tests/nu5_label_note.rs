//! v0.6.27 beta.2 (seat nu-a2; NO-UPKEEP-PLAN NU5): the self-check note's `unknown_label` - the newest label of Codex's
//! this version does not know - as the two readers show it. With none (or a damaged one) the readers answer v0.6.26's,
//! four cells and nothing else; with a good one a fifth, `unknown_label`, of `{kind, word, count, engine, pointer}`.

use car_machine::json::{Map, Value, from_str};
use car_machine::vocab_gen::domain_public::SELF_CHECK_FORMAT;

fn note(label: &str) -> Value {
    from_str(&format!(
        "{{\"format\": \"{SELF_CHECK_FORMAT}\", \"started_at\": 5.0, \"blocked\": null, \"unknown_error\": null, \
         \"layout_untested\": null, \"updated_from\": \"0.6.26\"{label}}}"
    ))
    .expect("JSON")
}

fn labelled(label: &str) -> Value {
    note(&format!(", \"unknown_label\": {label}"))
}

/// Both readers, which must agree.
fn shown(value: &Value) -> Value {
    let started = Value::Float(5.0);
    let classify = car_policy::classify::selfcheck::self_check(value, &started).expect("classify");
    let settings = car_policy::settings::selfcheck::self_check(value, &started).expect("settings");
    assert_eq!(classify, settings, "the two readers disagree");
    classify
}

fn cells(shown: &Value) -> Vec<String> {
    match shown {
        Value::Object(map) => map
            .keys()
            .map(|key| key.as_str().unwrap_or_default().to_owned())
            .collect(),
        other => panic!("not an object: {other:?}"),
    }
}

fn label_of(shown: &Value) -> Map {
    match shown {
        Value::Object(map) => match map.get("unknown_label") {
            Some(Value::Object(found)) => found.clone(),
            other => panic!("no label: {other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_note_with_no_label_is_shown_as_v0_6_26_shows_it() {
    let found = shown(&note(""));
    assert_eq!(
        cells(&found),
        [
            "blocked",
            "unknown_error",
            "layout_untested",
            "updated_from"
        ]
    );
    // A note whose only cell is the label is shown, with the other four null.
    let only = shown(
        &from_str(&format!(
            "{{\"format\": \"{SELF_CHECK_FORMAT}\", \"started_at\": 5.0, \"unknown_label\": \
         {{\"kind\": \"originator\", \"word\": \"codex_next\", \"count\": 2}}}}"
        ))
        .unwrap(),
    );
    assert_eq!(
        cells(&only),
        [
            "blocked",
            "unknown_error",
            "layout_untested",
            "updated_from",
            "unknown_label"
        ]
    );
    // And none at all is no self-check.
    let nothing = from_str(&format!(
        "{{\"format\": \"{SELF_CHECK_FORMAT}\", \"started_at\": 5.0}}"
    ))
    .unwrap();
    assert_eq!(shown(&nothing), Value::Null);
}

#[test]
fn a_good_label_is_shown_with_its_kind_word_count_engine_and_pointer() {
    let found = shown(&labelled(
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": 3, \"engine\": \"0.160.2\", \"pointer\": true}",
    ));
    let label = label_of(&found);
    let names: Vec<&str> = label.keys().filter_map(|key| key.as_str()).collect();
    assert_eq!(names, ["kind", "word", "count", "engine", "pointer"]);
    assert_eq!(label.get("kind"), Some(&Value::from("thread_source")));
    assert_eq!(label.get("word"), Some(&Value::from("brand_new")));
    assert_eq!(label.get("count"), Some(&Value::from(3i64)));
    assert_eq!(label.get("engine"), Some(&Value::from("0.160.2")));
    assert_eq!(label.get("pointer"), Some(&Value::Bool(true)));
    // No engine and no pointer: null and false, never absent.
    let bare = label_of(&shown(&labelled(
        "{\"kind\": \"originator\", \"word\": \"other\", \"count\": 999999}",
    )));
    assert_eq!(bare.get("engine"), Some(&Value::Null));
    assert_eq!(bare.get("pointer"), Some(&Value::Bool(false)));
    assert_eq!(bare.get("count"), Some(&Value::from(999_999i64)));
}

#[test]
fn a_damaged_label_is_left_out_and_never_shown_in_part() {
    for damaged in [
        "null",
        "3",
        "\"brand_new\"",
        "[]",
        "{}",
        "{\"kind\": \"source\", \"word\": \"brand_new\", \"count\": 1}",
        "{\"kind\": \"thread_source\", \"word\": \"brand new\", \"count\": 1}",
        "{\"kind\": \"thread_source\", \"word\": \"\", \"count\": 1}",
        "{\"kind\": \"thread_source\", \"word\": \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\", \"count\": 1}",
        "{\"kind\": \"thread_source\", \"word\": \"<b>\", \"count\": 1}",
        "{\"kind\": \"thread_source\", \"word\": 7, \"count\": 1}",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": 0}",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": -1}",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": 1000000}",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": 1.0}",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": true}",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": \"3\"}",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\"}",
    ] {
        // The note still has "updated_from", so it is shown - but with no fifth cell.
        let found = shown(&labelled(damaged));
        assert_eq!(cells(&found).len(), 4, "{damaged}");
    }
    // A bad engine is dropped from a good label, never the label; a pointer that is no boolean says false.
    let label = label_of(&shown(&labelled(
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": 1, \"engine\": \"a b\", \"pointer\": \"yes\"}",
    )));
    assert_eq!(label.get("engine"), Some(&Value::Null));
    assert_eq!(label.get("pointer"), Some(&Value::Bool(false)));
}

#[test]
fn the_label_of_another_watchers_note_is_not_shown() {
    let other = from_str(&format!(
        "{{\"format\": \"{SELF_CHECK_FORMAT}\", \"started_at\": 6.0, \"unknown_label\": \
         {{\"kind\": \"originator\", \"word\": \"codex_next\", \"count\": 2}}}}"
    ))
    .unwrap();
    assert_eq!(shown(&other), Value::Null);
}
