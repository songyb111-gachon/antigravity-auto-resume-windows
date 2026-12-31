//! `surfaces.py` (seat S7.3a): P10 - what this edition adds to the status, the tray, the diagnostics bundle, the bridge
//! and MCP. The module's docstring at the tag is the specification; every function below names the part it ports.
//!
//! * The badge (`edition`, `on`) on the status, the tray and the diagnostics bundle, codes only; the status adds the
//!   counts and the views the Advanced page and Pending read, the tray the meter, the notices and the update offer.
//! * The bridge is the Dashboard's: every `BridgeCommand` with the arguments it takes ([`ARGUMENTS`]), each answered by
//!   `crate::arming` or its card in `crate::control`.
//! * MCP is a model's: three tools that list or only ever turn something off ([`tools`]).
//!
//! What the courier's, the remote's and the saved accounts' cards reach of Windows - the Credential Manager, the
//! courier's launcher, a pairing code - is the entry points' [`World`] ([`install_world`], S7.3d); until one is
//! installed every card works over [`World::bare`], which reaches nothing real.

use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

use car_machine::domain::ids;
use car_machine::json::{Map, Str, Value};
use car_machine::pyval;
use car_policy::classify::gates::{HELD, WAIT, decode_gates};
use car_policy::plug::Surface;

use crate::arming::{ArmRequest, KeepRequest};
use crate::control::kit::{field, get, int, is, list, object, text, with};
use crate::control::resets::{self as kit, Result, arg, call, refusal};
use crate::control::{context::Live, meter};
use crate::state::Error;
use crate::vocabulary::{
    Actor, ArmingState, BridgeCommand, McpTool, Measurement, NoteCode, OffReason, Refusal, Verdict,
};

mod anchor_last;
pub mod anchor_view;
mod localproof_diag;
mod model;
pub mod supervised;
pub use anchor_last::*;
pub use model::*;

pub const BADGE_SURFACES: &[Surface] = &[Surface::Status, Surface::Tray, Surface::Diagnostics];
pub const REPORT: &str = "compat_report";
/// `updatecheck.CAPABILITY`, and the category compact_continue holds a full conversation under.
pub const UPDATE_CHECK: &str = "idle_update_check";
pub const COMPACT_KIND: &str = "terminal_invalid";
/// Pending's and History's rows read, and how long a conversation's kind is kept once read.
pub const ROWS_READ: i64 = 200;
pub const KIND_SECONDS: f64 = 600.0;

/// `ARGUMENTS[command]`: the arguments each bridge command takes; anything else refuses it.
pub fn arguments(command: BridgeCommand) -> &'static [&'static str] {
    use BridgeCommand as B;
    match command {
        B::AdvancedList
        | B::AdvancedDisarmAll
        | B::AdvancedRules
        | B::AdvancedSamples
        | B::AdvancedResets => &[],
        B::AdvancedWords => &["locale"],
        B::AdvancedStatement => &["capability", "locale"],
        B::AdvancedArm => &[
            "capability",
            "state",
            "revision",
            "generation",
            "engine_version",
            "warnings",
            "also",
            "keep_on",
        ],
        B::AdvancedDisarm | B::AdvancedWordings | B::AdvancedWatchLog => &["capability"],
        B::AdvancedWording => &["capability", "key", "words", "generation"],
        B::AdvancedCeiling => &["global_hourly", "generation"],
        B::Measure => &["measurement", "thread", "may_spend"],
        B::MeasureVerdict => &["measurement", "verdict", "note"],
        B::AdvancedOption => &["capability", "key", "value", "generation"],
        B::AdvancedRuleAdd => &["tag", "status_from", "status_to", "category", "generation"],
        B::AdvancedRuleRemove | B::AdvancedResetCancel | B::AdvancedResetGoOn => {
            &["rule", "generation"]
        }
        B::AdvancedKeepOn => &[
            "capability",
            "keep_on",
            "send_again",
            "generation",
            "confirmed",
        ],
        B::AdvancedSendNow | B::AdvancedHeadlessStop => &["interruption_id"],
        B::AdvancedResetAdd => &[
            "kind",
            "bucket",
            "minutes",
            "ordinal",
            "repeat",
            "ask_first",
            "thread_id",
            "words",
            "generation",
        ],
        B::AdvancedCreditNow => &["rule", "bucket", "minutes", "generation"],
        B::AdvancedKeepGoing
        | B::AdvancedPrompts
        | B::AdvancedEarlyCheck
        | B::AdvancedConversations
        | B::AdvancedRemotePairStart
        | B::AdvancedRemotePairState
        | B::AdvancedAccount
        | B::AdvancedAccountSwitch
        | B::AdvancedAccounts
        | B::AdvancedAccountsAdd
        | B::AdvancedAccountsSave
        | B::AdvancedAccountsRead
        | B::AdvancedPython
        | B::AdvancedPythonCheck
        | B::AdvancedPythonBack
        | B::AdvancedPowerTasks
        | B::AdvancedFleet
        | B::AdvancedCourier
        | B::AdvancedFeedRefresh => &[],
        B::AdvancedKeepGoingSet => &["thread_id", "count", "generation"],
        B::AdvancedKeepGoingStop => &["thread_id", "generation"],
        B::AdvancedChatCancel => &["thread_id", "chat_id", "generation"],
        B::AdvancedPromptAdd => &[
            "thread_id",
            "words",
            "trigger",
            "at",
            "every",
            "occurrences",
            "depends",
            "generation",
            "while_running",
            "images",
            "request_id",
        ],
        B::AdvancedPromptCancel | B::AdvancedPromptGoOn => &["prompt", "generation"],
        B::AdvancedReportBuild => &["login"],
        B::AdvancedReportSave => &["sha256", "path"],
        B::AdvancedReportCheck => &["sha256"],
        B::AdvancedReportSend => &["sha256", "writes", "word"],
        B::AdvancedReportJob => &["job"],
        B::AdvancedChatRead => &["thread_id"],
        B::AdvancedChatSend | B::AdvancedSteer => &["thread_id", "words", "generation"],
        B::AdvancedPromptFollow => &["prompt"],
        B::AdvancedApi => &["copy", "host", "copy_token"],
        B::AdvancedApiTokenNew => &["replace"],
        B::AdvancedAccountRestart => &["now"],
        B::AdvancedAccountsDelete => &["id", "all"],
        B::AdvancedAccountsSwitch => &["id"],
        B::AdvancedPythonUse => &["version"],
        B::AdvancedPowerTasksArm => &[
            "threads",
            "action",
            "grace_minutes",
            "failed",
            "interrupted",
            "generation",
        ],
        B::AdvancedFleetSave => &["alias", "folder", "generation"],
        B::AdvancedAnalytics => &["days"],
        B::AdvancedAnalyticsCsv => &["days", "path", "replace"],
        B::AdvancedPromptsClearDone => &["prompts", "generation"],
        B::AdvancedPromptEdit => &[
            "prompt",
            "words",
            "trigger",
            "at",
            "every",
            "occurrences",
            "depends",
            "while_running",
            "generation",
            "images",
            "revision",
        ],
        B::AdvancedCourierSave => &[
            "channel", "url", "token", "host", "port", "user", "password", "from", "to", "pair",
        ],
        B::AdvancedCourierForget | B::AdvancedCourierTest => &["channel"],
    }
}

