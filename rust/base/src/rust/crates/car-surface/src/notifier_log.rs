use super::*;
use car_brand::names::APP;
use car_platform::localclock::Crt;
use std::cell::RefCell;

#[test]
fn product_notification_log() {
    let id = "01234567-89ab-4cde-8012-3456789abcde";
    let uri = Value::from(codex_thread_uri(&Value::from(id)).unwrap());
    for (answer, expected) in [
        (
            Ok(Value::Bool(true)),
            format!("thread {id}: {APP} opened from a notification card"),
        ),
        (
            Ok(Value::Bool(false)),
            format!("notification card: {APP} could not be opened"),
        ),
        (
            Err(Raised::new("Error")),
            format!("notification card: opening {APP} failed (Error)"),
        ),
    ] {
        let lines = RefCell::new(Vec::new());
        let with = Activation {
            control: None,
            open_dashboard: None,
            announce: None,
            log: Some(&|line| {
                lines.borrow_mut().push(line.to_owned());
                Ok(())
            }),
            open_link: Some(&|_| answer.clone()),
            stay: Value::Null,
            open_chat: None,
        };
        activate(&Speech::new("en", &Crt), &uri, &with).unwrap();
        assert_eq!(lines.into_inner(), [expected]);
    }
}
