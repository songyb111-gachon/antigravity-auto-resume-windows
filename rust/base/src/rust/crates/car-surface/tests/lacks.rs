use car_brand::names::lacks;
use car_machine::json::from_str;
use car_surface::popup::model::watcher_known_running;

#[test]
fn lacks_does_not_turn_the_watcher_light_off_for_a_stale_engine_overlay() {
    let status = from_str(r#"{"watcher_running":true}"#).unwrap();
    let row = from_str(r#"{"overlays":["engine_unavailable"]}"#).unwrap();
    assert_eq!(
        watcher_known_running(&status, Some(&[row])).unwrap(),
        lacks("engine")
    );
}

#[test]
fn lacks_keeps_old_codex_reasons_out_of_the_tray_and_notices() {
    for cause in [
        "app_server_unmatched",
        "app_server_unmatched:named_engine",
        "held_elsewhere",
        "locks_unread",
        "stale_database",
    ] {
        let detail = from_str(&format!(r#"{{"cause":"{cause}","count":2,"since":1}}"#))
            .unwrap()
            .into_object()
            .unwrap();
        for locale in ["en", "ko"] {
            if lacks("engine") {
                use car_machine::json::Value;
                let speech =
                    car_surface::speech::Speech::new(locale, &car_platform::localclock::Crt);
                let mut event = detail.clone();
                event.insert("now".into(), Value::from(61_i64));
                assert!(
                    car_surface::notifier::build(
                        &speech,
                        &Value::from("all_wait"),
                        &Value::Object(event),
                        &Value::Null,
                        false,
                        "default",
                        &Value::Array(Vec::new())
                    )
                    .unwrap()
                    .is_none()
                );
            }
            assert_eq!(
                car_surface::all_wait::line(locale, &detail, 61).is_some(),
                !lacks("engine"),
                "{cause}"
            );
        }
    }
}