// ------------------------------------------------------------------ the world of the cards that reach Windows

/// `run(arguments, seconds)`: the courier run and waited for.
pub type RunFn = Arc<dyn Fn(&[&str], i64) -> Option<i32> + Send + Sync>;
/// A read of Codex for an installation's paths.
pub type PathsFn<T> = Arc<dyn Fn(&car_config::Paths) -> T + Send + Sync>;
/// `restart(paths)`'s answer: what it came to, and how the app ended.
pub type Restarted = (&'static str, Option<&'static str>);
/// `start(arguments)`: the courier started.
pub type StartFn = Arc<dyn Fn(&[&str]) -> bool + Send + Sync>;
/// A job started on a thread of its own.
pub type SpawnFn = Arc<dyn Fn(Box<dyn FnOnce() + Send>) -> bool + Send + Sync>;

/// What the courier's, the remote's and the accounts' cards reach of Windows; the entry points' to hand (S7.3d).
#[derive(Clone)]
pub struct World {
    /// The Credential Manager (`credentials.Secrets`' backend).
    pub backend: Arc<dyn car_platform::credman::Backend>,
    /// Telegram's pairing code (`courier.telegram.pairing_code`).
    pub code: Arc<dyn Fn() -> String + Send + Sync>,
    /// The courier started with these arguments (`courier.launch.start`).
    pub start: StartFn,
    /// The courier run with these arguments and waited for (`courier.launch.run`).
    pub run: RunFn,
    /// The resident courier running (`courier.resident.running`).
    pub running: Arc<dyn Fn() -> bool + Send + Sync>,
    /// A watcher running here.
    pub watcher: Arc<dyn Fn() -> bool + Send + Sync>,
    /// This PC's own addresses, where the entry points know them.
    pub addresses: Option<Arc<dyn Fn() -> Vec<String> + Send + Sync>>,
    /// A new local API token.
    pub token: Arc<dyn Fn() -> String + Send + Sync>,
    /// `codex/account.read(paths)`: the account signed in, as Codex says it (an app-server session of its own).
    pub account_read: PathsFn<Value>,
    /// Seat v23w2 (V26): what the account card's read comes from, written out - the Codex home and the stamps of its
    /// sign-in file and config - or None where it cannot be told; the card shows a read Codex answered again while this
    /// stays the same (`control::account::card_read`). None in a world that cannot say it: every read asks Codex.
    pub account_stamp: Option<PathsFn<Option<String>>>,
    /// `codex/account.switch(paths)`: Codex's own sign-out and sign-in, and what it came to.
    pub account_switch: PathsFn<&'static str>,
    /// `codex/restart.busy(paths)`: why Codex may not be restarted now.
    pub restart_busy: PathsFn<Vec<&'static str>>,
    /// `codex/restart.restart(paths)`: (what the restart came to, how the app ended).
    pub restart_run: PathsFn<Restarted>,
    /// `threading.Thread(target=job, daemon=True).start()`; false where it could not start.
    pub spawn: SpawnFn,
    /// The Windows user's preferred UI languages (`GetUserPreferredUILanguages`, which `l10n` reads for `system`):
    /// none in the bare world, as car-control's system host (car-platform has no reader yet).
    pub windows_languages: Arc<dyn Fn() -> Vec<String> + Send + Sync>,
    /// `codex/swap.add_by_login(paths, store)`: Add an account's own `codex login` on a scratch home - the saved
    /// profile's id, or None.
    pub accounts_add: AddFn,
    /// `codex/swap.read_profile(paths, store, profile_id, now=)`: one saved account's usage read on a scratch home.
    pub accounts_read_one: ReadOneFn,
    /// `AutoSwitch(paths, store=, home=).put_in(profile_id, at, manual=True)`: a person's switch, and its outcome.
    pub accounts_put_in: PutInFn,
    /// `codex/restart.busy(paths, usage_waiting_ok=True)`: whether a person's switch must wait.
    pub accounts_busy: PathsFn<bool>,
    /// `swap.other_engines(swap._inventory(), app_open=True)`: another Codex engine runs that may use this home.
    pub other_engine: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The runtime's measurement seams for one run (`Runtime(paths)` with no `measure_*=`: the live builders, S7.3d2).
    /// None: no entry point handed them, so `live_backend` cannot be reached - the run raises, as the reference's does
    /// where the live builders are refused, and the surface says STATE_UNAVAILABLE.
    pub measuring: Option<MeasuringFn>,
}

/// The seams of one measurement run, made afresh for each.
pub type MeasuringFn = Arc<dyn Fn() -> crate::control::context::Made + Send + Sync>;

/// The saved accounts' Add an account.
pub type AddFn = Arc<
    dyn Fn(
            &car_config::Paths,
            &crate::profiles::Profiles,
        ) -> std::result::Result<Option<String>, crate::codex::authfile::Fault>
        + Send
        + Sync,
>;
/// One saved account's usage read: (paths, store, profile id, now).
pub type ReadOneFn = Arc<
    dyn Fn(
            &car_config::Paths,
            &crate::profiles::Profiles,
            &str,
            i64,
        ) -> std::result::Result<Map, crate::codex::authfile::Fault>
        + Send
        + Sync,
>;
/// A person's switch: (paths, the Codex home, profile id, at) - the switch's outcome word.
pub type PutInFn = Arc<
    dyn Fn(
            &car_config::Paths,
            &std::path::Path,
            &str,
            i64,
        ) -> std::result::Result<&'static str, crate::codex::authfile::Fault>
        + Send
        + Sync,
>;

impl World {
    /// No entry point handed one: an empty Credential Manager of this process's own, no courier, no watcher, and
    /// no Codex asked (an account read says Codex could not be asked; a switch or a restart fails).
    pub fn bare() -> World {
        World {
            backend: Arc::new(car_platform::credman::Memory::default()),
            code: Arc::new(String::new),
            start: Arc::new(|_| false),
            run: Arc::new(|_, _| None),
            running: Arc::new(|| false),
            watcher: Arc::new(|| false),
            addresses: None,
            token: Arc::new(String::new),
            account_read: Arc::new(|_| crate::codex::account::parse(&Value::Null)),
            account_stamp: None,
            account_switch: Arc::new(|_| crate::codex::account::FAILED),
            restart_busy: Arc::new(|_| vec![crate::codex::restart::UNKNOWN]),
            restart_run: Arc::new(|_| (crate::codex::restart::FAILED, None)),
            spawn: Arc::new(|job| {
                // D15: what escapes the job ends its thread quietly, as an escaped exception ended the reference's
                car_machine::stack::try_spawn_deep("account-switch", move || {
                    let _ = car_machine::caught::catch(job);
                })
                .is_ok()
            }),
            windows_languages: Arc::new(Vec::new),
            accounts_add: Arc::new(|_, _| Ok(None)),
            accounts_read_one: Arc::new(|_, _, _, _| {
                let mut found = Map::new();
                found.insert(Str::new("present"), Value::Null);
                Ok(found)
            }),
            accounts_put_in: Arc::new(|_, _, _, _| Ok(crate::codex::swap::FAILED)),
            accounts_busy: Arc::new(|_| true),
            other_engine: Arc::new(|| false),
            measuring: None,
        }
    }
}

