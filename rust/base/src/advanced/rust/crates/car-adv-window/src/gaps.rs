//! What tests/test_history_timeline.py held of the advanced C# window (ledger LED4).
use crate::{
    lists::State,
    model::*,
    tests::{english, map},
};
use car_machine::json::Value;
use car_surface::wire::PendingRow;
use car_window::{data::Data, display::number};

#[path = "../../../../../rust/crates/car-window/src/display/scan_gaps.rs"]
mod scan;

/// tests/test_rtl_values_kept.py (ledger LED4): no date goes bare into this window's cells or sentences.
#[test]
fn no_date_goes_bare_into_an_advanced_cell_or_sentence() {
    let (read, bare) = scan::scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    assert!(bare.is_empty(), "{bare:#?}");
    assert!(read > 15, "the window's dates were not read: {read}");
}

#[test]
fn a_joined_row_carries_its_two_times() {
    let mut s = State {
        c: Catalog {
            words: english(),
            locale: "en".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    s.prompts = map(
        r#"{"prompts":[{"completed":true,"reason":"delivered","due_at":1799828000,"finished_at":1799828030,"prompt_id":5}],"steers":[{"steer_id":8,"created_at":1799828100,"finished_at":1799828160,"state":"accepted","words":"go"}]}"#,
    );
    s.rebuild(&Data::default());
    let row = |key: &str| {
        s.history
            .iter()
            .filter_map(|r| PendingRow::read(Value::Object(r.clone())))
            .map(|r| r.record().to_row().clone())
            .find(|m| get(m, "row_key") == key)
            .unwrap()
    };
    let times = |m: &car_machine::json::Map| (number(m, "detected_at"), number(m, "outcome_at"));
    let done = row("done 5");
    assert_eq!(get(&done, "row_kind"), "message_done");
    assert_eq!(
        times(&done),
        (1799828000., 1799828030.),
        "due, then delivered"
    );
    assert_eq!(times(&row("steer 8")), (1799828100., 1799828160.));
}
