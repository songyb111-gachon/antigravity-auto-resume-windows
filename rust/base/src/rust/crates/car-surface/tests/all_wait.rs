use car_machine::json::{Value, from_str};
use car_platform::localclock::Crt;
use car_surface::notifier;
use car_surface::speech::Speech;

fn built(locale: &str, detail: &str) -> Result<Option<notifier::Notice>, &'static str> {
    let speech = Speech::new(locale, &Crt);
    notifier::build(
        &speech,
        &Value::from("all_wait"),
        &from_str(detail).expect("JSON"),
        &Value::Null,
        false,
        "default",
        &Value::Array(Vec::new()),
    )
}

#[test]
fn all_wait_is_one_localized_diagnostic_in_every_catalog() {
    use car_words::l10n::{LOCALES, embedded, text};
    assert_eq!(LOCALES.len(), 22);
    for locale in LOCALES {
        for (cause, key, count) in [
            ("app_server_unmatched", "why.app_server_unmatched", 3),
            ("conversation_unreadable", "pending.unavailable", 1),
            ("history_unreadable", "selfcheck.history_unreadable", 0),
        ] {
            let json = format!(r#"{{"cause":"{cause}","count":{count},"since":1,"now":1801}}"#);
            let notice = built(locale, &json)
                .unwrap()
                .expect("missing all-wait notice");
            assert_eq!(notice.status, "attention");
            assert_eq!(
                notifier::notice_page(&notice.kind, &notice.actions),
                "diagnostics"
            );
            let say = |k: &str, n: i64| {
                text(k, locale, &[("n", embedded(&Value::from(n), locale))]).unwrap()
            };
            let summary = if cause == "conversation_unreadable" {
                let name = say("pending.col_conversation", 0);
                format!("{name} · {}", embedded(&Value::from(count), locale))
            } else if count == 0 {
                say("activity.attention", 0)
            } else {
                say("tray.waiting", count)
            };
            let line = [summary, say("time.minutes", 30), say(key, 0)].join(" \u{b7} ");
            assert_eq!(notice.origin, Value::from(line), "{locale}");
        }
    }
    for bad in [r#"{}"#, r#"{"cause":"text","count":1,"since":0,"now":1}"#] {
        assert!(built("en", bad).is_err());
    }
}