static WORLD: OnceLock<World> = OnceLock::new();

/// The entry points' world, once (S7.3d).
pub fn install_world(world: World) -> bool {
    WORLD.set(world).is_ok()
}

/// The world the cards reach: the installed one, else [`World::bare`].
pub fn world() -> World {
    WORLD.get().cloned().unwrap_or_else(World::bare)
}

// ------------------------------------------------------------------ answer

/// `answer(runtime, name, facts)`: what this edition shows on surface `name`, or None for DEFER. Err is what the
/// reference lets out (the plug's hook then fails, as a Python hook that raised).
pub fn answer(runtime: &dyn Live, name: Surface, facts: &Value) -> Result<Option<Value>> {
    match name {
        Surface::Diagnostics => return Ok(Some(Value::Object(diagnostics(runtime)))),
        Surface::Status => return status(runtime).map(|shown| Some(Value::Object(shown))),
        Surface::Tray => {
            let mut shown = badge(runtime);
            for part in [
                meter_view(runtime)?,
                notice_view(runtime),
                update_view(runtime),
                account_view(runtime),
                autoswitch_view(runtime),
            ] {
                shown.extend(part);
            }
            return Ok(Some(Value::Object(shown)));
        }
        _ => {}
    }
    let Value::Object(_) = facts else {
        return Ok(None);
    };
    match name {
        Surface::Bridge => bridge(runtime, &field(facts, "command"), &field(facts, "argument")),
        Surface::Mcp => mcp(runtime, facts),
        _ => Ok(None),
    }
}

// ------------------------------------------------------------------ the badge and the views

/// `badge(runtime)`: which edition this is, and how many capabilities are armed. Codes only.
pub fn badge(runtime: &dyn Live) -> Map {
    let on = runtime
        .states(false, &[])
        .0
        .iter()
        .filter(|(_, state)| *state == ArmingState::Armed)
        .count();
    let mut shown = Map::new();
    shown.insert(Str::new("edition"), text("advanced"));
    shown.insert(Str::new("on"), int(on as i64));
    shown
}

fn armed(runtime: &dyn Live, capability: &str) -> bool {
    runtime.states(false, &[]).get(capability) == Some(ArmingState::Armed)
}

/// `status(runtime)`.
pub fn status(runtime: &dyn Live) -> Result<Map> {
    let mut shown = badge(runtime);
    shown.extend(crate::control::resets::counts(runtime));
    shown.extend(crate::control::prompts::counts(runtime));
    shown.extend(meter_view(runtime)?);
    shown.extend(feed_view(runtime));
    shown.extend(fleet_view(runtime));
    let found = runs(runtime);
    if !found.is_empty() {
        shown.insert(Str::new("runs"), Value::Array(found));
    }
    shown.extend(rows(runtime));
    shown.extend(crate::control::earlycheck::view(runtime));
    // `anchor.view(runtime)`: the stamps read only while it stands on.
    let anchored = armed(runtime, anchor_view::CAPABILITY);
    let now = if anchored { runtime.now() } else { 0.0 };
    let stamped = |key: crate::vocabulary::OptionKey| -> Option<Value> {
        runtime
            .state()
            .stamped(&text(anchor_view::CAPABILITY), &text(key.as_str()))
            .ok()
    };
    shown.extend(anchor_shown(runtime, anchored, &stamped, now));
    let supervised = armed(runtime, supervised::CAPABILITY);
    let there = |pid: i64| {
        u32::try_from(pid).is_ok_and(|pid| car_platform::kernel::process_identity(pid).is_ok())
    };
    if let Ok(found) = supervised::view(
        supervised,
        std::path::Path::new(&runtime.paths().logs_dir),
        &there,
    )
    .into_object()
    {
        shown.extend(found);
    }
    // v0.6.27 betas: the Goal channel's tries per engine (#70, seat goaldiag) and what this PC proved of each narrowed
    // capability (seat localproof), the rows Diagnostics' export carries, so the Diagnostics page shows them.
    shown.extend(localproof_diag::beta_rows(runtime));
    Ok(shown)
}

