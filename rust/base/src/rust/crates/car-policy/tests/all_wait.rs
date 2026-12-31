use car_machine::json::{Value, from_str};
use car_policy::{classify, settings};

#[test]
fn all_wait_shows_only_the_active_public_cells() {
    for read in [
        classify::selfcheck::self_check,
        settings::selfcheck::self_check,
    ] {
        let view = |cause: &str, count: i32, ready: bool| {
            let note = from_str(&format!(r#"{{"format":"{}","started_at":1,"all_wait":{{"cause":"{cause}","count":{count},"since":10,"ready":{ready},"private":1}}}}"#, car_machine::vocab_gen::domain_public::SELF_CHECK_FORMAT)).unwrap();
            read(&note, &Value::from(1i64)).unwrap()
        };
        for bad in [
            view("app_server_unmatched", 2, false),
            view("free text", 1, true),
            view("app_server_unmatched", -1, true),
        ] {
            assert_eq!(bad, Value::Null);
        }
        let Value::Object(shown) = &view("app_server_unmatched", 2, true) else {
            panic!("missing shared cause")
        };
        assert_eq!(
            shown.get("all_wait"),
            Some(&from_str(r#"{"cause":"app_server_unmatched","count":2,"since":10}"#).unwrap())
        );
    }
}
