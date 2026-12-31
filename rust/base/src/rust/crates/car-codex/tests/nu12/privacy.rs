use super::*;
use car_machine::compat::loads;

#[test]
fn no_surrounding_words_in_reduced_json_or_debug() {
    let marker = "[codex-auto-resume:0123456789abcdef]";
    let msg=loads(&format!(r#"{{"id":"00000000-0000-7000-8000-000000000003","type":"userMessage","clientId":null,"content":[{{"type":"text","text":"private-iris-3793{marker} private-iris-3793 {marker}"}},{{"type":"image","url":"private-iris-3793"}}],"extra":"private-iris-3793"}}"#)).unwrap().into_object().unwrap();
    let reduced = user(&msg).unwrap();
    assert!(!format!("{reduced:?}").contains("private-iris-3793"));
    assert_eq!(crate::payload::checked_copies(&reduced, marker).unwrap(), 2);
}

#[test]
fn bad_content_cannot_be_taken_for_no_marker() {
    let msg=loads(r#"{"id":"00000000-0000-7000-8000-000000000003","type":"userMessage","clientId":null,"content":[{"type":"text","text":null}]}"#).unwrap().into_object().unwrap();
    assert!(user(&msg).is_err());
}