/// `meter_view(runtime)`: the usage meter's last reading, for the tooltip and the popup - only while the meter is on.
pub fn meter_view(runtime: &dyn Live) -> Result<Map> {
    use meter::{METER, NOTICE_FOR, PAUSE, WRAP_UP};
    let mut answer = Map::new();
    let states = runtime.states(false, &[]);
    if states.get(METER) != Some(ArmingState::Armed) {
        return Ok(answer);
    }
    let read = || -> Result<_> {
        let rows = kit::state(runtime, "meter")?.meter()?;
        let now = runtime.now();
        let mut options = Vec::new();
        for capability in [METER, WRAP_UP, PAUSE] {
            options.push((
                capability,
                kit::state(runtime, "options")?.options(&text(capability))?,
            ));
        }
        Ok((rows, now, options))
    };
    let Ok((mut rows, now, options)) = read() else {
        return Ok(answer);
    };
    if rows.is_empty() {
        return Ok(answer);
    }
    let option_of = |capability: &str| -> &Map {
        &options
            .iter()
            .find(|(id, _)| *id == capability)
            .expect("the three stages")
            .1
    };
    let on: Vec<(&str, Vec<i64>)> = [METER, WRAP_UP, PAUSE]
        .into_iter()
        .map(|capability| (capability, meter::acting(option_of(capability))))
        .collect();
    let acting_of = |capability: &str| -> &Vec<i64> {
        &on.iter()
            .find(|(id, _)| *id == capability)
            .expect("stage")
            .1
    };
    let current: Vec<(Value, Value)> = match runtime.current_windows(&rows) {
        Some(found) => found,
        None => rows.iter().map(|(key, _)| key.clone()).collect(),
    };
    rows.sort_by(|(a, _), (b, _)| {
        pyval::order(&a.0, &b.0)
            .ok()
            .flatten()
            .unwrap_or(Ordering::Equal)
            .then_with(|| {
                pyval::order(&a.1, &b.1)
                    .ok()
                    .flatten()
                    .unwrap_or(Ordering::Equal)
            })
    });
    let (mut shown, mut notices) = (Vec::new(), Vec::new());
    for ((bucket, minutes), row) in &rows {
        let acts = current
            .iter()
            .any(|(b, m)| pyval::eq(b, bucket) && pyval::eq(m, minutes));
        let mut band = "none";
        for (capability, word) in [(PAUSE, "pause"), (WRAP_UP, "wrap_up"), (METER, "warn")] {
            let in_on = crate::control::kit::small(minutes)
                .is_some_and(|minutes| acting_of(capability).contains(&minutes));
            if acts && in_on && states.get(capability) == Some(ArmingState::Armed) {
                let threshold = meter::percent(option_of(capability), capability, minutes);
                // The audit's F20 (seat fixb): a damaged meter row (a percentage that is no number) leaves the meter
                // out, as an unreadable state does; the reference asked `usage.reached` outside its try and the
                // status's and the tray's surface raised.
                let Ok(reached) = meter::reached(row, threshold.as_ref(), now) else {
                    return Ok(Map::new());
                };
                if reached {
                    band = word;
                    break;
                }
            }
        }
        shown.push(object(vec![
            ("bucket", bucket.clone()),
            ("window_minutes", minutes.clone()),
            ("used_percent", get(row, "used_percent")),
            ("reset_at", get(row, "reset_at")),
            ("band", text(band)),
        ]));
        let warned = get(row, "warned_at");
        let reset = get(row, "reset_at");
        let recent = crate::state::freshness::number_of(&warned)
            .is_some_and(|at| 0.0 <= now - at && now - at < NOTICE_FOR);
        if acts
            && recent
            && pyval::eq(&get(row, "warned_reset_at"), &reset)
            && !matches!(reset, Value::Null)
        {
            let key = format!(
                "{}:{}:{}",
                crate::state::py::py_str(bucket),
                crate::state::freshness::number_of(minutes).map_or(0, |at| at.trunc() as i64),
                crate::state::freshness::number_of(&reset).map_or(0, |at| at.trunc() as i64)
            );
            notices.push(object(vec![
                ("key", text(&key)),
                ("window_minutes", minutes.clone()),
                ("used_percent", get(row, "used_percent")),
                ("reset_at", reset),
                ("kind", text("warn")),
                ("at", warned),
            ]));
        }
    }
    if states.get(PAUSE) == Some(ArmingState::Armed) {
        let said = runtime.stop_notices(now).unwrap_or_default();
        for notice in said {
            notices.push(with(notice, vec![("used_percent", Value::Null)]));
        }
    }
    let read_at: Vec<Value> = rows.iter().map(|(_, row)| get(row, "read_at")).collect();
    let refs: Vec<&Value> = read_at.iter().collect();
    let newest = pyval::max(&refs)
        .cloned()
        .map_err(|class| Error::python(class, ""))?;
    answer.insert(
        Str::new("meter"),
        object(vec![
            ("read_at", newest),
            ("windows", Value::Array(shown)),
            ("notices", Value::Array(notices)),
        ]),
    );
    Ok(answer)
}

/// `notice_view(runtime)`: {"notice": {"open_codex": true, "chat": true}}, each only while it holds; {} otherwise.
pub fn notice_view(runtime: &dyn Live) -> Map {
    let mut found = Map::new();
    let open = crate::control::opencodex::CAPABILITY;
    if runtime.registry().get(open).is_some()
        && armed(runtime, open)
        && runtime.opens_codex() == Some(true)
    {
        found.insert(Str::new("open_codex"), Value::Bool(true));
    }
    let chat = crate::control::chat::CAPABILITY;
    if runtime.registry().get(chat).is_some() && armed(runtime, chat) {
        found.insert(Str::new("chat"), Value::Bool(true));
    }
    let mut answer = Map::new();
    if !found.is_empty() {
        answer.insert(Str::new("notice"), Value::Object(found));
    }
    answer
}

/// `update_view(runtime)`: what the weekly update check offers, while it stands on and offered one.
pub fn update_view(runtime: &dyn Live) -> Map {
    let capability = UPDATE_CHECK;
    let mut answer = Map::new();
    if runtime.registry().get(capability).is_none() || !armed(runtime, capability) {
        return answer;
    }
    let Some((version, prerelease)) = runtime.update_offered() else {
        return answer;
    };
    let notice = object(vec![
        ("key", text(&format!("update:{version}"))),
        ("version", text(&version)),
        ("prerelease", Value::Bool(prerelease)),
    ]);
    answer.insert(
        Str::new("update"),
        object(vec![("notices", Value::Array(vec![notice]))]),
    );
    answer
}

/// `{name: {"notices": [dict(found)]}}` for a code's notice, while its capability stands on.
fn notices_of(runtime: &dyn Live, capability: &str, name: &str, found: Option<Value>) -> Map {
    let mut answer = Map::new();
    if runtime.registry().get(capability).is_none() || !armed(runtime, capability) {
        return answer;
    }
    if let Some(found @ Value::Object(_)) = found
        && pyval::truthy(&found)
    {
        answer.insert(
            Str::new(name),
            object(vec![("notices", Value::Array(vec![found]))]),
        );
    }
    answer
}

/// `autoswitch_view(runtime)`.
pub fn autoswitch_view(runtime: &dyn Live) -> Map {
    let capability = crate::control::autoswitch::CAPABILITY;
    if runtime.registry().get(capability).is_none() || !armed(runtime, capability) {
        return Map::new();
    }
    let found = runtime.autoswitch_notice();
    notices_of(runtime, capability, "autoswitch", found)
}

/// `account_view(runtime)`.
pub fn account_view(runtime: &dyn Live) -> Map {
    let capability = crate::control::account::CAPABILITY;
    if runtime.registry().get(capability).is_none() || !armed(runtime, capability) {
        return Map::new();
    }
    let found = runtime.account_notice();
    notices_of(runtime, capability, "account", found)
}

/// `diagnostics(runtime)`: the badge, the samples, the watched capabilities' log and the automatic check's grade - and,
/// in the v0.6.27 betas, the Goal channel's tries and what this PC proved (`localproof_diag::beta_rows`).
pub fn diagnostics(runtime: &dyn Live) -> Map {
    let mut shown = badge(runtime);
    let found = runtime.arming().samples_view();
    let samples = field(&found, "samples");
    if pyval::truthy(&samples) {
        shown.insert(Str::new("samples"), samples);
    }
    let watch =
        crate::watchlog::exported_with(runtime.state(), Some(runtime.faults()), runtime.now())
            .unwrap_or_default();
    if !watch.is_empty() {
        shown.insert(
            Str::new("watch"),
            Value::Array(watch.into_iter().map(Value::Object).collect()),
        );
    }
    if let Ok(Some(check)) =
        crate::autocheck::diagnostics(std::path::Path::new(&runtime.paths().advanced_dir))
        && pyval::truthy(&check)
    {
        shown.insert(Str::new("auto_check"), check);
    }
    // v0.6.27 betas (#70; seat localproof): the Goal channel's tries and the narrowed capabilities' counts, where seen.
    shown.extend(localproof_diag::beta_rows(runtime));
    // v0.6.27 beta.2 (seat nu-b, NU7): the advanced compatibility data kept as old, only where such a document is kept.
    if let Some(old) = runtime.arming().compat_data_view() {
        shown.insert(Str::new("compat_data"), old);
    }
    shown
}

