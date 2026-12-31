use super::*;

#[test]
fn product_contract_pool_groups() {
    let [a, b, ..] = car_machine::domain::profiles::THIS.pools else {
        return;
    };
    let raw = r#"[{"bucket":"B","window_minutes":300,"used_percent":93,"reset_at":400},{"bucket":"A","window_minutes":300,"used_percent":47,"reset_at":220},{"bucket":"B","window_minutes":10080,"used_percent":13,"reset_at":170}]"#.replace("A", a).replace("B", b);
    let windows = car_machine::json::from_str(&raw).unwrap();
    let status = Value::Object(obj(vec![(
        "watcher",
        Value::Object(obj(vec![(
            "usage",
            Value::Object(obj(vec![("windows", windows), ("read_at", 70.into())])),
        )])),
    )]));
    let answer = usage(&status, 100.);
    let pools = rows(&answer, "pools");
    assert_eq!(pools.len(), 2, "{answer:?}");
    assert_eq!(get(&pools[0], "pool"), &Value::from(*a));
    assert_eq!(get(&pools[0], "weekly"), &Value::Null);
    assert_eq!(get(&pools[0], "reset_at"), &220.into());
    assert_eq!(get(&pools[1], "weekly"), &13.into());
    assert_eq!(get(&pools[1], "reset_at"), &170.into());
    let result = Value::Object(obj(vec![("usage", answer)]));
    let lines = lines(&result, 100., "en");
    for pool in [a, b] {
        let label = car_words::l10n::text(&format!("usage.pool.{pool}"), "en", &[])
            .unwrap_or_else(|| pool.to_string());
        assert!(
            lines.iter().any(|line| line.starts_with(&label)),
            "{lines:?}"
        );
    }
    assert_eq!(get(&usage(&Value::Null, 0.), "read"), &Value::Bool(false));
}
