use car_codex::appserver::AddAnswer;
use car_codex::system::object;
use car_codex::transport::add_receipt;
use car_machine::json::Value;

#[test]
fn a_non_integer_method_error_does_not_prove_the_add_was_refused() {
    let error = |code| add_receipt(AddAnswer::Error(object(vec![("code", code)])));
    let refused = error(Value::from(-32601i64));
    assert_eq!(refused.get("outcome"), Some(&"not_started".into()));

    let uncertain = error(Value::Float(-32601.0));
    assert_eq!(uncertain.get("outcome"), Some(&"unknown".into()));
    assert_eq!(
        uncertain.get("error_code"),
        Some(&"queue_result_unknown".into())
    );
}