/// `feed_view(runtime)`: what OpenAI's status page last said, only while something is wrong or it could not be read.
pub fn feed_view(runtime: &dyn Live) -> Map {
    use crate::courier::feed;
    let mut answer = Map::new();
    if runtime.registry().get(feed::CAPABILITY).is_none() || !armed(runtime, feed::CAPABILITY) {
        return answer;
    }
    let Ok(row) = kit::state(runtime, "feed").and_then(feed::read) else {
        return answer;
    };
    let row = row.map_or(Value::Null, Value::Object);
    if feed::unreached(&row) {
        answer.insert(
            Str::new("feed"),
            object(vec![
                ("word", Value::Null),
                ("codex_word", Value::Null),
                ("incidents", Value::Null),
                ("checked_at", field(&row, "checked_at")),
                ("reached", Value::Bool(false)),
            ]),
        );
        return answer;
    }
    let wrong =
        |name: &str| crate::control::kit::among(&field(&row, name), &["degraded", "outage"]);
    if !pyval::truthy(&row) || !(wrong("word") || wrong("codex_word")) {
        return answer;
    }
    answer.insert(
        Str::new("feed"),
        object(vec![
            ("word", field(&row, "word")),
            ("codex_word", field(&row, "codex_word")),
            ("incidents", field(&row, "incidents")),
            ("checked_at", field(&row, "checked_at")),
            ("reached", Value::Bool(true)),
        ]),
    );
    answer
}

/// `fleet_view(runtime)`: {"fleet_on": True} while See your other PCs is on.
pub fn fleet_view(runtime: &dyn Live) -> Map {
    let mut answer = Map::new();
    let capability = crate::control::fleet::CAPABILITY;
    if runtime.registry().get(capability).is_some() && armed(runtime, capability) {
        answer.insert(Str::new("fleet_on"), Value::Bool(true));
    }
    answer
}

/// `headless_stop(runtime, interruption_id)`: advanced-headless-stop.
pub fn headless_stop(runtime: &dyn Live, interruption_id: &Value) -> Result<Value> {
    if !ids::is_interruption_id(interruption_id, false) {
        return Ok(refusal(Refusal::InvalidRequest));
    }
    let at = Value::Float(runtime.now());
    let stopped = match call(
        runtime,
        "run_stop",
        std::slice::from_ref(interruption_id),
        &[("at", at)],
    ) {
        Ok(stopped) => stopped,
        Err(error) if error.is_state() => return Ok(refusal(Refusal::StateUnavailable)),
        Err(error) => return Err(error),
    };
    if !pyval::truthy(&stopped) {
        return Ok(refusal(Refusal::NotOn));
    }
    kit::wake(runtime);
    Ok(object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
    ]))
}

/// `runs(runtime)`: the turns run here now, as Pending shows them.
pub fn runs(runtime: &dyn Live) -> Vec<Value> {
    let Ok(found) = call(runtime, "runs", &[], &[("live", Value::Bool(true))]) else {
        return Vec::new();
    };
    list(&found)
        .iter()
        .map(|row| {
            object(vec![
                ("interruption_id", get(row, "interruption_id")),
                ("capability", get(row, "capability")),
                ("started_at", get(row, "started_at")),
                ("ends_by", get(row, "ends_by")),
                (
                    "stopping",
                    Value::Bool(!matches!(get(row, "stop_requested_at"), Value::Null)),
                ),
            ])
        })
        .collect()
}

// ------------------------------------------------------------------ Pending's and History's rows

