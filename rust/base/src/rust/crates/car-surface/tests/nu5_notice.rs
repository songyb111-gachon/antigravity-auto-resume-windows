//! v0.6.27 beta.2 (seat nu-a2; NO-UPKEEP-PLAN NU5): the watcher's one notice that Codex marks some conversations in a way
//! this version does not know - its title, body and button in each language, and the details it refuses.

use car_machine::json::{Value, from_str};
use car_platform::localclock::Crt;
use car_surface::notifier;
use car_surface::speech::Speech;

fn built(locale: &str, detail: &str) -> Result<Option<notifier::Notice>, &'static str> {
    let speech = Speech::new(locale, &Crt);
    notifier::build(
        &speech,
        &Value::from("unknown_label"),
        &from_str(detail).expect("JSON"),
        &Value::Null,
        false,
        "default",
        &Value::Array(Vec::new()),
    )
}

const DETAIL: &str = "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": 2, \"engine\": \"0.160.2\", \"pointer\": false}";

#[test]
fn the_notice_has_the_diagnostics_title_the_line_as_its_body_and_a_button_to_that_page_in_every_language()
 {
    for locale in car_words::l10n::LOCALES {
        for pointer in [false, true] {
            let detail = DETAIL.replace("false", if pointer { "true" } else { "false" });
            let notice = built(locale, &detail).expect("built").expect("announced");
            assert_eq!(notice.kind, "unknown_label");
            assert_eq!(notice.status, "attention");
            assert_eq!(notice.locale, *locale);
            let title = car_words::l10n::text("nav.diagnostics", locale, &[]).expect("a title");
            assert_eq!(notice.title, Value::from(title.as_str()), "{locale}");
            let line =
                car_words::beta::label_text(locale, "thread_source", "brand_new", 2, pointer);
            assert_eq!(notice.origin, Value::from(line.as_str()), "{locale}");
            let page = notifier::notice_page(&notice.kind, &notice.actions);
            assert_eq!(page, "diagnostics", "{locale}");
            assert_eq!(notice.actions.len(), 1, "{locale}");
            assert!(!notice.stays, "a kind no person chose to keep on screen");
        }
    }
}

#[test]
fn only_a_kind_and_a_plain_word_and_a_count_make_a_notice() {
    for damaged in [
        "{}",
        "null",
        "[]",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\"}",
        "{\"kind\": \"source\", \"word\": \"brand_new\", \"count\": 2}",
        "{\"kind\": \"thread_source\", \"word\": \"brand new\", \"count\": 2}",
        "{\"kind\": \"thread_source\", \"word\": \"\", \"count\": 2}",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": 0}",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": 1000000}",
        "{\"kind\": \"thread_source\", \"word\": \"brand_new\", \"count\": \"2\"}",
        "{\"kind\": 1, \"word\": \"brand_new\", \"count\": 2}",
        "{\"kind\": \"thread_source\", \"word\": \"<script>\", \"count\": 2}",
    ] {
        assert!(built("en", damaged).is_err(), "{damaged}");
    }
    // A pointer that is no boolean is false.
    let notice = built("en", &DETAIL.replace("false", "\"yes\""))
        .unwrap()
        .unwrap();
    assert!(!match &notice.origin {
        Value::Str(text) => text.as_str().unwrap_or_default().contains("Advanced"),
        _ => true,
    });
}

#[test]
fn no_other_notice_of_the_reference_changes_status_or_name() {
    // The reference's STATUS table is whole and in its order; the beta's notice is beside it.
    let names: Vec<&str> = notifier::statuses().iter().map(|(name, _)| *name).collect();
    assert!(!names.contains(&"unknown_label"));
    assert_eq!(notifier::status_of("unknown_label"), Some("attention"));
    assert_eq!(notifier::status_of("python_returned"), Some("paused"));
}
