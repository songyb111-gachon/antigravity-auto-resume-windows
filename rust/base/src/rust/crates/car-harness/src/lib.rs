//! car-harness: the Rust side of the differential harness (PLAN.md section 4). Dev only, never shipped.
//!
//! It holds S0.4's skeleton (the bridge's `defaults`) and car-store's calls (S1.2, `store`), writing JSON
//! through car-machine's Python-compatible writer. Every later port seat adds its calls to `serve` and moves the real code into its own crate.

pub mod acting;
pub mod appserver;
pub mod bench;
pub mod bridge;
pub mod classify;
pub mod cli;
pub mod codex;
pub mod coreproxy_codex;
pub mod coreproxy_codex_compat;
pub mod coreproxy_control;
pub mod coreproxy_platform;
pub mod coreproxy_settings;
pub mod coreproxy_settings_config;
pub mod coreproxy_settings_control;
pub mod coreproxy_store;
pub mod coreproxy_words;
pub mod covhost;
pub mod defaults;
pub mod engine;
pub mod judge;
pub mod leaves;
pub mod links;
pub mod mcp;
pub mod opener;
pub mod plugscript;
pub mod policy;
pub mod proxy;
pub mod ratchet;
pub mod registry;
pub mod store;
pub mod storeledger;
pub mod surface;
pub mod watcher;
pub mod watcherapp;
pub mod workers;

use car_machine::json::{Map, Value};

/// The refusal shape the bridge uses (`controlcli._rejected`).
pub fn rejected(message: &str, code: &str) -> Value {
    object([
        ("ok", Value::Bool(false)),
        ("error", message.into()),
        ("error_code", code.into()),
    ])
}

/// An object whose keys keep the order given, as the Python builds its dicts.
pub fn object<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(key.into(), value);
    }
    Value::Object(map)
}

/// What anything not yet ported answers, so a shim-lane failure says why.
pub const NOT_PORTED: &str = "not_ported";

/// The core proxy's calls (tests/rustdiff/coreproxy/, TESTS-RUST-DESIGN 8 rows 3a-3d): `coreproxy.<area>.<op>`, each
/// area a module of its own. THE seam later seats register through: one arm here per area (`coreproxy_codex`,
/// `coreproxy_settings`, `coreproxy_platform`), and its rows in tests/rustdiff/coreproxy/table.py.
pub fn coreproxy(call: &str, request: &Map) -> Value {
    match call
        .strip_prefix("coreproxy.")
        .and_then(|rest| rest.split_once('.'))
    {
        Some(("settings", op)) => coreproxy_settings::answer(op, request),
        Some(("store", op)) => coreproxy_store::answer(op, request),
        Some(("codex", op)) => coreproxy_codex::answer(op, request),
        Some(("platform", op)) => coreproxy_platform::answer(op, request),
        Some(("control", op)) => coreproxy_control::answer(op, request),
        _ => rejected("this call is not ported", NOT_PORTED),
    }
}

/// One request line of the core proxy, read as Python's `json.loads` reads it (NaN and the infinities a test hands the
/// store's checks, which serde refuses): `(id, reply)`, or None when the line is not a core proxy call.
pub fn coreproxy_line(line: &str) -> Option<(Value, Value)> {
    let request = car_machine::compat::loads(line).ok()?.into_object().ok()?;
    let id = match request.get("id") {
        Some(Value::Int(int)) => int.as_i64().map_or(Value::Null, Value::from),
        _ => Value::Null,
    };
    let call = request
        .get("call")
        .and_then(|found| match found {
            Value::Str(text) => text.as_str(),
            _ => None,
        })?
        .to_owned();
    if !call.starts_with("coreproxy.") {
        return None;
    }
    if let Some(ended) = coreproxy_store::guarded(&call, &request) {
        return Some(ended); // a guard held across requests answers its exit's id (coreproxy_store.rs)
    }
    let value = coreproxy(&call, &request);
    Some((id, object([("ok", Value::Bool(true)), ("value", value)])))
}
