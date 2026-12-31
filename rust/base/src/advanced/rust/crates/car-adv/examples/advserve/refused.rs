//! How advserve makes each shipped capability's code (completion part 2, step 0: safety first). Every code made in
//! this process reaches nothing of this PC: its world is asked of the test ([`Made::Asked`], worlds.rs), its own hands
//! refuse every reach outside the test's scratch paths ([`Made::Refused`], here), or car-adv's own `make` is used
//! because its defaults reach nothing but those paths ([`Made::Bare`], each one read); a capability whose car-adv
//! defaults reach this PC - a process started, a waitable timer, a named event, the registry, Credential Manager, the
//! real Codex home or its app - and has no refusing world here yet gets no code under the proxy ([`Made::Withheld`]).
//! An id none of the lists names is withheld: a new capability is safe before anybody reads its `make`.

use std::path::{Path, PathBuf};

use car_adv::capabilities::{Code, Raised};
use car_adv::engine::analytics::UsageAnalytics;
use car_adv::engine::supervise::{CrashRestart, Flag};
use car_adv::engine::updatecheck::IdleUpdateCheck;
use car_adv::engine::wake::{Timer, WakeForReset};
use car_adv::engine::{account as watch, autoswitch, fleet};
use car_adv_codex::codex::account;
use car_adv_codex::codex::account::{Opener, Session};
use car_adv_codex::codex::authfile::Fault;
use car_adv_codex::codex::swap;
use car_codex::system::System;
use car_config::Paths;
use car_machine::json::Value;
use car_platform::wake::{
    Call, EventKernel, Handle, PowerSettings, Raised as PlatformRaised, Scheme, TimerKernel,
};

/// How a shipped code is made under the proxy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    /// Its world is the test's, seam by seam (worlds.rs).
    Asked,
    /// car-adv's code with hands of this module's that refuse.
    Refused,
    /// car-adv's own `make`: its defaults reach only the test's scratch paths, or refuse.
    Bare,
    /// No code: car-adv's defaults reach this PC and no refusing world is built here yet.
    Withheld,
}

