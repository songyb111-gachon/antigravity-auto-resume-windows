//! Whether a conversation of `agy` can take a run now (`cli_backend.py`).
use super::{Loaded, MAX_LINE, store::Holder};
use crate::{
    errors::{Pool, model_length_valid, pool_for_model},
    quota::Pools,
    step_id::is_uuid,
};
use serde_json::Value;

/// A version of `agy`.
pub type Version = (u32, u32, u32);
/// The oldest `agy` whose store and stream were measured (`cli_backend.MIN_VERSION`).
pub const MIN_VERSION: Version = (1, 6, 1);
/// The first `agy` on which a run's own setting was seen to keep AI credits off, whatever the person's setting says
/// (`cli_backend.CREDIT_OVERRIDE_FROM`). The reference measured one no-credit run on 1.6.1.
pub const CREDIT_OVERRIDE_FROM: Option<Version> = Some(MIN_VERSION);
/// The oldest reading of the pools a run may start on (`pools.READING_SECONDS`).
pub const READING_SECONDS: f64 = 300.0;

/// Read what `agy --version` wrote (`cli_backend.version_of`).
pub fn parse_version(raw: &[u8]) -> Option<Version> {
    if raw.len() > MAX_LINE {
        return None;
    }
    let text = std::str::from_utf8(raw).ok()?;
    let text = text.trim_matches([' ', '\t', '\n', '\r', '\u{b}', '\u{c}']);
    let text = match text.strip_prefix("agy") {
        Some(rest) => {
            let rest = rest.strip_prefix(" version").unwrap_or(rest);
            rest.strip_prefix(' ')?.trim_start_matches(' ')
        }
        None => text,
    };
    let mut numbers = text.strip_prefix('v').unwrap_or(text).split('.').map(|n| {
        n.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| n.parse::<u32>().ok())?
    });
    let version = (numbers.next()??, numbers.next()??, numbers.next()??);
    numbers.next().is_none().then_some(version)
}

/// What is known of the `agy` on this PC (`CliBackend.engine_state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineState {
    Checked,
    /// Its version was read, and it is older than any that was measured, or its file cannot be bound to a run.
    Incompatible,
    Unknown,
}
impl EngineState {
    /// The reference's word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Checked => "checked",
            Self::Incompatible => "incompatible",
            Self::Unknown => "unknown",
        }
    }
    /// The word for a person where it is not usable (`CliBackend.check_interface`): one for both.
    pub fn reason(self) -> Option<&'static str> {
        (self != Self::Checked).then_some("engine_unknown")
    }
}
/// `bound` is whether the program file itself was found without a link on a local drive, with its size and time.
pub fn engine_state(bound: bool, version: Option<Version>) -> EngineState {
    match version {
        Some(version) if bound && version >= MIN_VERSION => EngineState::Checked,
        // An unsafe or missing file forgets the version too.
        Some(_) if bound => EngineState::Incompatible,
        _ => EngineState::Unknown,
    }
}
/// Whether a run is known to spend no AI credits (`CliBackend.credits_safe`). `measured` is the answer of a
/// measurement on this very PC, where there was one.
pub fn credits_safe(measured: Option<bool>, version: Option<Version>) -> bool {
    credits_safe_from(CREDIT_OVERRIDE_FROM, measured, version)
}
/// `credits_safe` for a given first version, so that the rule can be tested before one is known.
pub fn credits_safe_from(
    first: Option<Version>,
    measured: Option<bool>,
    version: Option<Version>,
) -> bool {
    measured.unwrap_or_else(|| {
        first
            .zip(version)
            .is_some_and(|(first, version)| version >= first)
    })
}

/// What a run needs beside the message (`CliBackend._target`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    model: String,
    folder: String,
}
impl Target {
    /// `usage_limit` is whether the conversation's latest stop is one, `model` the model it names, and `folder` the
    /// resolved folder of `folder::workspace`, found on this PC.
    pub fn new(usage_limit: bool, model: Option<&str>, folder: Option<&str>) -> Option<Self> {
        let model = model.filter(|m| {
            (1..=128).contains(&m.len())
                && model_length_valid(m)
                && m.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        })?;
        let folder = folder.filter(|path| crate::folder::is_local(path))?;
        usage_limit.then(|| Self {
            model: model.to_owned(),
            folder: folder.to_owned(),
        })
    }
    /// The model to go on with: the one that was blocked.
    pub fn model(&self) -> &str {
        &self.model
    }
    /// The folder to start in.
    pub fn folder(&self) -> &str {
        &self.folder
    }
}

