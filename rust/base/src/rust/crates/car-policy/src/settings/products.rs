//! Applicability of stored settings. Legacy names do not imply live capabilities.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Active,
    Historical,
    Absent,
}

/// Conversations Codex itself makes while it works (its queue, a goal). The other three have none.
const AGENT_THREADS: &str = "allow_agent_created_threads";

type Notice = (&'static str, &'static [&'static str], &'static str);

pub struct Product {
    pub(super) notices: &'static [Notice],
    pub homes: Use,
    agents: Use,
    pub start: &'static str,
    pub hidden: &'static [&'static str],
    pub dashboard: &'static [&'static str],
    pub executable: Option<&'static str>,
    pub recovery: &'static [&'static str],
}

pub const CODEX: Product = Product {
    notices: NOTICES,
    homes: Use::Active,
    agents: Use::Active,
    start: "start_with_codex",
    hidden: NOT_YET_OFFERED,
    dashboard: DASHBOARD_ONLY,
    executable: Some("codex_exe"),
    recovery: CONFIGURABLE_CATEGORIES,
};
pub const ANTIGRAVITY: Product = Product {
    notices: NOTICES,
    homes: Use::Absent,
    agents: Use::Absent,
    start: "start_with_app",
    hidden: NOT_YET_OFFERED,
    dashboard: &["notice_click"],
    executable: None,
    recovery: &[
        "usage_limit",
        "server_5xx",
        "timeout",
        "rate_limit_transient",
    ],
};
pub const GROK: Product = Product {
    homes: Use::Historical,
    recovery: &[
        "usage_limit",
        "server_5xx",
        "timeout",
        "rate_limit_transient",
        "network_transient",
    ],
    ..ANTIGRAVITY
};
pub const CLAUDE: Product = Product {
    homes: Use::Historical,
    recovery: &["usage_limit", "server_5xx", "timeout", "stream_interrupted"],
    ..ANTIGRAVITY
};

/// The product this build is for, by the `id` of its table of names. An id nobody knows does not compile.
pub const THIS: Product = by_id(names::THIS.id);

#[allow(dead_code, clippy::duplicate_mod)]
#[path = "../../../car-brand/src/names.rs"]
mod names;
use names::lacks;

const fn by_id(id: &str) -> Product {
    match id.as_bytes() {
        b"codex" => CODEX,
        b"antigravity" => ANTIGRAVITY,
        b"grok" => GROK,
        b"claude" => CLAUDE,
        _ => panic!("the table of names has an id no product's settings belong to"),
    }
}

impl Product {
    pub fn defaults(&self) -> Map {
        self.fields()
            .map(|field| (Str::lit(self.name(field)), field.default.value()))
            .collect()
    }

    pub fn offered(&self, field: &Field) -> bool {
        self.usage(field) == Use::Active
            && !self.hidden.contains(&field.name)
            && !ROW_ACTION_FIELDS.contains(&field.name)
            && !self.dashboard.contains(&field.name)
    }

    /// Keep the old spelling only in the product that still writes it.
    pub fn name(&self, field: &Field) -> &'static str {
        if field.name == CODEX.start {
            self.start
        } else {
            field.name
        }
    }

    /// Prefer the product spelling if a file holds both it and the old hidden switch.
    pub(super) fn stored<'a>(&self, raw: &'a Map, field: &Field) -> Option<&'a Value> {
        raw.get(self.name(field)).or_else(|| raw.get(field.name))
    }

    /// The three older products retained Codex names in their files.
    /// Do not activate an unrelated switch just because it was stored.
    pub fn usage(&self, field: &Field) -> Use {
        let name = field.name;
        if self.start == THIS.start && self.start == CODEX.start && hidden_setting(name) {
            return Use::Historical;
        }
        if [homes::FIELD, homefind::SWITCH, homefind::DISMISSED].contains(&name) {
            return self.homes;
        }
        if name == AGENT_THREADS {
            return self.agents;
        }
        if matches!(field.coerce, Coerce::OptionalText) && self.executable.is_none() {
            return Use::Historical;
        }
        if let Some(category) = name
            .strip_prefix("recover_")
            .or_else(|| name.strip_prefix("custom_message_"))
            && CONFIGURABLE_CATEGORIES.contains(&category)
            && !self.recovery.contains(&category)
        {
            return Use::Historical;
        }
        Use::Active
    }

    pub fn fields(&self) -> impl Iterator<Item = &'static Field> + '_ {
        FIELDS
            .iter()
            .filter(|field| self.usage(field) == Use::Active)
    }
}

/// The longest Codex path Windows takes.
pub const CODEX_EXE_MAX: usize = 32767;
const fn field(name: &'static str, default: FieldDefault, coerce: Coerce) -> Field {
    Field {
        name,
        default,
        coerce,
    }
}

use Coerce as C;
use FieldDefault as D;

