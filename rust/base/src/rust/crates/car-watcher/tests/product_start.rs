//! A malformed request stops before any worker can run, even without the product check.
use car_machine::json::Value;
use car_watcher::api::{self, Watcher};

#[test]
fn stock_entry_checks_the_product_before_reading_a_request() {
    let refusal = Watcher::start(&Value::Null, api::null, "").err().unwrap();
    let expected = if car_config::names::ID == car_control::parts::codex::APP {
        api::Refused::BadRequest
    } else {
        api::Refused::WrongProduct
    };
    assert_eq!(refusal, expected);
}