/// The codes whose world the test answers (worlds.rs `make`).
pub const ASKED: &[&str] = &[
    "usage_meter",
    "usage_wrap_up",
    "usage_pause",
    "reset_message",
    "reset_credit",
    "empty_response",
    "subagent_parent",
    "goal_continuation",
    "prompt_queue",
    // seat proxy3: core's `pwsh` and the `codex:` handler read asked of the test (worlds.rs `start_world`,
    // `button_world`); an unpatched `pwsh` or no read of the test's refuses there, as refused.rs's hands did.
    "start_with_codex",
    "open_codex_button",
    // seat proxy4a: the session, the told pair, core's Backend, begin, the log and the request (the test's Popen)
    // asked of the test (worlds_proxy4a.rs); an unpatched Popen or no session of the test's refuses there.
    "window_anchor",
    // seat proxy4a2: keep_going's looks (its Codex home, turns, plan) asked of the test as empty_response's are
    "keep_going",
    // seat proxy4a2: the failed turn's items, read only of the Codex home the test told (worlds.rs `told_items`)
    "unknown_failure_budget",
    // seat proxy4b4: the courier's start asked - the code's `_launch` the test set, else launch.start_due as the test
    // patched it, else nothing started (ops_proxy4b4.rs `launch_world`, worlds.rs `feed_launch`)
    "status_feed",
    // seat proxy5a: the run kinds' session (the code's `_open`), follower, app look, turns and unheld look asked of the
    // test (ops_proxy5a.rs `run_world`); none set: no session opens, every look raises - as the bare world
    "headless_run",
    "compact_continue",
    "model_fallback",
    // seat proxy5a2: marker_free's session asked of the test (worlds.rs `open_of`: the code's `_session()`, a test's
    // patched one or its `_open`; the reference's default is guarded - never an engine outside the run)
    "marker_free_continuation",
    // seat proxy5a3: the chat channel's session asked of the test (worlds.rs `open_of`: the code's `channel._open`, else
    // the reference's default over the guarded `inuse.backend` - never an engine outside the run)
    "codex_chat",
    // seat proxy5b2: the resident's mutex and start asked - the code's `_running` / `_launch` the test set, else car-adv's
    // mutex probe of the test's home and `launch::start`, which asks the test's patch of courier.launch.start and else
    // starts nothing (ops_proxy5b3.rs `resident`)
    "local_api",
    "telegram_remote",
    // seat proxy5b2: whether recovery is paused and the courier's start asked - the code's `_paused` / `_launch` the test
    // set, else car-adv's read of the test's home and `launch::start_due` (proxy4b4's world: nothing started unpatched)
    "push_notices",
    // seat proxy5c: the account read, the salt's Credential Manager, core's hold and the switch's record asked of the
    // test (`code._read`, `_secrets`, `_hold`, `_ours`; ops_proxy5c.rs `account_world`): none of its own refuses
    "account_switch",
    // seat proxy5e: the Codex home its declaration's upkeep writes into asked of the test (its `inuse.home`, inside the
    // run's temp tree: ops_proxy5e_hook.rs `stop_hook`)
    "stop_hook_continuation",
    // seat proxy5e2: the shipped report flow's hands asked of the test (ops_proxy5e_flow.rs `shipped`): its gh found as
    // the test has find_gh, never started (the reference's run_process refuses here), its Codex home inside the run
    "compat_report",
    // seat proxy5f3: steer_send's looks and its write asked of the test - an unpatched one refuses (no Codex home, no
    // Restart Manager, no backend, no pipe of this PC: ops_proxy5f3.rs, advproxy proxy5f3_steer.py)
    "steer_send",
    // seat proxy5g: the withheld codes' hands asked of the test (ops_proxy5g.rs) - the timer and the watch's start of
    // wake_for_reset, the check, the administrator's switch and the check's start of idle_update_check, the stop event
    // and the notice of crash_restart, the homes, source and clocks of usage_analytics; a hand the test set none of is
    // this module's refusing one (`NoTimer`, `NoFlag`, `refused_managed`, `refused_homes` ...), never car-adv's own
    "wake_for_reset",
    "idle_update_check",
    "crash_restart",
    "usage_analytics",
    // seat proxy5k: its status, spawn, the worker's life, clock and guarded folders asked of the test, and every file
    // call of car-adv's engine::fleet asked too (ops_proxy5k.rs): no file call of advserve's reaches a folder itself;
    // its refusing hands (`refusing_fleet`) are what `make` gives where no world is asked
    "fleet_view",
    // seat proxy5h: core's records (the code's `_records`, else the module's `core_records` as patched) and the turn
    // history (the code's `_turns`, else `PowerAfterTasks.turns` as patched, else the run's own Codex home) asked of the
    // test (ops_proxy5h.rs `power_code`); no power action is ever taken here - P21 only answers whether tasks ended
    "power_after_tasks",
    // seat proxy5i: open_to_send's idle time, handler, app look, link and loaded look asked of the test (ops_proxy5i.rs
    // `open_world`); a hand the test did not replace is never called and answers as the bare world
    "open_to_send",
];

/// The codes made here with hands that refuse.
pub const REFUSED: &[&str] = &["account_auto_switch"];

/// The codes car-adv's own `make` makes here, each `make` read: no session (`no_session`, the `bare` worlds, a refusing
/// opener), pure rules over the test's state, the told pair of the scratch home, or no code at all.
pub const BARE: &[&str] = &[
    "queue_for_open",
    "other_sessions",
    "capacity_retry",
    "structured_rules",
    "codex_gave_up",
    "sign_in_retry",
    "long_reset_message",
    "early_reset",
    "once_more_when_unsure",
    "send_now",
    "parallel_dispatch",
    "every_conversation",
    "silent_continuation",
    "codex_retry_settings",
    "local_api_actions",
    "local_api_lan",
    "telegram_continue",
    "python_choice",
];

/// The codes withheld, with what car-adv's default reaches (the record the tests hold to car-adv's `MADE`; `made` withholds
/// every id the other lists do not name).
#[cfg_attr(not(test), allow(dead_code))]
pub const WITHHELD: &[(&str, &str)] = &[];

/// How `id`'s code is made here; an id no list names is withheld.
pub fn made(id: &str) -> Made {
    if ASKED.contains(&id) {
        Made::Asked
    } else if REFUSED.contains(&id) {
        Made::Refused
    } else if BARE.contains(&id) {
        Made::Bare
    } else {
        Made::Withheld
    }
}

