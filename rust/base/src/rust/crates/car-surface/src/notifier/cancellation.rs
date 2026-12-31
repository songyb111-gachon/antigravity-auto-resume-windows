//! The same receipt for a card click and for a later click in Windows history.
use super::*;

pub fn requested(effects: Option<&Value>) -> bool {
    matches!(effects, Some(Value::Object(map))
        if map.values().any(|v| pyval::is(v, "cancel_requested")))
}

pub fn build_cancelled(speech: &Speech, thread_id: &Value, stay: &Value) -> Py<Notice> {
    receipt(speech, thread_id, stay, false)
}

pub fn receipt(speech: &Speech, thread_id: &Value, stay: &Value, requested: bool) -> Py<Notice> {
    let mut content = notify::cancelled_content(speech, thread_id)?;
    if requested {
        content.insert(
            "title".into(),
            speech.text("event.cancel_requested", &[])?.into(),
        );
        content.shift_remove("extra");
    }
    let found = notice(
        speech,
        "cancelled",
        &content,
        thread_id.clone(),
        None,
        None,
        None,
    )?;
    with_click(found, DEFAULT_CLICK, stay)
}

#[test]
fn late_cancellation_announces_only_what_was_recorded() {
    use super::*;
    use crate::{
        seam::{CardControl, Raised},
        speech::Speech,
    };
    use std::cell::RefCell;
    struct Buttons(&'static str);
    impl CardControl for Buttons {
        fn cancel_interruption(&self, _: &str, _: &str) -> Result<Value, Raised> {
            let effect = if self.0 == "waiting_retry" {
                "cancelled"
            } else {
                "cancel_requested"
            };
            Ok(crate::py::object([
                ("thread_id", "example".into()),
                ("state", self.0.into()),
                ("effects", crate::py::object([("example", effect.into())])),
            ]))
        }
        fn stop_power_countdown(&self, _: &str, _: &str) -> Result<Value, Raised> {
            unreachable!()
        }
    }
    let uri = Value::from(crate::notice_uris::cancel_uri(&Value::from("a".repeat(64))));
    for locale in car_words::l10n::LOCALES {
        let speech = Speech::new(locale, &car_platform::localclock::Crt);
        for state in ["waiting_retry", "queued", "turn_started"] {
            let found = RefCell::new(None);
            let with = Activation {
                control: Some(&Buttons(state)),
                announce: Some(&|n| {
                    found.replace(Some(n));
                    Ok(())
                }),
                open_dashboard: None,
                open_link: None,
                open_chat: None,
                log: None,
                stay: Value::Array(vec![]),
            };
            assert_eq!(activate(&speech, &uri, &with).unwrap(), "cancelled");
            let notice = found.into_inner().unwrap();
            if state == "waiting_retry" {
                assert_eq!(
                    notice.title,
                    Value::from(speech.message("toast_cancelled_title").unwrap())
                );
            } else {
                assert_eq!(
                    notice.title,
                    Value::from(speech.text("event.cancel_requested", &[]).unwrap())
                );
                assert!(!notice.toast_content().unwrap().contains_key("extra"));
            }
        }
    }
}
