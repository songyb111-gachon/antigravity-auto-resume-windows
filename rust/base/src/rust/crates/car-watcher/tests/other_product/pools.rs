#[test]
fn product_contract_record_keeps_the_blocked_pool() {
    if car_store::SCHEMA_VERSION != 6 {
        return;
    }
    let Some((start, parts)) = program("product_contract_record_keeps_the_blocked_pool") else {
        return;
    };
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    let options = Register {
        pools: ["gemini".into(), "claude_gpt".into()],
        ..Register::default()
    };
    store.register(&waiting(), 100.0, &options).unwrap();
    drop(store);
    let control = control_of(&app, parts);
    let listed = control.list_pending(false, None).unwrap();
    assert_eq!(at(&listed[0], "blocked_pool"), &Value::from("claude_gpt"));
}

#[test]
fn product_contract_warning_names_only_a_known_pool() {
    use car_policy::plug::Answer;
    use car_surface::{notifier, speech::Speech};
    use car_watcher::plugnotices::PlugNotices;
    let speech = Speech::new("en", &car_platform::localclock::Crt);
    for bucket in ["gemini", "claude_gpt", "other"] {
        let raw = r#"{"meter":{"notices":[{"key":"a","bucket":"POOL","window_minutes":300,"used_percent":93}]}}"#;
        let item = car_machine::json::from_str(&raw.replace("POOL", bucket)).unwrap();
        let mut seen = false;
        PlugNotices::new()
            .edition_notices(&Answer::Is(item), &mut |event, detail| {
                seen = true;
                if car_store::SCHEMA_VERSION == 6 && bucket != "other" {
                    assert_eq!(detail.get("bucket"), Some(&Value::from(bucket)));
                    let made = notifier::build(
                        &speech,
                        &Value::from(event),
                        &Value::Object(detail),
                        &Value::Null,
                        false,
                        "page",
                        &Value::Array(vec![]),
                    )
                    .unwrap()
                    .unwrap();
                    let label = speech
                        .text(&format!("usage.pool.{bucket}"), &[])
                        .unwrap_or_else(|_| bucket.into());
                    assert!(
                        car_machine::pytext::py_str(&made.origin).contains(&label),
                        "{:?}",
                        made.origin
                    );
                } else {
                    assert!(!detail.contains_key("bucket"));
                }
                Ok(())
            })
            .unwrap();
        assert!(seen);
    }
}