/// The refused code of `id` (one of [`REFUSED`]; seat proxy5g: also the four whose asked worlds fall back to these
/// hands - wake_for_reset, idle_update_check, crash_restart, usage_analytics - made with every hand refused).
pub fn make(id: &str, paths: &Paths) -> Option<Box<dyn Code>> {
    match id {
        "account_switch" => watch::make_with(account_seams(paths)),
        "account_auto_switch" => autoswitch::make_with(autoswitch_seams(paths)),
        "wake_for_reset" => Some(Box::new(WakeForReset::new(
            paths.clone(),
            Some(Box::new(NoTimer)),
            Some(Box::new(refused_start)),
        ))),
        "idle_update_check" => Some(Box::new(IdleUpdateCheck::with_check(
            paths.clone(),
            Box::new(
                |_script: &Path, _home: &str, _said: &mut Vec<&'static str>| {
                    Err(car_adv::capabilities::Raised::new("OSError"))
                },
            ),
            Box::new(refused_managed),
            Box::new(refused_start),
            Box::new(|| Ok(Value::Null)),
            Box::new(|_line: &str| Ok(())),
        ))),
        "crash_restart" => Some(Box::new(CrashRestart::new(
            paths.clone(),
            Some(Box::new(NoFlag)),
            Some(Box::new(refused_notice)),
        ))),
        "usage_analytics" => Some(Box::new(UsageAnalytics::new(
            Box::new(refused_homes),
            Box::new(refused_source),
            Box::new(car_adv::engine::analytics::monotonic),
            Box::new(car_platform::localclock::Crt),
            std::sync::Arc::new(car_codex::system::PolicyOs),
        ))),
        "fleet_view" => Some(Box::new(refusing_fleet(paths))),
        _ => None,
    }
}

// ------------------------------------------------------------------ seat proxy5g: the withheld codes' refusing hands

fn refused_raise(class: &str) -> car_adv::capabilities::Raised {
    car_adv::capabilities::Raised::new(class)
}

/// wake_for_reset's timer: never a waitable timer of this PC's - nothing set, nothing allowed, every call refused.
pub struct NoTimer;

impl Timer for NoTimer {
    fn due(&self) -> Option<f64> {
        None
    }
    fn set(&mut self, _at: f64) -> Result<bool, car_adv::capabilities::Raised> {
        Err(refused_raise("OSError"))
    }
    fn cancel(&mut self) -> Result<bool, car_adv::capabilities::Raised> {
        // nothing was ever set
        Ok(false)
    }
    fn allowed(&mut self) -> Result<bool, car_adv::capabilities::Raised> {
        Err(refused_raise("OSError"))
    }
}

/// win/waketimer's kernel32: every call refused (no CreateWaitableTimerExW, no SetWaitableTimer).
pub struct NoKernel;

impl TimerKernel for NoKernel {
    fn create_waitable_timer(&mut self, _access: u32) -> Call<Handle> {
        Err(PlatformRaised)
    }
    fn set_waitable_timer(&mut self, _: Handle, _: i64, _: i32, _: bool) -> Call<bool> {
        Err(PlatformRaised)
    }
    fn cancel_waitable_timer(&mut self, _: Handle) -> Call<bool> {
        Err(PlatformRaised)
    }
    fn close_handle(&mut self, _: Handle) -> Call<bool> {
        Err(PlatformRaised)
    }
    fn system_power_status(&mut self) -> Call<Option<u8>> {
        Err(PlatformRaised)
    }
    fn local_free(&mut self, _: &Scheme) -> Call<()> {
        Err(PlatformRaised)
    }
}

/// win/waketimer's powrprof: no power setting read.
pub struct NoPower;

impl PowerSettings for NoPower {
    fn active_scheme(&mut self) -> Call<(u32, Option<Scheme>)> {
        Err(PlatformRaised)
    }
    fn read_value_index(&mut self, _: bool, _: &Scheme, _: u128, _: u128) -> Call<(u32, u32)> {
        Err(PlatformRaised)
    }
}

/// win/stopflag's kernel32: no named event created, opened, waited on or closed - car-adv's StopFlag over it holds
/// none and sees no stop (`hold` false, `signalled` false; `wait` lets its seconds pass, as with none held).
pub struct NoEvents;