/// `_KINDS`: {(Codex home, conversation id): (its kind or None, when it was read)}, for the life of the process.
type Kinds = HashMap<(String, String), (Option<&'static str>, f64)>;

mod session_rows;

fn kinds() -> &'static Mutex<Kinds> {
    static KINDS: OnceLock<Mutex<Kinds>> = OnceLock::new();
    KINDS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn monotonic() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// `rows(runtime)`: what Pending and History say beside a row this edition had a hand in, keyed by interruption id.
pub fn rows(runtime: &dyn Live) -> Map {
    /// `registry.MODEL_FALLBACK.id`, `OTHER_SESSIONS.id`, `COMPACT_CONTINUE.id`.
    mod capability {
        pub const MODEL_FALLBACK: &str = "model_fallback";
        pub const OTHER_SESSIONS: &str = "other_sessions";
        pub const COMPACT_CONTINUE: &str = "compact_continue";
    }
    let mut shown = Map::new();
    let states = runtime.states(false, &[]);
    let owed: Vec<Value> = call(
        runtime,
        "runs_owed",
        &[text(capability::MODEL_FALLBACK)],
        &[],
    )
    .map(|found| {
        list(&found)
            .iter()
            .filter(|row| !matches!(get(row, "ended_at"), Value::Null))
            .map(|row| get(row, "interruption_id"))
            .collect()
    })
    .unwrap_or_default();
    if !owed.is_empty() {
        shown.insert(Str::new("model_not_restored"), Value::Array(owed));
    }
    let silent = silent(runtime);
    if !silent.is_empty() {
        shown.insert(Str::new("silent"), Value::Array(silent));
    }
    let kinds_wanted = states.state_of(capability::OTHER_SESSIONS) != ArmingState::Off;
    let compact_wanted = states.state_of(capability::COMPACT_CONTINUE) == ArmingState::Armed;
    let background = [
        "headless_run",
        "compact_continue",
        "model_fallback",
        "goal_continuation",
    ]
    .iter()
    .any(|id| states.state_of(id) == ArmingState::Armed);
    if !(kinds_wanted || compact_wanted || background) {
        return shown;
    }
    let Ok(listed) = listed(runtime) else {
        return shown;
    };
    session_rows::add(runtime, &listed, &mut shown, kinds_wanted, background);
    if compact_wanted {
        let compacting: Vec<Value> = listed
            .iter()
            .filter(|row| compacting(row))
            .map(|row| get(row, "interruption_id"))
            .collect();
        if !compacting.is_empty() {
            shown.insert(Str::new("compacting"), Value::Array(compacting));
        }
    }
    shown
}

/// `_silent(runtime, store)`: the interruptions a turn run here continued with no words, proved by id.
fn silent(runtime: &dyn Live) -> Vec<Value> {
    let Ok(found) = call(
        runtime,
        "runs",
        &[],
        &[("live", Value::Bool(false)), ("limit", int(ROWS_READ))],
    ) else {
        return Vec::new();
    };
    let keys: Vec<Value> = list(&found)
        .iter()
        .filter(|row| {
            crate::control::kit::among(
                &get(row, "capability"),
                &["headless_run", "compact_continue"],
            ) && !matches!(get(row, "ended_at"), Value::Null)
        })
        .map(|row| get(row, "interruption_id"))
        .collect();
    if keys.is_empty() {
        return Vec::new();
    }
    let Ok(store) = kit::core(runtime) else {
        return Vec::new();
    };
    let mut proved = Vec::new();
    for key in keys {
        let Some(text_key) = (match &key {
            Value::Str(text) => text.as_str().map(str::to_owned),
            _ => None,
        }) else {
            return Vec::new();
        };
        match store.get(&text_key) {
            Ok(Some(row)) => {
                if is(
                    &get(&row, "recovery_client_id"),
                    &ids::continuation_client_id(&text_key),
                ) {
                    proved.push(key);
                }
            }
            Ok(None) => {}
            Err(_) => return Vec::new(),
        }
    }
    proved
}

/// `_compacting(row)`: a full conversation compact_continue holds for the person's /compact.
fn compacting(row: &Map) -> bool {
    if !is(&get(row, "category"), COMPACT_KIND)
        || !crate::control::kit::among(
            &get(row, "state"),
            car_machine::vocab_gen::domain_states::WAITING,
        )
        || !pyval::truthy(&get(row, "gate_eval"))
    {
        return false;
    }
    decode_gates(&get(row, "gate_eval"))
        .get("thread_available")
        .cloned()
        == Some((WAIT.to_owned(), HELD.to_owned()))
}

/// `_listed(runtime, store)`: the records Pending and History list, each once.
fn listed(runtime: &dyn Live) -> Result<Vec<Map>> {
    // A test's patch of the reference's `surfaces._listed` answers first (crate::asked; never in the product).
    if let Some(found) = crate::asked::ask("surfaces._listed", &[]) {
        return match found.map(Value::into_array) {
            Ok(Ok(rows)) => Ok(rows
                .into_iter()
                .filter_map(|row| row.into_object().ok())
                .collect()),
            Ok(Err(_)) => Err(Error::python("TypeError", "the test's _listed is no list")),
            Err(class) => Err(Error::python(
                crate::control::resets::class_of(&class),
                "the test's _listed raised",
            )),
        };
    }
    let store = kit::core(runtime)?;
    let failed = |_| Error::state("cannot read core's state");
    let mut found = store.pending_of(session_rows::LISTED).map_err(failed)?;
    found.extend(
        store
            .history_of(false, ROWS_READ, session_rows::LISTED)
            .map_err(failed)?,
    );
    let mut seen: Vec<Value> = Vec::new();
    let mut once = Vec::new();
    for row in found {
        let key = get(&row, "interruption_id");
        if !seen.iter().any(|each| pyval::eq(each, &key)) {
            seen.push(key);
            once.push(row);
        }
    }
    Ok(once)
}

/// `_source(runtime)`: the Codex home's reader `_kind` asks - `LocalSource(inuse.home(paths))`, or where a test
/// replaced the reference's `surfaces._source` (crate::asked; never in the product) the test's reader, asked by number.
enum Reader {
    Local(car_codex::source::LocalSource),
    Asked { home: String, object: Value },
}

impl Reader {
    /// None where it cannot be made (the reference's raise, which says no kinds).
    fn of(runtime: &dyn Live) -> Option<Reader> {
        match crate::asked::ask("surfaces._source", &[]) {
            Some(Ok(found)) => Some(Reader::Asked {
                home: match pyval::get(&found, "home") {
                    Ok(Value::Str(home)) => home.as_str().unwrap_or_default().to_owned(),
                    _ => String::new(),
                },
                object: pyval::get(&found, "object").ok()?.clone(),
            }),
            Some(Err(_)) => None,
            None => {
                let home = kit::codex_home(runtime).ok()?;
                car_codex::source::LocalSource::new(crate::codex::home::codex_os(), &home, None)
                    .ok()
                    .map(Reader::Local)
            }
        }
    }

    fn home(&self) -> String {
        match self {
            Reader::Local(source) => source.home.clone(),
            Reader::Asked { home, .. } => home.clone(),
        }
    }

    /// `source.taken(thread_id, kinds)` as a truth; None where it raised.
    fn taken(&self, thread: &str, kinds: &BTreeSet<String>) -> Option<bool> {
        match self {
            Reader::Local(source) => source.taken(thread, kinds, None).ok(),
            Reader::Asked { object, .. } => {
                let kinds = Value::Array(kinds.iter().map(|kind| text(kind)).collect());
                match crate::asked::ask(
                    "surfaces._source.taken",
                    &[object.clone(), text(thread), kinds],
                )? {
                    Ok(found) => Some(pyval::truthy(&found)),
                    Err(_) => None,
                }
            }
        }
    }
}

/// `_kind(source, thread_id)`: "cli" or "ide" for a conversation of a terminal's Codex TUI or of VS Code, kept
/// KIND_SECONDS; Err (None) where it cannot be read.
fn kind_of(source: &Reader, thread: &Value) -> Option<Option<&'static str>> {
    let thread = match thread {
        Value::Str(text) => text.as_str()?.to_owned(),
        _ => return None,
    };
    let key = (source.home(), thread.clone());
    let now = monotonic();
    if let Some((kind, at)) = kinds()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        && 0.0 <= now - at
        && now - at < KIND_SECONDS
    {
        return Some(*kind);
    }
    let mut found = None;
    if !source.taken(&thread, &BTreeSet::new())? {
        for kind in ["cli", "agent_host", "ide"] {
            if source.taken(&thread, &BTreeSet::from([kind.to_owned()]))? {
                found = Some(kind);
                break;
            }
        }
    }
    let mut held = kinds().lock().unwrap_or_else(PoisonError::into_inner);
    if held.len() > 4096 {
        held.clear();
    }
    held.insert(key, (found, now));
    Some(found)
}

// ------------------------------------------------------------------ the Dashboard

thread_local! {
    /// A test seam (seat proxy5j2, the advanced proxy; the product sets none): the environment of the process that asked
    /// - the variables `l10n` reads - where it is another process than this one ([`with_environ`]).
    static ENVIRON: std::cell::RefCell<Option<HashMap<String, String>>> = const { std::cell::RefCell::new(None) };
}

/// `body` with [`locale`] reading the language variables of `environ` (a name absent is unset), not this process's own.
pub fn with_environ<R>(environ: Option<HashMap<String, String>>, body: impl FnOnce() -> R) -> R {
    struct Restore(Option<HashMap<String, String>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let before = self.0.take();
            ENVIRON.with(|held| *held.borrow_mut() = before);
        }
    }
    let before = ENVIRON.with(|held| std::mem::replace(&mut *held.borrow_mut(), environ));
    let _restore = Restore(before);
    body()
}

/// `_locale(asked)`: the Interface language the window names, else the one this process resolves to.
fn locale(asked: &Value) -> &'static str {
    let said = ENVIRON.with(|held| held.borrow().clone());
    let environ = |name: &str| match &said {
        Some(variables) => variables.get(name).cloned(),
        None => std::env::var(name).ok(),
    };
    let languages = world().windows_languages;
    let windows = || languages();
    match asked {
        Value::Str(text) if !text.is_empty() => {
            car_words::l10n::resolve(text.as_str(), &environ, &windows)
        }
        _ => car_words::l10n::current(&environ, &windows),
    }
}

fn dashboard() -> Value {
    text(Actor::Dashboard.as_str())
}

