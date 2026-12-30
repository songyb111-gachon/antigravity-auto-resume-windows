//! What the continuation of a wrap-up says about its switch, held to Python's answers (`golden/export_wrapped.py`).
mod fixtures;

use app_antigravity::switching::{RowState, is_verify_state};

#[test]
fn a_wrap_ups_switch_goes_as_its_continuation_went() {
    let cases = fixtures::read(include_str!("golden/wrapped.json"));
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 80);
    for case in cases {
        let row = match case["row_state"].as_str().unwrap() {
            "submitting" => RowState::Submitting,
            _ => RowState::Sent,
        };
        let (state, record) = row.wrapped(
            case["finished"].as_bool().unwrap(),
            case["reason"].as_str(),
            case["launching"].as_bool().unwrap(),
        );
        assert_eq!(
            state.map(RowState::as_str),
            case["new_state"].as_str(),
            "{case}"
        );
        assert_eq!(record, case["record_state"].as_str(), "{case}");
        assert!(record.is_none_or(is_verify_state));
    }
}
