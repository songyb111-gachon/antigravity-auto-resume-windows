//! REVIEW-adv N1 (F2) and N3: a creating open of the advanced state whose `Paths.ensure()` meets an OSError, and the
//! courier's own addresses as `lan_addresses` finds them.

use std::path::Path;
use std::sync::{Arc, Mutex};

use car_adv_machine::jsonx::object;
use car_adv_policy::registry;
use car_adv_store::state::AdvancedState;
use car_machine::json::Value;

/// [home, the name of a file put where `ensure()` makes a folder, or null] -> {"written": v} or {"raised", "state",
/// "said"}.
pub fn ensure(home: &Path, blocked: &Value) -> Value {
    let _ = std::fs::create_dir_all(home);
    if let Value::Str(name) = blocked {
        let file = home.join(name.as_str().unwrap_or("x"));
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(file, b"");
    }
    let text = home.to_string_lossy().into_owned();
    let Ok(paths) = car_config::Paths::new(
        Some(&text),
        &text,
        &|_| None,
        car_config::Os::here(false, Arc::new(super::gil::Links)),
    ) else {
        return object([("raised", "ConfigError".into())]);
    };
    let state = AdvancedState::new(
        paths,
        Arc::new(registry::shipped(false).expect("the shipped registry")),
        Box::new(|| super::gil::NOW),
        Arc::new(super::gil::Counter(Mutex::new(0))),
    );
    let answer = state.set_global_hourly(
        &Value::from(5),
        &Value::from(0),
        &Value::from("dashboard"),
        &Value::Null,
    );
    state.close();
    match answer {
        Ok(found) => object([("written", found)]),
        Err(error) => object([
            ("raised", error.class().into()),
            ("state", Value::Bool(error.is_state())),
            ("said", error.message().as_str().into()),
        ]),
    }
}

/// `lan_addresses()`.
pub fn lan() -> Value {
    Value::Array(
        car_adv_courier::courier::api::lan_addresses()
            .into_iter()
            .map(|address| Value::from(address.as_str()))
            .collect(),
    )
}

fn texts(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
                _ => String::new(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// [names] -> each one's `name.encode("idna")` as text, or null where the codec raises (seat advhost).
pub fn idna(names: &Value) -> Value {
    Value::Array(
        texts(names)
            .iter()
            .map(|name| {
                car_adv_courier::courier::idna::encode(name)
                    .map_or(Value::Null, |text| text.as_str().into())
            })
            .collect(),
    )
}

/// [names, [addresses]] -> for each name taken as the host name: {"addresses": lan_addresses(), "asked": the names
/// the lookup was handed}, the lookup answering the given addresses for any name (seat advhost; nothing is resolved).
pub fn lan_named(names: &Value, canned: &Value) -> Value {
    let canned: Vec<[u8; 4]> = texts(canned)
        .iter()
        .filter_map(|text| {
            text.parse::<std::net::Ipv4Addr>()
                .ok()
                .map(|address| address.octets())
        })
        .collect();
    Value::Array(
        texts(names)
            .into_iter()
            .map(|name| {
                let asked = Mutex::new(Vec::<Value>::new());
                let lookup = |handed: &str| {
                    asked.lock().unwrap().push(handed.into());
                    Some(canned.clone())
                };
                let addresses =
                    car_adv_courier::courier::api::lan_addresses_with(Some(name), &lookup);
                object([
                    (
                        "addresses",
                        Value::Array(addresses.iter().map(|each| each.as_str().into()).collect()),
                    ),
                    ("asked", Value::Array(asked.into_inner().unwrap())),
                ])
            })
            .collect(),
    )
}
