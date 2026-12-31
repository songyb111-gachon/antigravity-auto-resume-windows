//! v0.6.27 beta.2 (seat nu-a2; NO-UPKEEP-PLAN NU5): the advanced edition's line for a label of Codex's this version does
//! not know points to the capability that takes such conversations up (`every_conversation`), by the name its own
//! catalog gives it in the same language - the standard crate holds the sentence, so this holds the two together.

use std::path::PathBuf;

fn word(locale: &str, key: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/codex_auto_resume_advanced/locales")
        .join(format!("{locale}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
    match &car_machine::json::from_str(&text).expect("a catalog") {
        car_machine::json::Value::Object(map) => match map.get(key) {
            Some(car_machine::json::Value::Str(name)) => name.as_str().expect("text").to_owned(),
            other => panic!("{locale}: {other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_pointer_line_names_the_capability_as_its_own_catalog_does_in_every_language() {
    for locale in car_words::l10n::LOCALES {
        let name = word(locale, "name.every_conversation");
        let pointer = car_words::beta::label_text(locale, "originator", "codex_next", 2, true);
        assert!(pointer.contains(&name), "{locale}: {pointer}");
        let standard = car_words::beta::label_text(locale, "originator", "codex_next", 2, false);
        assert!(!standard.contains(&name), "{locale}: {standard}");
    }
}

#[test]
fn the_english_statements_name_the_exceptions() {
    let queue = word("en", "statement.prompt_queue.does");
    assert!(queue.contains("delivered on this PC") && queue.contains("could not be confirmed"));
    let every = word("en", "statement.every_conversation.does");
    assert!(every.contains("input box") && every.contains("both editions"));
    let api = word("en", "statement.local_api.does");
    assert!(api.contains("localhost") && api.contains("local network"));
    assert!(api.contains("pause recovery") && api.contains("cancel"));
}
