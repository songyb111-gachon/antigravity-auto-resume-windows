//! Read the actual product's status words through the shared surface models.
use car_machine::json::{self, Map, Value};
use car_surface::{popup, wire::Reply};
use car_window::{data::{Data, Read}, hero::Hero};
use car_words::l10n;

pub fn product_reasons() {
    let status = r#"{"watcher_running":true,"enabled":true,"pending":1}"#;
    let snapshot = json::from_str(status).unwrap();
    for (reason, window_key, light) in [
        ("engine_unavailable", "status.recovery_idle", "idle"),
        ("app_server_unmatched", "overlay.app_server_unmatched", "attention"),
    ] {
        let rows = format!(r#"[{{"state":"waiting_retry","category":"usage_limit","code":"scheduled","eligible_at":110,"overlays":["{reason}"]}}]"#);
        let Value::Array(ref pending) = json::from_str(&rows).unwrap() else { panic!() };
        let text = format!(
            r#"{{"ok":true,"status":{status},"pending":{rows},"history":[],"week":{{}}}}"#
        );
        let mut data = Data::new();
        data.complete(Read::Dashboard, Ok(Reply::read(json::from_str(&text).unwrap()).unwrap()), 0);
        assert!(popup::model::shown_overlay(reason));
        let activity = popup::model::activity(&snapshot, Some(pending), &100.into()).unwrap();
        assert_eq!(activity, "attention");
        assert_eq!(popup::model::light_for(&snapshot, activity, Some(pending)).unwrap(), light);
        for locale in l10n::available() {
            let word = l10n::text(window_key, locale, &[]).unwrap();
            assert!(!word.is_empty());
            let hero = Hero::read(locale, &data, 100.);
            assert_eq!(hero.light.name(), light);
            assert!(hero.detail.contains(&word), "{locale} {reason}");
            let catalog: Map = l10n::catalog(locale).into_iter()
                .map(|(key, value)| (key.into(), value.into())).collect();
            let popup_word = popup::words::say(&catalog, "activity.attention", &[]);
            assert_eq!(popup_word, l10n::text("activity.attention", locale, &[]).unwrap());
            assert!(!popup_word.is_empty());
            if reason == "app_server_unmatched" {
                let task = popup::model::task_item(
                    pending.first().unwrap(), &catalog, &100.into(), &str::to_owned,
                ).unwrap();
                assert_eq!(task.get("status"), Some(&Value::from(word)));
            }
            // The tray uses a count of unmatched waiting rows, or the
            // attention verdict from the popup when the watcher is unavailable.
            let tray = json::from_str(if reason == "engine_unavailable" {
                r#"{"waiting":1}"#
            } else {
                r#"{"waiting":1,"unmatched":1}"#
            }).unwrap();
            assert_eq!(car_tray::words::light(&tray, 100., reason == "engine_unavailable"), "attention");
            let tip = car_tray::words::parts(&tray, &Value::Object(catalog), 100., "standard");
            let waiting = l10n::text("tray.waiting", locale, &[("n", "1".into())]).unwrap();
            assert!(tip.joined().contains(&waiting), "{locale} {reason}");
        }
    }
}
