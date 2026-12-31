//! The same omissions apply to the exported facts and their readable lines.
use car_config::names::lacks;
use car_machine::json::{Map, Value};

pub(super) fn retain(result: &mut Map) {
    if lacks("homes") {
        result.shift_remove("homes");
    }
    if lacks("cloud") {
        result.shift_remove("cloud_tasks");
        if let Some(Value::Array(homes)) = result.get_mut("homes") {
            for home in homes {
                if let Value::Object(home) = home {
                    home.shift_remove("cloud_tasks");
                }
            }
        }
    }
    if lacks("engine") || lacks("compatibility") {
        result.shift_remove("codex");
    }
}
