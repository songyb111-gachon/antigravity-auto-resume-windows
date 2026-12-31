use std::path::Path;

use car_machine::json::{Map, Options, Value, to_string};
use car_machine::lax::Lax;
use car_machine::vocab_gen::domain_vocabulary::FailureCategory;
use car_policy::settings::{self, Settings, os::Os};

struct Plain;
impl Os for Plain {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
    fn is_junction(&self, _: &Path) -> bool {
        false
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        Ok(text.to_vec())
    }
}

fn wire(map: Map) -> String {
    to_string(&Value::Object(map), &Options::wire()).unwrap()
}

#[test]
fn only_a_boolean_can_enable_agent_threads() {
    let name = "allow_agent_created_threads";
    for raw in [
        Value::from("true"),
        Value::from(1),
        Value::Null,
        Value::Bool(true),
    ] {
        let expected = Value::Bool(raw == Value::Bool(true));
        let input = Value::Object(Map::from([(name.into(), raw)]));
        let settings = Settings::read(&Plain, &input);
        if car_machine::app::ids::ProductId::THIS == car_machine::app::ids::ProductId::Codex {
            assert_eq!(settings.allow_agent_created_threads().to_value(), expected);
        } else {
            assert_eq!(
                settings.allow_agent_created_threads().to_value(),
                Value::Null
            );
        }
    }
}

#[test]
fn typed_round_trip_preserves_coercion_and_order() {
    let odd = [
        Value::Null,
        Value::Bool(false),
        Value::Bool(true),
        Value::from(-1),
        Value::from(5),
        Value::Float(0.5),
        Value::Float(f64::NAN),
        Value::from(""),
        Value::from("dark"),
        Value::Array(vec![Value::from("x")]),
        Value::Object(Map::new()),
    ];
    for field in settings::FIELDS {
        for raw in &odd {
            let mut input = Map::new();
            input.insert(field.name.into(), raw.clone());
            input.insert("unknown_setting".into(), Value::Bool(true));
            let input = Value::Object(input);
            let typed = Settings::read(&Plain, &input);
            let coerced = settings::coerce(&Plain, &input);
            assert_eq!(
                wire(typed.to_map()),
                wire(coerced.clone()),
                "{}",
                field.name
            );
            assert!(!typed.to_map().contains_key("unknown_setting"));
            assert_eq!(
                typed.observe_only().to_value(),
                coerced.get("observe_only").unwrap().clone()
            );
            assert_eq!(
                typed.notifications().to_value(),
                coerced.get("notifications").unwrap().clone()
            );
            assert_eq!(
                typed.codex_exe().to_value(),
                if settings::products::THIS.executable.is_some() {
                    coerced.get("codex_exe").unwrap().clone()
                } else {
                    Value::Null
                }
            );
            assert_eq!(
                typed.interface_language().to_value(),
                coerced.get("interface_language").unwrap().clone()
            );
            let old = Value::Object(coerced);
            for category in FailureCategory::ALL {
                assert_eq!(
                    typed.category_enabled(*category),
                    settings::category_enabled(&old, category.as_str()).unwrap()
                );
            }
            for event in settings::NOTIFICATION_EVENTS {
                assert_eq!(
                    typed.notification_enabled(event),
                    settings::notification_enabled(&old, event).unwrap()
                );
            }
            assert_eq!(typed.tier_of(raw).to_value(), settings::tier_of(&old, raw));
        }
    }
}

#[test]
fn explicit_edits_remain_strict() {
    let mut input = Map::new();
    input.insert("observe_only".into(), Value::from("true"));
    let input = Value::Object(input);
    let typed = Settings::read(&Plain, &input);
    assert_eq!(typed.observe_only(), Lax::Typed(false));
    assert!(settings::validate_update(&Plain, &input).is_err());
}

#[test]
fn typed_map_saves_and_reloads_in_the_same_format() {
    let scratch = std::env::temp_dir().join(format!(
        "car-v0629-r4-typed-settings-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&scratch).unwrap();
    let target = scratch.join("settings.json");
    let mut input = Map::new();
    input.insert("observe_only".into(), Value::Bool(true));
    input.insert("unknown_setting".into(), Value::Bool(true));
    let raw = Value::Object(input);
    let typed = Settings::read(&Plain, &raw);
    let saved = settings::save(&Plain, &target, &raw).unwrap();
    let bytes = std::fs::read(&target).unwrap();
    assert_eq!(wire(saved), wire(typed.to_map()));
    assert_eq!(
        wire(settings::read(&Plain, &target).unwrap()),
        wire(typed.to_map())
    );
    settings::save(&Plain, &target, &Value::Object(typed.into_map())).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), bytes);
    assert!(settings::validate_update(&Plain, &raw).is_err());
    std::fs::remove_dir_all(&scratch).unwrap();
}
