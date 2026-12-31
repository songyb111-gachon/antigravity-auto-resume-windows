#[path = "../build_support.rs"]
mod build_support;
#[path = "../src/catalog_data.rs"]
mod catalog_data;

use build_support::{lay_over, parse, render};

#[test]
fn malformed_catalogs_have_disk_reader_errors() {
    for bytes in [
        b"{".as_slice(),
        b"[]",
        b"{\"a\":1}",
        b"{\"a\":\"one\",\"a\":\"two\"}",
        b"\xef\xbb\xbf{}",
        b"\xff",
    ] {
        let expected = catalog_data::read_catalog("x.json", bytes).unwrap_err();
        assert_eq!(parse("x.json", bytes).unwrap_err(), expected);
    }
}

#[test]
fn missing_keys_and_placeholder_mismatches_are_refused() {
    let english = parse("en.json", br#"{"b":"{name}","a":"second"}"#).unwrap();
    for translated in [
        br#"{"b":"{name}"}"#.as_slice(),
        br#"{"b":"{name}","a":"other","extra":"no"}"#,
        br#"{"b":"{different}","a":"other"}"#,
    ] {
        let other = parse("ko.json", translated).unwrap();
        assert!(render(&[("en", english.clone()), ("ko", other)]).is_err());
    }
}

#[test]
fn both_file_order_and_lookup_order_are_compiled() {
    let english = parse("en.json", br#"{"b":"first","a":"second"}"#).unwrap();
    let other = parse("ko.json", br#"{"a":"other","b":"last"}"#).unwrap();
    let catalogs = [("en", english), ("ko", other)];
    let one = render(&catalogs).unwrap();
    assert_eq!(one, render(&catalogs).unwrap());
    assert!(one.contains(
        "static KEYS: CompiledTexts = CompiledTexts { blob: concat!(\n        \"b\", \"\\x00\",\n        \"a\", \"\\x00\",\n    ), offsets: &[0,2,4,]"
    ));
    assert!(one.contains(
        "keys: &[0,1,], values: CompiledTexts { blob: concat!(\n        \"first\", \"\\x00\",\n        \"second\", \"\\x00\",\n    ), offsets: &[0,6,13,] }, sorted: &[1,0,]"
    ));
    assert!(one.contains(
        "keys: &[1,0,], values: CompiledTexts { blob: concat!(\n        \"other\", \"\\x00\",\n        \"last\", \"\\x00\",\n    ), offsets: &[0,6,11,] }, sorted: &[0,1,]"
    ));
}

#[test]
fn catalog_strings_have_explicit_boundaries() {
    let english = parse(
        "en.json",
        br#"{"a":"Copy report","b":"Write again","c":"before\u00007"}"#,
    )
    .unwrap();
    let one = render(&[("en", english)]).unwrap();
    assert!(
        one.contains("        \"Copy report\", \"\\x00\",\n        \"Write again\", \"\\x00\",")
    );
    assert!(one.contains("        \"before\", \"\\x00\",\n        \"7\", \"\\x00\","));
    assert!(one.contains("offsets: &[0,12,24,33,]"));
}

#[test]
fn another_products_words_leave_no_sentence_of_codex_unnamed() {
    let base = r#"{"title":"Codex Auto Resume is ready","send":"Sent to Codex","goal":"A Codex goal","wait":"Waiting"}"#;
    let laid = |own: &str, left_out: &[&str]| {
        let mut words = parse("en.json", base.as_bytes()).unwrap();
        let own = parse("own.json", own.as_bytes()).unwrap();
        let foreign = lay_over(&mut words, &own, "Other Auto Resume", left_out);
        (words, foreign)
    };
    let (words, foreign) = laid(r#"{"send":"Sent to Other","new":"A pool"}"#, &["goal"]);
    assert_eq!(foreign, Vec::<String>::new());
    let read: Vec<_> = words.iter().map(|(k, v)| format!("{k}={v}")).collect();
    assert_eq!(
        read,
        [
            "title=Other Auto Resume is ready",
            "send=Sent to Other",
            "goal=A Codex goal",
            "wait=Waiting",
            "new=A pool"
        ]
    );
    assert_eq!(laid("{}", &["goal"]).1, ["send"]);
    // Its own sentence is held to the same rule.
    assert_eq!(
        laid(r#"{"send":"Sent","wait":"The rollout"}"#, &["goal"]).1,
        ["wait"]
    );
}