/// `bridge(runtime, command, argument)`.
pub fn bridge(runtime: &dyn Live, command: &Value, argument: &Value) -> Result<Option<Value>> {
    let Some(command) = (match command {
        Value::Str(text) => text.as_str().and_then(BridgeCommand::parse),
        _ => None,
    }) else {
        return Ok(None);
    };
    let Value::Object(argument) = argument else {
        return Ok(None);
    };
    let allowed = arguments(command);
    if argument
        .keys()
        .any(|key| !key.as_str().is_some_and(|key| allowed.contains(&key)))
    {
        return Ok(Some(refusal(Refusal::InvalidRequest)));
    }
    Ok(Some(dispatch(runtime, command, argument)?))
}

fn dispatch(runtime: &dyn Live, command: BridgeCommand, argument: &Map) -> Result<Value> {
    use crate::control as card;
    use BridgeCommand as B;
    let a = |name: &str| arg(argument, name);
    let flag = |name: &str| argument.get(name).cloned().unwrap_or(Value::Bool(false));
    let arming = runtime.arming();
    let world = world();
    let secrets = crate::credentials::Secrets::new(runtime.registry(), world.backend.clone());
    let seams = card::courier::Seams {
        code: world.code.as_ref(),
        start: world.start.as_ref(),
        run: world.run.as_ref(),
    };
    let card_seams = card::remote::CardSeams {
        running: world.running.as_ref(),
        watcher: world.watcher.as_ref(),
        addresses: world
            .addresses
            .as_deref()
            .map(|found| found as &dyn Fn() -> Vec<String>),
        token: world.token.as_ref(),
    };
    Ok(match command {
        B::AdvancedReportBuild
        | B::AdvancedReportSave
        | B::AdvancedReportCheck
        | B::AdvancedReportSend
        | B::AdvancedReportJob => report(runtime, command, &Value::Object(argument.clone())),
        B::AdvancedList => with(arming.listing(), vec![("done", Value::Bool(true))]),
        B::AdvancedWords => {
            let locale = locale(&a("locale"));
            let words = runtime
                .arming()
                .catalogs()
                .words(Some(locale))
                .map_err(|_| Error::python("UnicodeDecodeError", "a catalog could not be read"))?;
            let words = Value::Object(
                words
                    .into_iter()
                    .map(|(key, value)| (Str::new(&key), text(&value)))
                    .collect(),
            );
            object(vec![
                ("done", Value::Bool(true)),
                ("locale", text(locale)),
                ("words", words),
            ])
        }
        B::AdvancedStatement => {
            let capability = a("capability");
            let definition = match &capability {
                Value::Str(text) => text.as_str().and_then(|id| runtime.registry().get(id)),
                _ => None,
            };
            let Some(definition) = definition else {
                return Ok(refusal(Refusal::UnknownCapability));
            };
            let locale = locale(&a("locale"));
            let statement = arming
                .statement(definition, Some(locale))
                .map_err(|_| Error::python("UnicodeDecodeError", "a catalog could not be read"))?;
            with(statement, vec![("done", Value::Bool(true))])
        }
        B::AdvancedArm => arming
            .arm(&ArmRequest {
                capability: a("capability"),
                state: a("state"),
                revision: a("revision"),
                generation: a("generation"),
                acknowledged_version: a("engine_version"),
                warnings: a("warnings"),
                also: a("also"),
                keep_on: flag("keep_on"),
                actor: dashboard(),
            })
            .map_err(|_| Error::python("UnicodeDecodeError", "a catalog could not be read"))?,
        B::AdvancedDisarm => arming.disarm(&a("capability"), &dashboard()),
        B::AdvancedWordings => arming.wordings_view(&a("capability")),
        B::AdvancedWording => arming.set_wording(
            &a("capability"),
            &a("key"),
            &a("words"),
            &a("generation"),
            &dashboard(),
        ),
        B::AdvancedDisarmAll => arming.all_off(&dashboard()),
        B::Measure => measure(runtime, &a("measurement"), &a("thread"), flag("may_spend")),
        B::MeasureVerdict => measure_verdict(runtime, &a("measurement"), &a("verdict"), &a("note")),
        B::AdvancedOption => arming.set_option(
            &a("capability"),
            &a("key"),
            &a("value"),
            &a("generation"),
            &dashboard(),
        ),
        B::AdvancedRules => arming.rules_view(),
        B::AdvancedRuleAdd => arming.add_rule(
            &a("tag"),
            &a("status_from"),
            &a("status_to"),
            &a("category"),
            &a("generation"),
            &dashboard(),
        ),
        B::AdvancedRuleRemove => arming.remove_rule(&a("rule"), &a("generation"), &dashboard()),
        B::AdvancedSamples => arming.samples_view(),
        B::AdvancedSendNow => card::sendnow::request(runtime, &a("interruption_id"))?,
        B::AdvancedHeadlessStop => headless_stop(runtime, &a("interruption_id"))?,
        B::AdvancedEarlyCheck => card::earlycheck::check(runtime),
        B::AdvancedChatRead => card::chat::view(runtime, &a("thread_id"))?,
        B::AdvancedChatSend => card::chat::add(runtime, argument)?,
        B::AdvancedChatCancel => card::chat::cancel(runtime, argument)?,
        B::AdvancedConversations => card::conversations::view(runtime)?,
        B::AdvancedWatchLog => Value::Object(crate::watchlog::view_with(
            runtime.state(),
            Some(runtime.faults()),
            &a("capability"),
            runtime.now(),
        )?),
        B::AdvancedResets => card::resets::view(runtime),
        B::AdvancedResetAdd => card::resets::add(runtime, argument)?,
        B::AdvancedResetCancel => card::resets::cancel(runtime, &a("rule"), &a("generation"))?,
        B::AdvancedResetGoOn => card::resets::go_on(runtime, &a("rule"), &a("generation"))?,
        B::AdvancedCreditNow => card::resets::credit_now(runtime, argument)?,
        B::AdvancedSteer => card::steer::request(runtime, argument)?,
        B::AdvancedPrompts => card::prompts::view(runtime),
        B::AdvancedPromptAdd => card::prompts::add(runtime, argument)?,
        B::AdvancedPromptCancel => card::prompts::cancel(runtime, &a("prompt"), &a("generation"))?,
        B::AdvancedPromptsClearDone => card::prompts::clear_done(runtime, argument)?,
        B::AdvancedPromptEdit => card::prompts::edit(runtime, argument)?,
        B::AdvancedPromptFollow => card::follow::view(runtime, &a("prompt"), None)?,
        B::AdvancedPromptGoOn => card::prompts::go_on(runtime, &a("prompt"), &a("generation"))?,
        B::AdvancedCourier => card::courier::view(runtime.courier(), &secrets),
        B::AdvancedCourierSave => card::courier::save(
            runtime.courier(),
            &Value::Object(argument.clone()),
            &secrets,
            &seams,
        ),
        B::AdvancedCourierForget => {
            card::courier::forget(runtime.courier(), &a("channel"), &secrets)
        }
        B::AdvancedCourierTest => {
            card::courier::test(runtime.courier(), &a("channel"), &secrets, &seams)
        }
        B::AdvancedFeedRefresh => card::courier::feed_refresh(runtime.courier(), &seams),
        B::AdvancedKeepGoing => card::keepgoing::view(runtime)?,
        B::AdvancedKeepGoingSet => card::keepgoing::set_one(runtime, argument)?,
        B::AdvancedKeepGoingStop => card::keepgoing::stop(runtime, argument)?,
        B::AdvancedAccount => card::account::view(runtime)?,
        B::AdvancedAccountSwitch => card::account::switch(runtime)?,
        B::AdvancedAccountRestart => card::account::restart(runtime, argument)?,
        // python_choice (D8, Q1 (a)): never offered and no choice ever recorded, so each answers as the tag's does
        // for a capability that does not stand: not_on.
        B::AdvancedPython
        | B::AdvancedPythonCheck
        | B::AdvancedPythonUse
        | B::AdvancedPythonBack => refusal(Refusal::NotOn),
        B::AdvancedFleet => card::fleet::view(runtime)?,
        B::AdvancedFleetSave => {
            card::fleet::save(runtime, &a("alias"), &a("folder"), &a("generation"))?
        }
        B::AdvancedRemotePairStart => card::remote::pair_start(
            runtime.courier(),
            &secrets,
            world.code.as_ref(),
            world.start.as_ref(),
        ),
        B::AdvancedRemotePairState => {
            card::remote::pair_state(runtime.courier(), &secrets, &card_seams)
        }
        B::AdvancedApi => card::remote::api_view(
            runtime.courier(),
            &flag("copy"),
            &a("host"),
            &flag("copy_token"),
            &secrets,
            &card_seams,
        ),
        B::AdvancedApiTokenNew => card::remote::api_token_change(
            runtime.courier(),
            &secrets,
            &card_seams,
            a("replace") != Value::Bool(false),
        ),
        B::AdvancedPowerTasks => card::powertasks::view(runtime, None)?,
        B::AdvancedPowerTasksArm => card::powertasks::arm(
            runtime,
            &card::powertasks::ArmRequest {
                threads: &a("threads"),
                action: &a("action"),
                grace_minutes: &a("grace_minutes"),
                failed: &a("failed"),
                interrupted: &a("interrupted"),
                generation: &a("generation"),
            },
            None,
        )?,
        B::AdvancedKeepOn => arming.set_keep_on(&KeepRequest {
            capability: a("capability"),
            keep_on: a("keep_on"),
            send_again: flag("send_again"),
            generation: a("generation"),
            confirmed: a("confirmed"),
            actor: dashboard(),
        }),
        B::AdvancedCeiling => {
            arming.set_global_hourly(&a("global_hourly"), &a("generation"), &dashboard())
        }
        B::AdvancedAccounts => card::autoswitch::view(runtime, None, None, None)?,
        B::AdvancedAccountsAdd => card::autoswitch::add(runtime)?,
        B::AdvancedAccountsSave => card::autoswitch::save(runtime)?,
        B::AdvancedAccountsRead => card::autoswitch::read(runtime, None)?,
        B::AdvancedAccountsSwitch => {
            card::autoswitch::switch(runtime, &Value::Object(argument.clone()))?
        }
        B::AdvancedAccountsDelete => {
            card::autoswitch::delete(runtime, &Value::Object(argument.clone()))?
        }
        B::AdvancedAnalytics => card::analytics::view(runtime, &a("days"))?,
        B::AdvancedAnalyticsCsv => card::analytics::save_csv(runtime, argument)?,
    })
}

