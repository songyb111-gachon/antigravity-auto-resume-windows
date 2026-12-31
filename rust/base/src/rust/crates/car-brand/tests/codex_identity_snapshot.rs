//! Every string in the compiled descriptor, including the two different line endings.
use car_brand::names::CODEX;
use std::fmt::Write;

#[test]
fn all_published_names() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let mut actual = String::new();
    for (key, value) in CODEX.entries() {
        writeln!(actual, "{key}\t{value:?}").unwrap();
    }
    assert_eq!(actual, include_str!("data/codex.tsv"));
}