/// `FIELDS`, in the order the Python builds it.
pub static FIELDS: &[Field] = &[
    field("max_recovery_attempts", D::Int(4), C::Int(1, 20)),
    field("max_no_progress", D::Int(3), C::Int(1, 10)),
    field("max_chain_continuations", D::Int(6), C::Int(1, 10)),
    field(
        "retry_timing",
        D::Str(ladder::DEFAULT_TIMING),
        C::Choice(words::RETRY_TIMINGS),
    ),
    field(
        "detection_lookback_hours",
        D::Float(6.0),
        C::Number(0.0, 168.0),
    ),
    field("notifications", D::Bool(true), C::Boolean),
    field("show_tray", D::Bool(true), C::Boolean),
    field("notification_card", D::Bool(true), C::Boolean),
    field(CODEX.start, D::Bool(false), C::Boolean),
    field(AGENT_THREADS, D::Bool(false), C::Boolean),
    field(
        "theme",
        D::Str(words::DEFAULT_THEME),
        C::Choice(words::THEMES),
    ),
    field(
        "panel_theme",
        D::Str(words::DEFAULT_PANEL_THEME),
        C::Choice(words::PANEL_THEMES),
    ),
    field(
        "design",
        D::Str(words::DEFAULT_DESIGN),
        C::Choice(words::DESIGNS),
    ),
    field("reduce_motion", D::Bool(false), C::Boolean),
    field("codex_exe", D::Null, C::OptionalText),
    field("recover_usage_limit", D::Bool(true), C::Boolean),
    field("recover_network_transient", D::Bool(true), C::Boolean),
    field("recover_timeout", D::Bool(true), C::Boolean),
    field("recover_rate_limit_transient", D::Bool(true), C::Boolean),
    field("recover_server_5xx", D::Bool(true), C::Boolean),
    field("recover_stream_interrupted", D::Bool(true), C::Boolean),
    field("notify_interruption", D::Bool(true), C::Boolean),
    field("notify_starting", D::Bool(true), C::Boolean),
    field("notify_result", D::Bool(true), C::Boolean),
    field("notify_stopped", D::Bool(true), C::Boolean),
    field("notify_needs_you", D::Bool(false), C::Boolean),
    field("notify_needs_you_invalid", D::Bool(true), C::Boolean),
    field("notify_needs_you_policy", D::Bool(true), C::Boolean),
    field("notify_needs_you_auth", D::Bool(true), C::Boolean),
    field("notify_needs_you_failure", D::Bool(true), C::Boolean),
    field(
        needsyou::STALL_FIELD,
        D::Str(needsyou::DEFAULT_STALL),
        C::Own(needsyou::STALL_WAITS, &needsyou::OWN_STALL),
    ),
    field(needsyou::SOUND_FIELD, D::Bool(false), C::Boolean),
    field(
        "interface_language",
        D::Str(l10n::SYSTEM),
        C::Choice(l10n::CHOICES),
    ),
    field(
        "continuation_language",
        D::Str(words::FOLLOW_INTERFACE),
        C::Choice(words::CONTINUATION_LANGUAGES),
    ),
    field(
        "continuation_style",
        D::Str(continuation::DEFAULT_STYLE),
        C::Style,
    ),
    field(
        "custom_message_mode",
        D::Str(continuation::DEFAULT_CUSTOM_MODE),
        C::Choice(continuation::CUSTOM_MODES),
    ),
    field("custom_message", D::Null, C::Custom),
    field("custom_message_usage_limit", D::Null, C::Custom),
    field("custom_message_rate_limit_transient", D::Null, C::Custom),
    field("custom_message_network_transient", D::Null, C::Custom),
    field("custom_message_timeout", D::Null, C::Custom),
    field("custom_message_server_5xx", D::Null, C::Custom),
    field("custom_message_stream_interrupted", D::Null, C::Custom),
    field(continuation::BY_THREAD_FIELD, D::Null, C::ByThread),
    field(
        "quiet_hours_start",
        D::Str(quiet::DEFAULT_START),
        C::Own(quiet::STARTS, &quiet::OWN_CLOCK),
    ),
    field(
        "quiet_hours_end",
        D::Str(quiet::DEFAULT_END),
        C::Own(quiet::TIMES, &quiet::OWN_CLOCK),
    ),
    field(
        "quiet_hours_days",
        D::Str(quiet::DEFAULT_DAYS),
        C::Own(quiet::DAY_CHOICES, &quiet::OWN_DAYS),
    ),
    field(
        "default_tier",
        D::Str(words::DEFAULT_TIER),
        C::Choice(words::TIERS),
    ),
    field("objection_minutes", D::Int(5), C::Int(1, 60)),
    field("observe_only", D::Bool(false), C::Boolean),
    field(
        "new_conversation_policy",
        D::Str("resume"),
        C::Choice(words::NEW_CONVERSATION_POLICIES),
    ),
    field(
        "project_policy",
        D::Str(projects::DEFAULT_POLICY),
        C::Choice(words::PROJECT_POLICIES),
    ),
    field(projects::ALWAYS, D::Str(""), C::Keys),
    field(projects::NEVER, D::Str(""), C::Keys),
    field(
        "retry_wait_1",
        D::Str("s5"),
        C::Own(ladder::FIRST_WAITS, &ladder::OWN_FIRST),
    ),
    field(
        "retry_wait_2",
        D::Str("m15"),
        C::Own(ladder::LATER_WAITS, &ladder::OWN_LATER),
    ),
    field(
        "retry_wait_3",
        D::Str("m15"),
        C::Own(ladder::LATER_WAITS, &ladder::OWN_LATER),
    ),
    field(
        "retry_wait_4",
        D::Str("m15"),
        C::Own(ladder::LATER_WAITS, &ladder::OWN_LATER),
    ),
    field(
        "retry_wait_5",
        D::Str("m15"),
        C::Own(ladder::LATER_WAITS, &ladder::OWN_LATER),
    ),
    field("retry_jitter", D::Bool(false), C::Boolean),
    field(
        "chain_time_ceiling",
        D::Str(ladder::DEFAULT_CEILING),
        C::Own(ladder::CEILINGS, &ladder::OWN_CEILING),
    ),
    field(
        "task_changed_guard",
        D::Str(guards::DEFAULT_TASK_GUARD),
        C::Choice(guards::TASK_GUARDS),
    ),
    field(
        "context_guard",
        D::Str(guards::DEFAULT_CONTEXT_GUARD),
        C::Own(guards::CONTEXT_GUARDS, &guards::OWN_CONTEXT),
    ),
    field(
        power::SLEEP_FIELD,
        D::Str(power::DEFAULT_SLEEP),
        C::Own(power::SLEEP_WAITS, &power::OWN_SLEEP),
    ),
    field(power::NETWORK_FIELD, D::Bool(false), C::Boolean),
    field(
        power::KEEP_AWAKE_FIELD,
        D::Str(power::DEFAULT_KEEP_AWAKE),
        C::Choice(power::KEEP_AWAKE_MODES),
    ),
    field(
        power::AWAKE_CAP_FIELD,
        D::Str(power::DEFAULT_AWAKE_CAP),
        C::Own(power::AWAKE_CAPS, &power::OWN_AWAKE_CAP),
    ),
    field(
        memguard::GUARD_FIELD,
        D::Str(memguard::DEFAULT_MODE),
        C::Choice(memguard::MODES),
    ),
    field(
        memguard::LIMIT_FIELD,
        D::Str(memguard::DEFAULT_LIMIT),
        C::Own(memguard::LIMITS, &memguard::LIMIT_OWN),
    ),
    field(statusfile::FIELD, D::Bool(false), C::Boolean),
    field(homes::FIELD, D::EmptyList, C::Homes),
    field(homefind::SWITCH, D::Bool(true), C::Boolean),
    field(homefind::DISMISSED, D::EmptyList, C::Dismissed),
    field(
        "notice_click",
        D::Str("page"),
        C::Choice(words::NOTICE_CLICKS),
    ),
    field(notice_kinds::FIELD, D::EmptyList, C::NoticeKinds),
];

