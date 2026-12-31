use car_machine::domain::usage;
use car_machine::json::Value;

#[test]
fn the_heartbeat_keeps_both_pools_and_refuses_foreign_buckets() {
    let product = include!("../../car-brand/src/product.in");
    if product.id != "antigravity" {
        return;
    }
    let raw = r#"[{"bucket":"gemini","window":"primary","used_percent":7,"window_minutes":300,"reset_at":null},{"bucket":"claude_gpt","window":"secondary","used_percent":100,"window_minutes":10080,"reset_at":1800000000}]"#;
    let windows = usage::decode(&Value::from(raw)).unwrap().unwrap();
    assert_eq!(
        usage::encode(&Value::Array(windows)).unwrap().as_deref(),
        Some(raw)
    );
    for bad in ["unknown", "codex", "premium", "other"] {
        assert_eq!(
            usage::decode(&Value::from(raw.replace("gemini", bad).as_str())).unwrap(),
            None
        );
    }
}