impl EventKernel for NoEvents {
    fn create_event(&mut self, _: bool, _: bool, _: &str) -> Call<Handle> {
        Err(PlatformRaised)
    }
    fn open_event(&mut self, _: u32, _: bool, _: &str) -> Call<Handle> {
        Err(PlatformRaised)
    }
    fn wait_for_single_object(&mut self, _: Handle, _: u32) -> Call<u32> {
        Err(PlatformRaised)
    }
    fn close_handle(&mut self, _: Handle) -> Call<bool> {
        Err(PlatformRaised)
    }
}

/// crash_restart's stop event: no named event of this PC's held, looked at or waited on.
pub struct NoFlag;

impl Flag for NoFlag {
    fn hold(&mut self) -> Result<(), car_adv::capabilities::Raised> {
        Err(refused_raise("AdapterError"))
    }
    fn signalled(&mut self) -> Result<bool, car_adv::capabilities::Raised> {
        Err(refused_raise("AdapterError"))
    }
    fn wait(&mut self, _seconds: f64) -> Result<bool, car_adv::capabilities::Raised> {
        Err(refused_raise("AdapterError"))
    }
}

/// A thread start refused: no watch, no check runs on a thread of advserve's.
pub fn refused_start(
    _target: Box<dyn FnOnce() + Send>,
) -> Result<(), car_adv::capabilities::Raised> {
    Err(refused_raise("RuntimeError"))
}

/// idle_update_check's administrator's switch: this user's registry is never read.
pub fn refused_managed() -> Result<Value, car_adv::capabilities::Raised> {
    Err(refused_raise("OSError"))
}

/// crash_restart's notice: none shown.
pub fn refused_notice(_paths: &Paths) -> Result<bool, car_adv::capabilities::Raised> {
    Ok(false)
}

/// usage_analytics' watched homes: this PC's Codex homes are never named.
pub fn refused_homes() -> Result<Vec<String>, car_adv::capabilities::Raised> {
    Err(refused_raise("AdapterError"))
}

/// usage_analytics' project source: no home of this PC's read.
pub fn refused_source(
    _home: &str,
) -> Result<Box<dyn car_adv::engine::analytics::ProjectSource>, car_adv::capabilities::Raised> {
    Err(refused_raise("AdapterError"))
}

// ------------------------------------------------------------------ the hands that refuse

const REFUSAL: &str = "AdapterError";

fn refusal() -> Fault {
    Fault::new(
        REFUSAL,
        "advserve reaches nothing outside the test's scratch paths",
    )
}

/// Every session refused at its making: no backend, no app-server, no Codex home of this PC.
pub struct NoSessions;

impl Opener for NoSessions {
    fn open(&self, _home: Option<&Path>) -> Result<Box<dyn Session + '_>, Fault> {
        Err(refusal())
    }
}

/// Credential Manager refused.
pub struct NoSecrets;

impl watch::SaltStore for NoSecrets {
    fn read(&self, _capability: &str, _name: &str) -> Result<Option<String>, Fault> {
        Err(Fault::new(
            "SecretError",
            "advserve reaches no Credential Manager",
        ))
    }
    fn write(&self, _capability: &str, _name: &str, _secret: &str) -> Result<(), Fault> {
        Err(Fault::new(
            "SecretError",
            "advserve reaches no Credential Manager",
        ))
    }
    fn delete(&self, _capability: &str, _name: &str) -> Result<bool, Fault> {
        Err(Fault::new(
            "SecretError",
            "advserve reaches no Credential Manager",
        ))
    }
}

/// A machine with nothing on it: no environment, no process, no engine.
#[derive(Debug)]
struct Empty;

impl System for Empty {
    fn env(&self, _name: &str) -> Option<String> {
        None
    }
    fn processes_named(
        &self,
        _names: &[&str],
        _families: &[&str],
    ) -> car_codex::errors::Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> car_codex::errors::Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> car_codex::errors::Result<Value> {
        Ok(Value::Null)
    }
    fn signer(&self, _path: &str) -> Result<String, Option<&'static str>> {
        Err(None)
    }
    fn own_pid(&self) -> i64 {
        1
    }
    fn monotonic(&self) -> f64 {
        0.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> car_codex::errors::Result<Vec<String>> {
        Ok(Vec::new())
    }
}

/// `swap`'s world with no app, no process and no pause.
struct NoSwap(Empty);