/// A limit above its "high" is warned of on every surface that edits it.
pub const HIGH_LIMITS: &[(&str, i64)] = &[
    ("max_recovery_attempts", 8),
    ("max_no_progress", 5),
    ("max_chain_continuations", 8),
];

// The four products share these keep-on-screen groups. Editions register their own separately.
const NOTICES: &[Notice] = &[
    (
        "interruption",
        &["interruption"],
        "field.notify_interruption",
    ),
    ("starting", &["starting"], "field.notify_starting"),
    ("resumed", &["resumed"], "msg.toast_resumed_title"),
    ("failed", &["failed", "unknown"], "msg.toast_failed_title"),
    ("stopped", &["stopped"], "field.notify_stopped"),
    ("cancelled", &["cancelled"], "msg.toast_cancelled_title"),
    ("needs_you", &["needs_you"], "field.notify_needs_you"),
    ("after_sleep", &["after_sleep"], "stay.after_sleep"),
    (
        "memory",
        &["memory_warning", "memory_stopped"],
        "msg.toast_memory_warning",
    ),
    (
        "power",
        &[
            "power_grace",
            "power_now",
            "power_failed",
            "power_not_met",
            "power_stopped",
        ],
        "power.title",
    ),
];

pub fn hidden_setting(name: &str) -> bool {
    match name {
        homes::FIELD | homefind::SWITCH | homefind::DISMISSED => lacks("homes"),
        "codex_exe" | AGENT_THREADS | "start_with_codex" => lacks("engine"),
        _ => false,
    }
}
