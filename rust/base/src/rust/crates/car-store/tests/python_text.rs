//! Keep the exceptional stored JSON answers beside the request-file text differential.

use car_policy::classify::pyjson::{lenient, loads};

#[test]
fn exceptional_stored_json_keeps_its_reading() {
    let u = concat!('\\', "u");
    let given = format!(
        "{{\"a\":NaN,\"b\":\"{u}d800x\",\"c\":\"{u}d83d{u}de00\",\"d\":-Infinity,\"e\":\"NaN\"}}"
    );
    let wanted =
        format!("{{\"a\":[],\"b\":\"{u}fffdx\",\"c\":\"{u}d83d{u}de00\",\"d\":[],\"e\":\"NaN\"}}");
    assert_eq!(lenient(&given), wanted);
    assert!(loads(r#"{"consent":["WAIT","paused"],"x":NaN}"#).is_ok());
}
