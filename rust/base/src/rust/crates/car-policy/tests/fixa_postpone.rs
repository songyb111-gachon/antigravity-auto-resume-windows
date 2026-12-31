//! F3 (AUDIT-v0628, seat fixa): a postponement whose time is an int a float cannot hold is refused as `invalid_time`,
//! where v0.6.26 raised OverflowError out of `postponement_problem`.

use car_machine::json::{Value, from_str};
use car_policy::classify::quiet::postponement_problem;

fn json(text: &str) -> Value {
    from_str(text).expect("json")
}

#[test]
fn a_postponement_time_a_float_cannot_hold_is_invalid_time() {
    let huge = json(&format!("1{}", "0".repeat(400)));
    let negative = json(&format!("-1{}", "0".repeat(400)));
    for until in [huge, negative] {
        assert_eq!(
            postponement_problem(&until, &Value::Float(100.0), &Value::Null),
            Ok(Some("invalid_time"))
        );
    }
    // What was refused as before: a text, a NaN, a time that is not later.
    assert_eq!(
        postponement_problem(&Value::from("200"), &Value::Float(100.0), &Value::Null),
        Ok(Some("invalid_time"))
    );
    assert_eq!(
        postponement_problem(&Value::Float(50.0), &Value::Float(100.0), &Value::Null),
        Ok(Some("not_later"))
    );
}
