//! advserve's calls of seat covadv (tests/rustdiff/covadv.py): car-adv product functions no shipped test reaches
//! through the proxy, called here on the scenario's own scratch homes so the family can hold them to v0.6.26.
//! Call `covadv` with `method`:
//!
//! * `live_busy` - `engine::autoswitch::live_busy_with(paths, ok)`, the product's own `restart.busy(paths,
//!   usage_waiting_ok=ok)`: core's store of `home` and LocalSource on the Codex home in use (this process's
//!   CODEX_HOME: the scenario's scratch profile), now the wall clock's. Nothing but those two folders is read.
//! * `previews` - `engine::usage::previews(world, state, now)` on the session's runtime (`previews_world`): the wrap-up's
//!   previews as car-adv makes them (the proxy's wordings view asks the reference's through its `usage_previews` edge),
//!   `[[minutes, words or None], ...]`.
//! * `meters` - `control::autoswitch::meters` over a forwarded Profiles (`store`) with the watcher's `usage` of the
//!   test: the saved accounts card's rows, as the reference's `meters(None, store, {}, now, usage=...)`.

use car_machine::json::Value;

use crate::Fault;
use crate::wire::{field, text, word};

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    match method.as_str() {
        "live_busy" => {
            let paths = crate::paths_of(line)?;
            let ok = matches!(field(line, "ok"), Value::Bool(true));
            let found = car_adv::engine::autoswitch::live_busy_with(&paths, ok);
            Ok(Value::Array(found.into_iter().map(text).collect()))
        }
        "previews" => {
            let shared = crate::ops_proxy5b::runtime_of(line)?;
            let now = match field(line, "now") {
                at @ (Value::Int(_) | Value::Float(_)) => {
                    car_adv_store::state::py::as_f64(at).unwrap_or(0.0)
                }
                _ => return Err(Fault::new("TypeError", "now")),
            };
            let catalogs = word(field(line, "catalogs"))
                .unwrap_or("locales")
                .to_owned();
            let world = previews_world(catalogs);
            let found = shared
                .enter(|runtime| car_adv::engine::usage::previews(&world, &runtime.state, now))
                .map_err(|raised| Fault::new(&raised.class, "previews"))?;
            Ok(Value::Array(
                found
                    .into_iter()
                    .map(|(minutes, words)| {
                        Value::Array(vec![
                            Value::from(minutes),
                            words.map_or(Value::Null, |words| text(&words)),
                        ])
                    })
                    .collect(),
            ))
        }
        "meters" => {
            // control::autoswitch::meters(runtime, store, Read usage's state, now, the watcher's `usage`): the card's
            // rows over a forwarded Profiles (`store`, its session) as the reference's `meters(None, store, {}, now,
            // usage=...)` makes them - no bridge command reaches it with a reading of the test's own
            let shared = crate::ops_proxy5b::runtime_of(line)?;
            let store = crate::ops_proxy5c::store_of(crate::integer(field(line, "store")))?;
            let now = crate::float(field(line, "now"));
            let usage = field(line, "usage").clone();
            let reading = car_adv_control::control::autoswitch::Reading::default();
            let found = shared
                .enter(|runtime| {
                    car_adv_control::control::autoswitch::meters(
                        runtime,
                        &store,
                        &reading,
                        now,
                        Some(usage),
                    )
                })
                .map_err(|error| Fault::new(error.class(), "meters"))?;
            Ok(Value::Object(found))
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

/// The world `previews` reads: what `World::installed()` gives the product when no entry point installed one (the
/// catalogs of `catalogs`, the language the settings file resolves to, as the reference's
/// `continuation.resolve_locale(settings.load(paths.settings_file))`), every other seam advserve's refusing one.
/// advserve installs its refusing world at the start, so `installed()`'s own default is never reached from here.
fn previews_world(catalogs: String) -> car_adv::engine::usage::World {
    use std::sync::Arc;
    car_adv::engine::usage::World {
        catalogs: Arc::new(car_adv_policy::statement::Catalogs::new(
            catalogs,
            Box::new(|| "en".to_owned()),
        )),
        locale: Arc::new(|paths: &car_config::Paths| {
            let loaded = car_policy::settings::load(
                &car_codex::system::PolicyOs,
                std::path::Path::new(&paths.settings_file),
            )
            .map_err(|_| ())?;
            let variable = |name: &str| std::env::var(name).ok();
            let windows = Vec::new;
            let environ = car_policy::classify::continuation::Environ {
                variable: &variable,
                windows: &windows,
            };
            car_policy::classify::continuation::resolve_locale(&Value::Object(loaded), &environ)
                .map(str::to_owned)
                .map_err(|_| ())
        }),
        ..crate::worlds::refusing()
    }
}