fn private(_path: &Path) -> bool {
    false
}
fn pause(_seconds: f64) {}
fn inventory() -> Option<Vec<Value>> {
    None
}
fn own() -> Vec<Value> {
    Vec::new()
}
fn app_running() -> Option<bool> {
    None
}
fn clock() -> f64 {
    0.0
}

impl autoswitch::Worldly for NoSwap {
    fn world(&self) -> swap::World<'_> {
        swap::World {
            tokens: &car_adv_platform::credentials::SystemTokens,
            private: &private,
            pause: &pause,
            inventory: &inventory,
            own: &own,
            system: &self.0,
            app_running: &app_running,
            clock: &clock,
            sleep: &pause,
        }
    }
}

/// fleet_view's hands (seat proxy5k): its pass never starts - the spawn refuses, so no thread is made and nothing of
/// any folder is read or written; its status refuses (`no_status`); the folders it guards are the test's home alone
/// (never `guarded_homes`, which reads the Codex home of this PC's environment); its clock is still.
pub fn refusing_fleet(paths: &Paths) -> fleet::FleetView {
    let (status, spawn, clock, guarded) = refusing_fleet_hands();
    fleet::FleetView::new(paths.clone(), status, spawn, clock, guarded)
}

/// The four hands of [`refusing_fleet`]: status, spawn, clock and the guarded folders.
pub fn refusing_fleet_hands() -> (fleet::Status, fleet::Spawn, fleet::Clock, fleet::Guarded) {
    (
        Box::new(fleet::no_status),
        Box::new(|_run| Err(Raised::new(REFUSAL))),
        Box::new(|| 0.0),
        Box::new(|paths: &Paths| vec![paths.home.clone()]),
    )
}

/// account_switch's hands: the read and Credential Manager refused; core's hold and the saved accounts' record are the
/// test's scratch paths' (car-adv's own).
pub fn account_seams(paths: &Paths) -> watch::Seams {
    let mut seams = watch::live_seams(paths);
    seams.read = Box::new(|| account::read(&NoSessions));
    seams.secrets = Box::new(NoSecrets);
    seams
}