/// Why a conversation cannot take a run now. The reference has one word for all but the held one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// The conversation's ID is none.
    Conversation,
    /// A run of this product goes on.
    LiveRun,
    /// `agy` is not there, not checked, or not the one that was checked.
    Engine,
    /// The desktop holds a history of it too.
    DesktopHistory,
    NotListed,
    /// A running `agy` has it open.
    HeldByAgy,
    HolderUnknown,
    NotIdle,
    /// Nothing keeps the run from spending AI credits.
    Credits,
    /// The stop names no model, or the conversation has no single folder here.
    NoTarget,
}
impl Hold {
    /// `loaded`'s word (`CliBackend.loaded`).
    pub fn loaded(self) -> Loaded {
        if self == Self::HeldByAgy {
            Loaded::Elsewhere
        } else {
            Loaded::Unknown
        }
    }
}
/// The facts behind `loaded`. `None` is one that could not be read, and holds like a no.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub conversation: &'a str,
    pub live_run: bool,
    /// Whether the `agy` found now is a checked one, and the one the caller checked.
    pub same_engine: Option<bool>,
    pub desktop_history: Option<bool>,
    pub listed: Option<bool>,
    pub holder: Holder,
    pub idle: Option<bool>,
    pub credits_safe: bool,
    pub target: Option<&'a Target>,
}
/// Whether the conversation can take a run (`CliBackend.loaded`), in the reference's order.
pub fn hold(facts: &Facts<'_>) -> Option<Hold> {
    if !is_uuid(facts.conversation) {
        Some(Hold::Conversation)
    } else if facts.live_run {
        Some(Hold::LiveRun)
    } else if facts.same_engine != Some(true) {
        Some(Hold::Engine)
    } else if facts.desktop_history != Some(false) {
        Some(Hold::DesktopHistory)
    } else if facts.listed != Some(true) {
        Some(Hold::NotListed)
    } else if facts.holder == Holder::Session {
        Some(Hold::HeldByAgy)
    } else if facts.holder != Holder::Nobody {
        Some(Hold::HolderUnknown)
    } else if facts.idle != Some(true) {
        Some(Hold::NotIdle)
    } else if !facts.credits_safe {
        Some(Hold::Credits)
    } else if facts.target.is_none() {
        Some(Hold::NoTarget)
    } else {
        None
    }
}

/// The recovery a run is for, from the core's durable row.
#[derive(Debug, Clone, PartialEq)]
pub struct Claim {
    pub interruption_id: String,
    pub conversation: String,
    pub home_key: String,
    pub marker: String,
    pub blocked_pool: Pool,
    /// The step of the stop.
    pub ordinal: u64,
}
impl Claim {
    /// Whether what was just read is still that very stop, and nothing came after it (`CliBackend._bound_stop`).
    ///
    /// `same_stop` is `source.failure_matches`, `interruption_id` the ID the core makes of the stop read now, and
    /// `latest_step` the newest step of any kind.
    pub fn is_at(
        &self,
        hold: Option<Hold>,
        same_stop: Option<bool>,
        interruption_id: Option<&str>,
        target: Option<&Target>,
        latest_step: Option<u64>,
    ) -> bool {
        hold.is_none()
            && same_stop == Some(true)
            && interruption_id == Some(self.interruption_id.as_str())
            && target.is_some_and(|t| pool_for_model(Some(t.model())) == self.blocked_pool)
            && latest_step == Some(self.ordinal)
    }
}

/// Whether the live reading lets a run start now (`CliBackend._quota_now`). `age` is the reading's, `credits_prevented`
/// the `ai_credits_safe` of `usage.probe_usage` with `agy`'s own stops read, and `stopped_at` the pool's newest stop.
pub fn quota_allows(
    now: f64,
    age: Option<f64>,
    reading: Option<&Pools>,
    pool: Pool,
    credits_prevented: Option<bool>,
    stopped_at: Option<f64>,
) -> bool {
    age.filter(|age| now.is_finite() && (0.0..=READING_SECONDS).contains(age))
        .is_some_and(|age| {
            credits_prevented == Some(true)
                && reading
                    .and_then(|all| all.get(pool))
                    .is_some_and(|entry| entry.available == Some(true))
                && stopped_at.is_none_or(|at| now - age >= at)
        })
}

/// The document of a run's own settings file (`CliBackend._settings`): no AI credits, and no tool approved by itself.
pub fn settings_document() -> Value {
    serde_json::json!({"useG1Credits": false, "toolPermission": PERMISSION_MODE})
}
/// The permission mode a run must come up in: nobody watches it, so nothing is approved by itself.
pub const PERMISSION_MODE: &str = "request-review";
