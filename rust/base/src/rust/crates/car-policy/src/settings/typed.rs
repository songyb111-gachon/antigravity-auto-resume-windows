//! A typed view of the already-coerced settings map. Persistence retains the map's order and values.

use car_machine::json::{Map, NULL, Str, Value};
use car_machine::lax::{Decode, Lax};
use car_machine::pyval;
use car_machine::vocab_gen::domain_vocabulary::FailureCategory;

use super::{GOVERNED_BY, Os, coerce, words};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    values: Map,
}

macro_rules! getters {
    ($kind:ty; $($name:ident),* $(,)?) => {
        $(
            pub fn $name(&self) -> Lax<$kind> {
                self.get(stringify!($name))
            }
        )*
    };
}

impl Settings {
    /// Decode once using the existing coercers. Unknown keys and invalid values are handled by coerce.
    pub fn read(os: &dyn Os, raw: &Value) -> Self {
        Self {
            values: coerce(os, raw),
        }
    }

    pub fn to_map(&self) -> Map {
        self.values.clone()
    }

    pub fn into_map(self) -> Map {
        self.values
    }

    /// Read one field without changing its JSON kind, including optional nulls.
    pub fn get<T: Decode>(&self, name: &str) -> Lax<T> {
        Lax::decode(self.values.get(name).unwrap_or(&NULL).clone())
    }

    getters!(bool;
        notifications, show_tray, notification_card, reduce_motion,
        allow_agent_created_threads,
        recover_usage_limit, recover_network_transient, recover_timeout,
        recover_rate_limit_transient, recover_server_5xx, recover_stream_interrupted,
        notify_interruption, notify_starting, notify_result, notify_stopped, notify_needs_you,
        notify_needs_you_invalid, notify_needs_you_policy, notify_needs_you_auth,
        notify_needs_you_failure, observe_only, retry_jitter, needs_you_sound, wait_for_network, status_file, home_suggestions,
    );
    getters!(i64; max_recovery_attempts, max_no_progress, max_chain_continuations, objection_minutes);
    getters!(f64; detection_lookback_hours);
    getters!(Str;
        retry_timing, theme, panel_theme, design, codex_exe, interface_language, continuation_language,
        continuation_style, custom_message_mode, custom_message, custom_message_usage_limit,
        custom_message_rate_limit_transient, custom_message_network_transient,
        custom_message_timeout, custom_message_server_5xx, custom_message_stream_interrupted,
        quiet_hours_start, quiet_hours_end, quiet_hours_days, default_tier,
        new_conversation_policy, project_policy, retry_wait_1, retry_wait_2, retry_wait_3,
        retry_wait_4, retry_wait_5, chain_time_ceiling, task_changed_guard, context_guard, notice_click, stall_after, project_keys_always, project_keys_never, ask_after_sleep_minutes, keep_awake, keep_awake_hours, memory_guard, memory_guard_limit,
    );

    pub fn start_with_codex(&self) -> Lax<bool> {
        self.get(super::products::THIS.start)
    }

    pub fn custom_message_by_thread(&self) -> Lax<Map> {
        match self.values.get("custom_message_by_thread").unwrap_or(&NULL) {
            Value::Object(map) => Lax::Typed(map.clone()),
            value => Lax::Odd(value.clone()),
        }
    }

    fn array(&self, name: &str) -> Lax<Vec<Value>> {
        match self.values.get(name).unwrap_or(&NULL) {
            Value::Array(items) => Lax::Typed(items.clone()),
            value => Lax::Odd(value.clone()),
        }
    }

    pub fn codex_homes(&self) -> Lax<Vec<Value>> {
        self.array("codex_homes")
    }

    pub fn home_suggestions_dismissed(&self) -> Lax<Vec<Value>> {
        self.array("home_suggestions_dismissed")
    }

    pub fn notices_stay(&self) -> Lax<Vec<Value>> {
        self.array("notices_stay")
    }

    /// The validated default tier, unless the conversation supplies a recognised tier of its own.
    pub fn tier_of(&self, own: &Value) -> Lax<Str> {
        if pyval::in_tuple(own, words::TIERS) {
            Lax::decode(own.clone())
        } else {
            self.default_tier()
        }
    }

    /// A category without a configurable switch remains enabled, as in the existing policy.
    pub fn category_enabled(&self, category: FailureCategory) -> bool {
        self.get::<bool>(&format!("recover_{}", category.as_str()))
            .typed()
            .copied()
            .unwrap_or(true)
    }

    pub fn notification_enabled(&self, event: &str) -> bool {
        if self.notifications().typed() == Some(&false) {
            return false;
        }
        let governed = GOVERNED_BY
            .iter()
            .find(|(name, _)| *name == event)
            .map_or(event, |(_, by)| *by);
        self.get::<bool>(&format!("notify_{governed}"))
            .typed()
            .copied()
            .unwrap_or(true)
    }
}