/// account_auto_switch's hands: the Codex home, every session, the real read, the swap's world, the restart, the
/// idle time and the busy rule refused; the saved accounts are the scratch home's (car-adv's own).
pub fn autoswitch_seams(paths: &Paths) -> autoswitch::Seams {
    let mut seams = autoswitch::live_seams(paths);
    seams.home = Box::new(|| -> Result<PathBuf, Fault> { Err(refusal()) });
    seams.session_for = Box::new(NoSessions);
    seams.read_real = Box::new(|| account::read(&NoSessions));
    seams.world = Box::new(NoSwap(Empty));
    seams.hands.restart = Some(Box::new(|_between| Err(refusal())));
    seams.hands.idle = Box::new(|| Value::Null);
    seams.hands.busy = Box::new(|| Err(refusal()));
    seams
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_adv::capabilities::MADE;

    /// Paths under a scratch folder nothing here creates (the refused hands never reach it).
    fn paths() -> Paths {
        let root = std::env::temp_dir().join("car-v0627-proxy2-refused-unused");
        let home = root.to_string_lossy().into_owned();
        Paths::new(
            Some(&home),
            &home,
            &|_| None,
            car_config::Os::here(false, std::sync::Arc::new(crate::Links)),
        )
        .expect("scratch paths")
    }

    fn present(found: &Value) -> Option<Value> {
        match found {
            Value::Object(map) => map.get("present").cloned(),
            _ => None,
        }
    }

    #[test]
    fn every_shipped_id_is_named_once_and_nothing_else_is_named() {
        let mut named: Vec<&str> = ASKED.to_vec();
        named.extend(REFUSED);
        named.extend(BARE);
        named.extend(WITHHELD.iter().map(|(id, _)| *id));
        let mut sorted = named.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), named.len(), "an id is named twice");
        for id in MADE {
            assert!(
                named.contains(id),
                "{id}: car-adv makes it, advserve names no way to make it safely"
            );
        }
        for id in &named {
            assert!(
                MADE.contains(id),
                "{id}: named here, car-adv does not make it"
            );
        }
    }

    #[test]
    fn an_id_nobody_read_is_withheld() {
        assert_eq!(made("a_capability_added_tomorrow"), Made::Withheld);
        for (id, _) in WITHHELD {
            assert_eq!(made(id), Made::Withheld, "{id}");
        }
    }

    #[test]
    fn the_refused_hands_open_nothing() {
        let paths = paths();
        let account = account_seams(&paths);
        assert!(matches!(present(&(account.read)()), Some(Value::Null)));
        assert!(account.secrets.read("account_switch", "salt").is_err());
        assert!(
            account
                .secrets
                .write("account_switch", "salt", "x")
                .is_err()
        );
        assert!(account.secrets.delete("account_switch", "salt").is_err());

        let mut switch = autoswitch_seams(&paths);
        assert!((switch.home)().is_err());
        assert!(switch.session_for.open(None).is_err());
        assert!(switch.session_for.open(Some(Path::new("x"))).is_err());
        assert!(matches!(present(&(switch.read_real)()), Some(Value::Null)));
        let restart = switch
            .hands
            .restart
            .as_mut()
            .expect("refused, never the live restart");
        let mut between_ran = false;
        assert!(
            restart(&mut || {
                between_ran = true;
                Ok(())
            })
            .is_err()
        );
        assert!(
            !between_ran,
            "the refused restart ran what follows the close"
        );
        assert!((switch.hands.busy)().is_err());
        assert!(matches!((switch.hands.idle)(), Value::Null));
        let world = switch.world.world();
        assert!((world.inventory)().is_none());
        assert!((world.app_running)().is_none());
        assert!(world.system.env("CODEX_HOME").is_none());
        assert!(world.system.env("USERPROFILE").is_none());
    }

    /// start_with_codex and open_codex_button are asked (seat proxy3): their worlds hand car-adv a runner, an
    /// availability, a registry read and a clock that ask the test - never car-platform's PowerShell, its registry or
    /// car-adv's own `make`, which reach this PC.
    #[test]
    fn the_asked_start_and_button_reach_nothing_of_this_pc() {
        assert_eq!(made("start_with_codex"), Made::Asked);
        assert_eq!(made("open_codex_button"), Made::Asked);
        let source = include_str!("worlds.rs");
        let start = source.find("pub fn start_world(").expect("start_world");
        let end = source[start..]
            .find(
                "
}
",
            )
            .map(|at| start + at)
            .expect("its end");
        let button = source.find("pub fn button_world(").expect("button_world");
        let button_end = source[button..]
            .find(
                "
}
",
            )
            .map(|at| button + at)
            .expect("its end");
        for body in [&source[start..end], &source[button..button_end]] {
            for reach in [
                "pwsh::run(",
                "pwsh::executable(",
                "read_registry",
                "StartWithCodex::new(",
                "opencodex::make(",
                "codexstart::make(",
                "capabilities::make(",
                "SystemStarter",
                "WinRegistry",
            ] {
                assert!(!body.contains(reach), "an asked world reaches {reach}");
            }
            assert!(body.contains("asker"), "an asked world asks the test");
        }
    }

    /// Seat proxy4a2: unknown_failure_budget's items are read only of the Codex home the test told (car-adv's
    /// registry, which only advproxy's `inuse.tell` fills under the proxy) - never the Codex home this PC's environment
    /// names; keep_going's looks are the asked look world's.
    #[test]
    fn the_asked_items_read_only_the_told_home() {
        assert_eq!(made("unknown_failure_budget"), Made::Asked);
        assert_eq!(made("keep_going"), Made::Asked);
        let source = include_str!("worlds.rs");
        let start = source.find("pub fn told_items(").expect("told_items");
        let end = source[start..]
            .find(
                "
}
",
            )
            .map(|at| start + at)
            .expect("its end");
        let body = &source[start..end];
        assert!(
            body.contains("inuse::told(Some(&home))"),
            "the told home alone"
        );
        for reach in [
            "inuse::home(",
            "inuse::backend(",
            "codex_home(",
            "watched_homes",
            "CODEX_HOME",
            "admitted::make_unknown_failure_budget(",
        ] {
            assert!(!body.contains(reach), "the items world reaches {reach}");
        }
        let keep = source
            .find("\"keep_going\" =>")
            .expect("keep_going's world");
        assert!(
            source[keep..keep + 300].contains("look_world(session"),
            "keep_going's looks are asked"
        );
    }

    /// Seat proxy5g: the four codes withheld before are asked now, and every hand a test set none of is refused here -
    /// no waitable timer, no power setting, no named event, no registry, no process, no thread, no Codex home.
    #[test]
    fn the_withheld_codes_hands_refuse_and_reach_nothing() {
        for id in [
            "wake_for_reset",
            "idle_update_check",
            "crash_restart",
            "usage_analytics",
        ] {
            assert_eq!(made(id), Made::Asked, "{id}");
            assert!(make(id, &paths()).is_some(), "{id}: its refused code");
        }
        let mut timer = NoTimer;
        assert!(timer.due().is_none());
        assert!(timer.set(1.0).is_err());
        assert!(!timer.cancel().expect("nothing to take back"));
        assert!(timer.allowed().is_err());
        let mut kernel = NoKernel;
        assert!(kernel.create_waitable_timer(0x1F0003).is_err());
        assert!(kernel.set_waitable_timer(1, 0, 0, true).is_err());
        assert!(kernel.system_power_status().is_err());
        assert!(NoPower.active_scheme().is_err());
        // win/stopflag over the refusing kernel: nothing held, no stop seen
        let mut events = NoEvents;
        assert!(events.create_event(true, false, "Local\\x").is_err());
        assert!(events.open_event(0x0010_0000, false, "Local\\x").is_err());
        let mut stop = car_adv_platform::win::stopflag::StopFlag::named(
            "Local\\x".to_owned(),
            Box::new(NoEvents),
        );
        assert!(!stop.hold());
        assert!(!stop.signalled());
        assert!(!stop.wait(0.0));
        // car-adv's own WakeTimer over them sets nothing and is allowed nothing
        let mut wake =
            car_adv_platform::win::waketimer::WakeTimer::new(Box::new(NoKernel), Box::new(NoPower));
        assert!(!wake.set(1.0));
        assert!(!wake.allowed());
        assert!(wake.due.is_none());
        let mut flag = NoFlag;
        assert!(flag.hold().is_err());
        assert!(flag.signalled().is_err());
        assert!(flag.wait(5.0).is_err());
        let ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let running = ran.clone();
        let target: Box<dyn FnOnce() + Send> =
            Box::new(move || running.store(true, std::sync::atomic::Ordering::SeqCst));
        assert!(refused_start(target).is_err());
        assert!(
            !ran.load(std::sync::atomic::Ordering::SeqCst),
            "the refused start ran its target"
        );
        assert!(refused_managed().is_err());
        assert!(!refused_notice(&paths()).expect("no notice"));
        assert!(refused_homes().is_err());
        assert!(refused_source("C:\\nowhere").is_err());
        // what the refusing hands are made of names no Windows call, no registry and no product default
        let source = include_str!("refused.rs");
        let start = source
            .find("// ------------------------------------------------------------------ seat proxy5g")
            .expect("the refusing hands");
        let end = source.find("#[cfg(test)]").expect("the tests");
        for reach in [
            "SystemTimer",
            "SystemPower",
            "SystemEvents",
            "system_timer(",
            "system_flag(",
            "managed_policy(",
            "thread_start(",
            "WinRegistry",
            "SystemStarter",
            "SystemHands",
            "run_check(",
            "watched(",
            "local_source(",
            "codex_home(",
            "std::thread::",
        ] {
            assert!(
                !source[start..end].contains(reach),
                "a refusing hand reaches {reach}"
            );
        }
    }

    /// Seat proxy5g: the asked worlds of the four (ops_proxy5g.rs) hand car-adv's codes nothing of this PC's: each hand
    /// the test set none of falls back to a refusing hand of this module, and none of them builds car-adv's own default.
    #[test]
    fn the_asked_worlds_of_the_four_fall_back_to_the_refusing_hands() {
        let source = include_str!("ops_proxy5g.rs");
        for reach in [
            "SystemTimer",
            "SystemPower",
            "SystemEvents",
            "system_timer(",
            "system_flag(",
            "managed_policy(",
            "wake::thread_start",
            "updatecheck::thread_start",
            "WinRegistry",
            "SystemStarter",
            "SystemHands",
            "updatecheck::run_check(",
            "analytics::watched(",
            "supervise::make(",
            "wake::make(",
            "updatecheck::make(",
            "analytics::make(",
            "capabilities::make(",
        ] {
            assert!(!source.contains(reach), "an asked world reaches {reach}");
        }
        for refusing in [
            "refused::NoTimer",
            "refused::NoKernel",
            "refused::NoPower",
            "refused::NoEvents",
            "refused::NoFlag",
            "refused::refused_start",
            "refused::refused_managed",
            "refused::refused_notice",
            "refused::refused_homes",
        ] {
            assert!(
                source.contains(refusing),
                "an asked world never falls back to {refusing}"
            );
        }
    }

    /// Seat proxy5k: the refused fleet_view starts no pass (no thread, no folder touched), reads no status, and guards
    /// the test's home alone - never the Codex home of this PC's environment.
    #[test]
    fn the_refused_fleet_starts_no_pass_and_reads_no_home() {
        // asked since its world was built (ops_proxy5k.rs); the refusing hands stay what `make` gives it
        assert_eq!(made("fleet_view"), Made::Asked);
        assert!(make("fleet_view", &paths()).is_some());
        let source = include_str!("refused.rs");
        let start = source
            .find("pub fn refusing_fleet(")
            .expect("refusing_fleet");
        let end = source[start..]
            .find(
                "
}
",
            )
            .map(|at| start + at)
            .expect("its end");
        let body = &source[start..end];
        for reach in [
            "guarded_homes",
            "thread_spawn",
            "codex_home",
            "fleet::make(",
            "monotonic",
        ] {
            assert!(!body.contains(reach), "the refused fleet reaches {reach}");
        }
        let (status, spawn, clock, guarded) = refusing_fleet_hands();
        let ran = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = ran.clone();
        assert!(
            spawn(Box::new(
                move || seen.store(true, std::sync::atomic::Ordering::SeqCst)
            ))
            .is_err(),
            "the refused spawn started a pass"
        );
        assert!(
            !ran.load(std::sync::atomic::Ordering::SeqCst),
            "the pass ran"
        );
        assert!(status(1.0).is_err());
        assert_eq!(clock(), 0.0);
        let scratch = paths();
        assert_eq!(guarded(&scratch), vec![scratch.home.clone()]);
        // bound to no state, its tick defers
        let mut code: Box<dyn Code> = Box::new(refusing_fleet(&scratch));
        struct NoView;
        impl car_policy::plug::View for NoView {}
        assert!(matches!(
            code.tick(&NoView),
            Ok(car_adv::capabilities::Said::Defer)
        ));
    }

    /// Seat proxy5k: the asked fleet_view's hands and its file calls ask the test - never car-adv's own `make`, the
    /// product's file calls (`fleet::System`), its thread, its clock or the Codex home of this PC's environment.
    #[test]
    fn the_asked_fleet_reaches_nothing_of_this_pc() {
        let source = include_str!("ops_proxy5k.rs");
        let body = |start: &str, end: &str| {
            let from = source.find(start).expect(start);
            let to = source[from..].find(end).map(|at| from + at).expect(end);
            source[from..to].to_owned()
        };
        let world = body(
            "pub fn fleet_world(",
            "
}
",
        );
        let calls = body(
            "impl Folder for Asked {",
            "
}
",
        );
        for part in [&world, &calls] {
            for reach in [
                "guarded_homes",
                "thread_spawn",
                "fleet::make(",
                "codex_home",
                "monotonic",
                "System",
                "std::fs::",
                "car_platform::",
            ] {
                assert!(!part.contains(reach), "the asked fleet reaches {reach}");
            }
        }
        assert!(world.contains(".call(\"p5k_spawn\""), "the spawn is asked");
        assert!(
            world.contains(".call(\"p5k_guarded\""),
            "the guarded folders are asked"
        );
        for op in [
            "lstat",
            "stat",
            "realpath",
            "scandir",
            "read",
            "temporary",
            "replace",
            "unlink",
            "makedirs",
        ] {
            assert!(calls.contains(&format!("\"{op}\"")), "{op} is asked");
        }
    }

    #[test]
    fn the_installed_world_refuses_reset_credit_s_session() {
        car_adv::engine::usage::install_world(crate::worlds::refusing());
        let world = car_adv::engine::usage::World::installed();
        assert!((world.open)(&paths(), "reset_credit").is_err());
        assert!((world.backend)(&paths()).is_err());
        assert!((world.home)(&paths()).is_err());
    }
}
