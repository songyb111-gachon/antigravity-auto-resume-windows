//! The public setting is optional and must never inherit a truthy string.
use car_machine::json::Value;
use car_policy::settings;

#[test]
fn agent_threads_are_optional() {
    let name = "allow_agent_created_threads";
    if car_machine::app::ids::ProductId::THIS != car_machine::app::ids::ProductId::Codex {
        assert!(settings::field_named(name).is_none());
        assert!(!settings::defaults().contains_key(name));
        return;
    }
    assert_eq!(settings::defaults()[name], Value::Bool(false));
    let fields = settings::schema::describe(&|| "en".into());
    let mut found = fields
        .into_iter()
        .map(|field| field.into_object().unwrap())
        .filter(|field| field["name"] == Value::from(name));
    let field = found.next().unwrap();
    assert!(found.next().is_none());
    assert_eq!(field["type"], Value::from("boolean"));
    assert_eq!(field["default"], Value::Bool(false));
    assert_eq!(field["group"], Value::from("limits"));
}
