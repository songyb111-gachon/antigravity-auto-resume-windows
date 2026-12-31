//! Rust twin of what seat amend dropped from tests/test_continuation.py on the Rust core (tests/tag_amendments.json
//! class W-d; DECISIONS.md "Two maintainer answers", 2026-12-01): WatcherSendsTheConfiguredMessageTests
//! `test_a_failure_building_the_text_falls_back_and_is_logged` and `test_the_text_is_decided_before_anything_is_claimed`
//! make `continuation.for_settings` (and then `build`) raise by patching them; no setting or record makes either fail
//! on either core, so no input reaches the fallback on the Rust side. Held here, on car-engine's own source and
//! car-policy's builder: the text is decided before the claim (`continuation_for` ahead of `reserve_ledgered`); a
//! failure of it logs `continuation_text_fallback` and sends the standard text of the record's category in the default
//! language and style; a failure of that too leaves by `?`, before the claim, so the record is merely waiting.

use car_machine::json::Value;
use car_policy::classify::continuation::{DEFAULT_STYLE, build};

fn dispatch_source() -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("dispatch.rs"),
    )
    .expect("car-engine's dispatch.rs")
}

#[test]
fn the_text_is_decided_before_the_claim_and_a_failure_falls_back_logged() {
    let source = dispatch_source();
    let decided = source
        .find("let message = match self.continuation_for(")
        .expect("the text is decided once");
    let claimed = source
        .find("self.store.reserve_ledgered(")
        .expect("the claim");
    assert!(decided < claimed, "the text is decided before the claim");
    let arm = &source[decided..claimed];
    let failed = arm
        .find("Err(_) => {")
        .expect("a failure building it is caught");
    let logged = arm
        .find("\"continuation_text_fallback\"")
        .expect("and logged");
    let fallback = arm
        .find("continuation::build(")
        .expect("and the standard text built instead");
    assert!(failed < logged && logged < fallback);
    let call = &arm[fallback..];
    let end = call
        .find(")?")
        .expect("a failure of the fallback too leaves before the claim");
    let call = &call[..end + 2];
    assert!(call.contains("car_words::l10n::DEFAULT"), "{call}");
    assert!(call.contains("continuation::DEFAULT_STYLE"), "{call}");
    assert_eq!(
        call.matches("&Value::Null").count(),
        2,
        "no custom text, no metadata: {call}"
    );
}

#[test]
fn the_fallback_is_the_standard_text_of_the_category() {
    let sent = build(
        &Value::from("usage_limit"),
        car_words::l10n::DEFAULT,
        &Value::from(DEFAULT_STYLE),
        &Value::Null,
        &Value::Null,
    )
    .expect("the fallback is built");
    let standard = car_words::l10n::text("continuation.standard.usage_limit", "en", &[])
        .expect("the catalog's text");
    assert_eq!(car_words::l10n::DEFAULT, "en");
    let head = standard.split('{').next().unwrap();
    assert!(!head.is_empty());
    assert!(sent.starts_with(head), "{sent:?} / {standard:?}");
}