/// `report(runtime, command, argument)`: one of the compatibility report's commands, put to the action's own code.
fn report(runtime: &dyn Live, command: BridgeCommand, argument: &Value) -> Value {
    let Some(definition) = runtime.registry().get(REPORT) else {
        return refusal(Refusal::UnknownCapability);
    };
    let answered = (|| -> std::result::Result<Value, ()> {
        let (flow, shared) = runtime.report()?;
        let definition = Arc::new(definition.clone());
        flow.answer(&shared, &definition, command.as_str(), argument)
            .map_err(|_| ())
    })();
    match answered {
        Ok(found) => found,
        Err(()) => {
            let _ = runtime.arming().trip(REPORT, OffReason::HookException);
            refusal(Refusal::StateUnavailable)
        }
    }
}

/// `dict(summary, done=True)`, or STATE_UNAVAILABLE where the run raised (or panicked, D15).
fn summarised(answer: std::thread::Result<std::result::Result<Map, ()>>) -> Value {
    match answer {
        Ok(Ok(mut summary)) => {
            summary.insert(Str::new("done"), Value::Bool(true));
            Value::Object(summary)
        }
        _ => refusal(Refusal::StateUnavailable),
    }
}

/// `measure(runtime, measurement, thread, may_spend)`: one measurement the person named, run through the runtime's
/// measurement seams (`runtime::measurement`) - what was recorded, or STATE_UNAVAILABLE where the run raised.
fn measure(runtime: &dyn Live, measurement: &Value, thread: &Value, may_spend: Value) -> Value {
    let which = match measurement {
        Value::Str(text) => text.as_str().and_then(Measurement::parse),
        _ => None,
    };
    let Some(which) = which else {
        return refusal(Refusal::InvalidRequest);
    };
    let Value::Bool(may_spend) = may_spend else {
        return refusal(Refusal::InvalidRequest);
    };
    if !(matches!(thread, Value::Null | Value::Str(_))) {
        return refusal(Refusal::InvalidRequest);
    }
    let Some(made) = world().measuring else {
        return refusal(Refusal::StateUnavailable);
    };
    let thread = (!matches!(thread, Value::Null)).then_some(thread);
    summarised(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || runtime.measure(made(), which, thread, may_spend),
    )))
}

/// `measure_verdict(runtime, measurement, verdict, note)`: a person's completion of a blocked measurement.
fn measure_verdict(
    runtime: &dyn Live,
    measurement: &Value,
    verdict: &Value,
    note: &Value,
) -> Value {
    let word = |value: &Value| match value {
        Value::Str(text) => text.as_str().map(str::to_owned),
        _ => None,
    };
    let which = word(measurement).and_then(|text| Measurement::parse(&text));
    let chosen = word(verdict).and_then(|text| Verdict::parse(&text));
    let code = word(note).and_then(|text| NoteCode::parse(&text));
    let (Some(which), Some(chosen), Some(code)) = (which, chosen, code) else {
        return refusal(Refusal::InvalidRequest);
    };
    if !matches!(chosen, Verdict::Pass | Verdict::Fail) {
        return refusal(Refusal::InvalidRequest);
    }
    let Some(made) = world().measuring else {
        return refusal(Refusal::StateUnavailable);
    };
    summarised(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || runtime.complete_measure(made(), which, chosen, code.as_str()),
    )))
}

#[cfg(test)]
mod proxy5j2_environ_tests;
