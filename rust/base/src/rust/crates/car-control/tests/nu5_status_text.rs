//! v0.6.27 beta.2 (seat nu-a2; NO-UPKEEP-PLAN NU5): the status reply's self-check says a label of Codex's this version
//! does not know as a sentence in the interface language, in its `text`; a self-check with none is left as it is.

use car_control::status::worded_in;
use car_machine::json::{Value, from_str};

fn check(text: &str) -> Value {
    from_str(text).expect("JSON")
}

#[test]
fn a_label_gets_its_sentence_in_each_language_and_nothing_else_changes() {
    let before = check(
        "{\"blocked\": null, \"unknown_error\": null, \"layout_untested\": null, \"updated_from\": null, \
         \"unknown_label\": {\"kind\": \"originator\", \"word\": \"codex_next\", \"count\": 7, \"engine\": \"0.160.2\", \"pointer\": false}}",
    );
    for locale in car_words::l10n::LOCALES {
        let after = worded_in(before.clone(), locale);
        let Value::Object(map) = &after else { panic!() };
        let Some(Value::Object(label)) = map.get("unknown_label") else {
            panic!()
        };
        let names: Vec<&str> = label.keys().filter_map(|key| key.as_str()).collect();
        assert_eq!(
            names,
            ["kind", "word", "count", "engine", "pointer", "text"],
            "{locale}"
        );
        let said = car_words::beta::label_text(locale, "originator", "codex_next", 7, false);
        assert_eq!(
            label.get("text"),
            Some(&Value::from(said.as_str())),
            "{locale}"
        );
        // The four cells of v0.6.26 are untouched.
        for name in [
            "blocked",
            "unknown_error",
            "layout_untested",
            "updated_from",
        ] {
            assert_eq!(map.get(name), Some(&Value::Null), "{name}");
        }
    }
}

#[test]
fn the_pointer_form_is_said_where_the_note_says_the_edition_has_a_way_to_take_them_up() {
    let before = check(
        "{\"unknown_label\": {\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": 1, \"engine\": null, \"pointer\": true}}",
    );
    let Value::Object(map) = &worded_in(before, "en") else {
        panic!()
    };
    let Some(Value::Object(label)) = map.get("unknown_label") else {
        panic!()
    };
    let Some(Value::Str(text)) = label.get("text") else {
        panic!()
    };
    assert!(text.as_str().unwrap().contains("turn on"), "{text:?}");
}

#[test]
fn a_self_check_with_no_label_or_none_at_all_is_not_touched() {
    for text in [
        "null",
        "{\"blocked\": null, \"unknown_error\": null, \"layout_untested\": \"0.1\", \"updated_from\": null}",
        "{\"unknown_label\": null}",
        "{\"unknown_label\": 3}",
    ] {
        let value = check(text);
        assert_eq!(worded_in(value.clone(), "ko"), value, "{text}");
    }
}
