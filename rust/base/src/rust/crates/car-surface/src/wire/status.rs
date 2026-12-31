use super::{array, field, nested, text};
use car_machine::json::{Map, Str, Value};
use car_machine::lax::{Lax, Number};

owned_view!(StatusSnapshot);

impl StatusSnapshot {
    pub fn version(&self) -> Option<&Str> {
        text(&self.map, "version")
    }
    pub fn edition(&self) -> Option<&Str> {
        text(&self.map, "edition")
    }
    pub fn enabled(&self) -> Lax<bool> {
        field(&self.map, "enabled")
    }
    pub fn observe_only(&self) -> Lax<bool> {
        field(&self.map, "observe_only")
    }
    pub fn watcher_running(&self) -> Lax<Option<bool>> {
        field(&self.map, "watcher_running")
    }
    pub fn upgrade_pending(&self) -> Lax<bool> {
        field(&self.map, "upgrade_pending")
    }
    pub fn startup_enabled(&self) -> Lax<bool> {
        field(&self.map, "startup_enabled")
    }
    pub fn pending(&self) -> Lax<i64> {
        field(&self.map, "pending")
    }
    pub fn failure_unseen(&self) -> Lax<bool> {
        field(&self.map, "failure_unseen")
    }
    pub fn unconfirmed_unseen(&self) -> Lax<bool> {
        field(&self.map, "unconfirmed_unseen")
    }

    pub fn watcher(&self) -> Option<WatcherView<'_>> {
        Some(WatcherView {
            map: nested(&self.map, "watcher")?,
        })
    }
    pub fn settings(&self) -> Option<&Map> {
        nested(&self.map, "settings")
    }
    pub fn codes(&self) -> Option<&Map> {
        nested(&self.map, "codes")
    }
    pub fn states(&self) -> Option<&Map> {
        nested(&self.map, "states")
    }
    pub fn managed(&self) -> Option<&Value> {
        self.map.get("managed")
    }
    pub fn codex_homes(&self) -> Option<&Value> {
        self.map.get("codex_homes")
    }
    pub fn power_action(&self) -> Option<&Value> {
        self.map.get("power_action")
    }
}

pub struct WatcherView<'a> {
    map: &'a Map,
}
impl<'a> WatcherView<'a> {
    pub fn engine_state(&self) -> Option<&Str> {
        text(self.map, "engine_state")
    }
    pub fn code_version(&self) -> Option<&Str> {
        text(self.map, "code_version")
    }
    pub fn ended(&self) -> Option<&Str> {
        text(self.map, "ended")
    }
    pub fn running(&self) -> Lax<Option<bool>> {
        field(self.map, "running")
    }
    pub fn ticking(&self) -> Lax<Option<bool>> {
        field(self.map, "ticking")
    }
    pub fn last_tick_at(&self) -> Lax<Option<Number>> {
        field(self.map, "last_tick_at")
    }
    pub fn last_tick_ok(&self) -> Lax<Option<bool>> {
        field(self.map, "last_tick_ok")
    }
    pub fn pid(&self) -> Lax<Option<i64>> {
        field(self.map, "pid")
    }
    pub fn started_at(&self) -> Lax<Option<Number>> {
        field(self.map, "started_at")
    }
    pub fn awake_since(&self) -> Lax<Option<Number>> {
        field(self.map, "awake_since")
    }
    pub fn memory_peak(&self) -> Lax<Option<i64>> {
        field(self.map, "memory_peak")
    }
    pub fn ended_at(&self) -> Lax<Option<Number>> {
        field(self.map, "ended_at")
    }
    pub fn memory_now(&self) -> Lax<Option<i64>> {
        field(self.map, "memory_now")
    }

    pub fn usage(&self) -> Option<UsageReading<'a>> {
        Some(UsageReading {
            map: nested(self.map, "usage")?,
        })
    }
    pub fn self_check(&self) -> Option<&'a Value> {
        self.map.get("self_check")
    }
    pub fn as_map(&self) -> &'a Map {
        self.map
    }
}

pub struct UsageReading<'a> {
    map: &'a Map,
}
impl<'a> UsageReading<'a> {
    pub fn read_at(&self) -> Lax<Number> {
        field(self.map, "read_at")
    }
    pub fn windows(&self) -> impl Iterator<Item = UsageWindow<'a>> {
        array(self.map, "windows")
            .unwrap_or_default()
            .iter()
            .filter_map(|v| match v {
                Value::Object(map) => Some(UsageWindow { map }),
                _ => None,
            })
    }
}
pub struct UsageWindow<'a> {
    map: &'a Map,
}
impl UsageWindow<'_> {
    pub fn bucket(&self) -> Option<&Str> {
        text(self.map, "bucket")
    }
    pub fn window(&self) -> Option<&Str> {
        text(self.map, "window")
    }
    pub fn used_percent(&self) -> Lax<Number> {
        field(self.map, "used_percent")
    }
    pub fn window_minutes(&self) -> Lax<Option<Number>> {
        field(self.map, "window_minutes")
    }
    pub fn reset_at(&self) -> Lax<Option<Number>> {
        field(self.map, "reset_at")
    }
}
