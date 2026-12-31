//! Facts from one status observation, in the order the bridge has always written them.
//! A heartbeat field copied from storage keeps even a value of an unexpected kind.
use car_machine::json::{Map, Str, Value};
use car_machine::lax::{Lax, Number};

#[derive(Clone, Debug)]
pub struct WatcherSeen {
    pub running: Option<bool>,
    pub ticking: Option<bool>,
    pub engine_state: Lax<Str>,
    pub last_tick_at: Lax<Option<Number>>,
    pub last_tick_ok: Lax<Option<bool>>,
    pub code_version: Lax<Option<Str>>,
    pub pid: Lax<Option<i64>>,
    pub started_at: Lax<Option<Number>>,
    pub usage: Value,
    pub awake_since: Lax<Option<Number>>,
    pub memory_peak: Lax<Option<i64>>,
    pub ended: Lax<Option<Str>>,
    pub ended_at: Lax<Option<Number>>,
    pub self_check: Value,
}

impl WatcherSeen {
    pub(super) fn into_value(self) -> Value {
        let mut map = Map::new();
        let mut put = |name: &str, value| {
            map.insert(Str::from(name), value);
        };
        put("running", self.running.map_or(Value::Null, Value::Bool));
        put("ticking", self.ticking.map_or(Value::Null, Value::Bool));
        if !car_config::names::lacks("engine") {
            put("engine_state", self.engine_state.to_value());
        }
        put("last_tick_at", self.last_tick_at.to_value());
        put("last_tick_ok", self.last_tick_ok.to_value());
        put("code_version", self.code_version.to_value());
        put("pid", self.pid.to_value());
        put("started_at", self.started_at.to_value());
        put("usage", self.usage);
        put("awake_since", self.awake_since.to_value());
        put("memory_peak", self.memory_peak.to_value());
        put("ended", self.ended.to_value());
        put("ended_at", self.ended_at.to_value());
        put("self_check", self.self_check);
        Value::Object(map)
    }
}

#[derive(Clone, Debug)]
pub struct Observed {
    pub version: String,
    pub edition: &'static str,
    pub enabled: bool,
    pub observe_only: bool,
    pub watcher: WatcherSeen,
    pub upgrade_pending: bool,
    pub startup_enabled: bool,
    pub pending: i64,
    pub states: Vec<(Str, i64)>,
    pub codes: Vec<(Str, i64)>,
    pub failure_unseen: bool,
    pub unconfirmed_unseen: bool,
    pub settings: Map,
    pub managed: Option<Value>,
    pub codex_homes: Value,
    pub power_action: Option<Value>,
}

// Both store editions use SQLite COUNT(*). The order is the store's, including first occurrence of codes.
pub(super) fn counts(map: Map) -> Vec<(Str, i64)> {
    map.into_iter()
        .filter_map(|(key, value)| match &value {
            Value::Int(n) => n.as_i64().map(|count| (key, count)),
            _ => None,
        })
        .collect()
}
fn ordered(counts: Vec<(Str, i64)>) -> Value {
    Value::Object(
        counts
            .into_iter()
            .map(|(key, n)| (key, Value::from(n)))
            .collect(),
    )
}

impl Observed {
    pub fn to_value(&self) -> Value {
        self.clone().into_value()
    }

    pub(super) fn into_value(self) -> Value {
        let mut map = Map::new();
        let mut put = |name: &str, value| {
            map.insert(Str::from(name), value);
        };
        put("version", Value::from(self.version));
        put("edition", Value::from(self.edition));
        put("enabled", Value::Bool(self.enabled));
        put("observe_only", Value::Bool(self.observe_only));
        put(
            "watcher_running",
            self.watcher.running.map_or(Value::Null, Value::Bool),
        );
        put("watcher", self.watcher.into_value());
        put("upgrade_pending", Value::Bool(self.upgrade_pending));
        put("startup_enabled", Value::Bool(self.startup_enabled));
        put("pending", Value::from(self.pending));
        put("states", ordered(self.states));
        put("codes", ordered(self.codes));
        put("failure_unseen", Value::Bool(self.failure_unseen));
        put("unconfirmed_unseen", Value::Bool(self.unconfirmed_unseen));
        let mut settings = self.settings;
        crate::diagnostics::omit_hidden(&mut settings);
        put("settings", Value::Object(settings));
        if let Some(managed) = self.managed {
            put("managed", managed);
        }
        if !car_config::names::lacks("homes") {
            put("codex_homes", self.codex_homes);
        }
        if let Some(power) = self.power_action {
            put("power_action", power);
        }
        Value::Object(map)
    }
}
