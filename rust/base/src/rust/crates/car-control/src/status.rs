//! `control/watcher.py`'s reading half: whether the watcher runs, what its heartbeat says, whether it starts at
//! sign-in, which edition is installed, and the status every surface opens with. (Starting and stopping the watcher
//! are not here: they start a process or signal one, which a quiet command never does - S5.1b.)

use std::path::PathBuf;

use car_machine::compat::LoadsError;
use car_machine::json::{Map, Str, Value};
use car_machine::lax::Lax;
use car_machine::pyval;

use car_machine::vocab_gen::domain_vocabulary::WatcherEnd;
use car_policy::plug::{Answer, Surface, edition};
use car_policy::settings::{homes, managed, poweraction, selfcheck};
use car_store::Store;
use car_store::value::number;

mod observed;
pub use observed::{Observed, WatcherSeen};

use crate::error::{Failure, Res};
use crate::layer::{Control, State, other};
use crate::look::{self, Look, StateFacts};

/// `TICK_STALE_SECONDS`: a heartbeat older than this, from a watcher that holds the mutex, is not ticking.
pub const TICK_STALE_SECONDS: f64 = 180.0;
/// `BOOT_SLACK_SECONDS`: two readings of when Windows started that differ by no more than this are one start.
pub const BOOT_SLACK_SECONDS: f64 = 300.0;

fn word(text: &str) -> Value {
    Value::from(text)
}

/// `how_it_ended(status, running, sign_in, booted_at)`: how a watcher that is not running ended, and when.
pub fn how_it_ended(
    status: Option<&Map>,
    running: Option<bool>,
    sign_in: Option<&str>,
    booted_at: Option<f64>,
) -> (Value, Value) {
    let none = (Value::Null, Value::Null);
    let (Some(status), Some(false)) = (status, running) else {
        return none;
    };
    let mark = match status.get("end_mark") {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default(),
        _ => "",
    };
    if mark == WatcherEnd::Clean.as_str() || mark == WatcherEnd::MemoryGuard.as_str() {
        return (
            word(mark),
            status.get("ended_at").cloned().unwrap_or(Value::Null),
        );
    }
    if mark != WatcherEnd::Running.as_str() {
        return none;
    }
    let then = match status.get("booted_at") {
        Some(Value::Float(x)) => Some(*x),
        _ => None,
    };
    let same = match (sign_in, then, booted_at) {
        (Some(sign_in), Some(then), Some(now)) => {
            matches!(status.get("sign_in"), Some(Value::Str(held)) if held.as_str() == Some(sign_in))
                && (then - now).abs() <= BOOT_SLACK_SECONDS
        }
        _ => false,
    };
    if same {
        (
            word(WatcherEnd::Unexpected.as_str()),
            status.get("last_tick_at").cloned().unwrap_or(Value::Null),
        )
    } else {
        none
    }
}

/// v0.6.27 beta.2 (NU5): a self-check with an `unknown_label` says it in the interface language too - its `text`, the
/// self-check's line for that label, composed here from the product's own words (`car_words::beta`) so the window needs
/// no catalog key of its own and `strings` stays what v0.6.26 serves. Anything else is as the reader made it.
fn worded(control: &Control, found: Value) -> Value {
    let environ = |name: &str| control.host.environ(name);
    let windows = || control.host.windows_languages();
    worded_in(found, car_words::l10n::current(&environ, &windows))
}

/// `worded` in `locale`: a self-check with an `unknown_label` gets that label's `text`.
pub fn worded_in(mut found: Value, locale: &str) -> Value {
    let Value::Object(check) = &mut found else {
        return found;
    };
    if let Some(Value::Object(label)) = check.get_mut("unknown_label") {
        let word = |name: &str| match label.get(name) {
            Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
            _ => String::new(),
        };
        let count = match label.get("count") {
            Some(Value::Int(count)) => count.as_i64().unwrap_or(0),
            _ => 0,
        };
        let pointer = matches!(label.get("pointer"), Some(Value::Bool(true)));
        let said =
            car_words::beta::label_text(locale, &word("kind"), &word("word"), count, pointer);
        label.insert(Str::from("text"), Value::from(said));
    }
    found
}

/// `read_self_check(paths, status)`: the running watcher's self-check, or None.
fn read_self_check(control: &Control, status: Option<&Map>) -> Res<Value> {
    let path = control.paths.path(car_config::Which::SelfCheckFile);
    let Ok(info) = std::fs::metadata(path) else {
        return Ok(Value::Null);
    };
    if !info.is_file() || control.host.is_symlink(path) || info.len() > 4096 {
        return Ok(Value::Null);
    }
    let Ok(bytes) = control.host.read_file(path) else {
        return Ok(Value::Null);
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(Value::Null);
    };
    let document = match car_machine::compat::loads(&text) {
        Ok(document) => document,
        Err(LoadsError::Recursion) | Err(_) => return Ok(Value::Null),
    };
    let started = status
        .and_then(|row| row.get("started_at"))
        .cloned()
        .unwrap_or(Value::Null);
    match selfcheck::self_check(&document, &started) {
        Ok(found) => Ok(worded(control, found)),
        Err("TypeError" | "AttributeError" | "ValueError" | "RecursionError" | "MemoryError") => {
            Ok(Value::Null)
        }
        Err(class) => Err(Failure::Other(class.to_owned())),
    }
}

impl Control {
    /// `watcher_running()`: True, False, or None where the probe itself was unavailable.
    pub fn watcher_running(&self) -> Option<bool> {
        self.host.watcher_running(&self.state_dir())
    }

    /// `_watcher(store)`: what is known about the watcher: the mutex probe plus its own heartbeat.
    pub fn watcher(&self, store: &State) -> Res<Value> {
        let running = self.watcher_running();
        let status = match store {
            State::Current(store) => look::heartbeat(store).ok().flatten(),
            State::Legacy(_) => None,
        };
        self.watcher_value(running, status.as_ref())
    }

    pub(crate) fn watcher_value(&self, running: Option<bool>, status: Option<&Map>) -> Res<Value> {
        Ok(self.watcher_seen(running, status)?.into_value())
    }

    pub(crate) fn watcher_seen(
        &self,
        running: Option<bool>,
        status: Option<&Map>,
    ) -> Res<WatcherSeen> {
        let held = |name: &str| -> Value {
            status
                .and_then(|row| row.get(name))
                .cloned()
                .unwrap_or(Value::Null)
        };
        let mut ticking = None;
        if running == Some(true)
            && let Some(row) = status
            && let Some(last) = row.get("last_tick_at")
            && pyval::truthy(last)
        {
            let last = number(last).unwrap_or(0.0);
            ticking = Some(self.host.now() - last < TICK_STALE_SECONDS);
        }
        let boot = self.host.boot();
        let (ended, ended_at) =
            if running == Some(false) && status.is_some_and(|row| !row.is_empty()) {
                how_it_ended(status, running, boot.sign_in.as_deref(), boot.booted_at)
            } else {
                (Value::Null, Value::Null)
            };
        let engine_state = match status.and_then(|row| row.get("engine_state")) {
            Some(found) => found.clone(),
            None => word("unknown"),
        };
        Ok(WatcherSeen {
            running,
            ticking,
            engine_state: Lax::decode(engine_state),
            last_tick_at: Lax::decode(held("last_tick_at")),
            last_tick_ok: Lax::decode(held("last_tick_ok")),
            code_version: Lax::decode(held("code_version")),
            pid: Lax::decode(held("pid")),
            started_at: Lax::decode(held("started_at")),
            usage: held("usage"),
            awake_since: Lax::decode(if running == Some(true) {
                held("awake_since")
            } else {
                Value::Null
            }),
            memory_peak: Lax::decode(held("memory_peak")),
            ended: Lax::decode(ended),
            ended_at: Lax::decode(ended_at),
            self_check: if running == Some(true) {
                read_self_check(self, status)?
            } else {
                Value::Null
            },
        })
    }

    /// v0.6.27: what the running watcher holds in memory now, as `memory_now` beside its `memory_peak` in the
    /// `watcher` of a status `dashboard` carries: only while the mutex says it runs, only by the id and the start its
    /// heartbeat recorded (a reused id is another process), and only where Windows answers. Otherwise the key is not
    /// there - never a zero - and the reply is the reference's own.
    pub fn add_memory_now(&self, status: &mut Value) {
        let Value::Object(status) = status else {
            return;
        };
        let Some(Value::Object(watcher)) = status.get_mut("watcher") else {
            return;
        };
        if watcher.get("running") != Some(&Value::Bool(true)) {
            return;
        }
        let pid = watcher.get("pid").and_then(number);
        let started = watcher.get("started_at").and_then(number);
        let (Some(pid), Some(started)) = (pid, started) else {
            return;
        };
        if pid < 1.0 || pid > f64::from(u32::MAX) || pid.fract() != 0.0 {
            return;
        }
        if let Some(bytes) = self.host.watcher_memory(pid as u32, started) {
            watcher.insert(Str::from("memory_now"), Value::from(bytes as i64));
        }
    }

    /// `plugin_copy()`: which edition is installed here, and which edition the copy of this plugin Codex keeps is.
    pub fn plugin_copy(&self) -> Value {
        let installed = self.host.edition_name();
        let home = self.host.codex_home();
        if let Some(copy) = self
            .host
            .parts()
            .plugin_copy(&home, &installed, &self.paths)
        {
            return copy;
        }
        let home = PathBuf::from(home);
        let is_symlink = |path: &std::path::Path| self.host.is_symlink(path);
        let copy = edition::cached_copy(&home, &is_symlink).map(|found| found.as_str().to_owned());
        let matches = copy.as_ref().is_none_or(|found| *found == installed);
        let mut out = Map::new();
        out.insert(Str::from("installed"), Value::from(installed));
        out.insert(Str::from("copy"), copy.map_or(Value::Null, Value::from));
        out.insert(Str::from("matches"), Value::Bool(matches));
        Value::Object(out)
    }

    /// `startup_enabled()`.
    pub fn startup_enabled(&self) -> bool {
        match self.host.startup_read() {
            Ok(Some(value)) if !value.is_empty() => {
                car_platform::startup::run_belongs_to(&value, &self.paths.home)
            }
            _ => false,
        }
    }

    /// `homes_view(configured, found)`: the Codex homes as Settings show them, with the Codex version in force read
    /// where the Dashboard reads it (the compatibility report).
    pub fn homes_view(&self, configured: &Value, found: &Value) -> Res<Value> {
        let os = self.host.os();
        if !pyval::truthy(configured) {
            return homes::view(&*os, configured, found, &Value::Null, false).map_err(other_class);
        }
        let version = (|| -> Option<Value> {
            let loaded = car_policy::settings::load(&*os, &self.settings_path()).ok()?;
            let reported = self.host.compat_view(&self.state_dir(), &loaded);
            let Value::Object(view) = &reported else {
                return None;
            };
            match view.get("engine") {
                Some(Value::Object(engine)) => {
                    Some(engine.get("version").cloned().unwrap_or(Value::Null))
                }
                _ => None,
            }
        })()
        .unwrap_or(Value::Null);
        homes::view(&*os, configured, found, &version, true).map_err(other_class)
    }

    /// `read_power_action(now)`'s `read_file`: (why, document).
    pub fn read_power_action(&self) -> Res<(&'static str, Value)> {
        self.read_power_action_at(self.host.now())
    }

    /// `read_file(path, now)`: (why, document) as of `now`.
    pub fn read_power_action_at(&self, now: f64) -> Res<(&'static str, Value)> {
        let path = self.paths.path(car_config::Which::PowerActionFile);
        if car_config::paths::is_link(&path.to_string_lossy()) {
            return Ok((poweraction::READ_INVALID, Value::Null));
        }
        let info = match std::fs::metadata(path) {
            Ok(info) => info,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((poweraction::READ_MISSING, Value::Null));
            }
            Err(_) => return Ok((poweraction::READ_UNREADABLE, Value::Null)),
        };
        if info.len() > POWER_FILE_LIMIT {
            return Ok((poweraction::READ_INVALID, Value::Null));
        }
        let bytes = match self.host.read_file(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((poweraction::READ_MISSING, Value::Null));
            }
            Err(_) => return Ok((poweraction::READ_UNREADABLE, Value::Null)),
        };
        let Ok(text) = String::from_utf8(bytes) else {
            return Ok((poweraction::READ_INVALID, Value::Null));
        };
        let parsed = match car_machine::compat::loads(&text) {
            Ok(parsed) => parsed,
            Err(_) => return Ok((poweraction::READ_INVALID, Value::Null)),
        };
        let document =
            poweraction::read_document(&parsed, &Value::Float(now)).map_err(other_class)?;
        if matches!(document, Value::Null) {
            // A clock correction can make a valid arming temporarily unreadable. It is not off.
            if !matches!(
                poweraction::read_document(&parsed, &Value::Float(f64::MAX))
                    .map_err(other_class)?,
                Value::Null
            ) {
                return Ok((poweraction::READ_UNREADABLE, Value::Null));
            }
            Ok((poweraction::READ_INVALID, Value::Null))
        } else {
            Ok((poweraction::READ_OK, document))
        }
    }

    /// `power_view()`: what a surface is told of the file, or None while there is no file.
    pub fn power_view(&self) -> Res<Option<Value>> {
        let (why, document) = self.read_power_action()?;
        if why == poweraction::READ_MISSING {
            return Ok(None);
        }
        if why == poweraction::READ_UNREADABLE {
            let mut view = Map::new();
            view.insert("unreadable".into(), Value::Bool(true));
            return Ok(Some(Value::Object(view)));
        }
        poweraction::view(&document).map(Some).map_err(other_class)
    }

    /// The facts before the edition adds its answer.
    pub fn observe(&self) -> Res<Observed> {
        self.observe_configured(|_| {})
    }

    /// The panel sets its language as soon as settings are known, even if opening state fails.
    pub(crate) fn observe_configured(&self, configured: impl FnOnce(&Map)) -> Res<Observed> {
        self.observe_from(None, configured, || self.open_status())
    }

    /// The same host questions and base status without reopening state.
    pub fn observe_with(&self, _store: &Store, look: &Look) -> Res<Observed> {
        self.observe_from(None, |_| {}, || self.tick_status(look))
    }

    /// The popup needs the edition's answer too, exactly once per successful status.
    pub fn get_status_with(&self, store: &Store, look: &Look) -> Res<Value> {
        self.render_status(self.observe_with(store, look)?)
    }

    pub(crate) fn window_status(&self) -> Res<Value> {
        let mut extra = Map::new();
        let facts = self.observe_from(Some(&mut extra), |_| {}, || self.open_status())?;
        let mut status = self.render_status(facts)?;
        if let Value::Object(map) = &mut status {
            map.extend(extra);
        }
        Ok(status)
    }

    fn observe_from(
        &self,
        mut extra: Option<&mut Map>,
        configured: impl FnOnce(&Map),
        read: impl FnOnce() -> Res<StateFacts>,
    ) -> Res<Observed> {
        let held = self.managed();
        let os = self.host.os();
        let loaded = match car_policy::settings::read(&*os, &self.settings_path()) {
            Err(car_policy::settings::SettingsError::Unreadable { .. }) => {
                if let Some(fields) = extra.as_deref_mut() {
                    fields.insert("settings_unreadable".into(), Value::Bool(true));
                }
                car_policy::settings::defaults()
            }
            result => result.map_err(other)?,
        };
        let values = managed::clamp(&loaded, &held);
        configured(&values);
        let StateFacts {
            enabled,
            observe_only,
            counts,
            legacy,
            watcher,
            watcher_homes,
            codes,
            pending,
            marks,
        } = read()?;
        let enabled = enabled && !held.disable_auto_resume;
        let observe = observe_only || values.get("observe_only").is_some_and(pyval::truthy);
        let configured = values.get(homes::FIELD).cloned().unwrap_or(Value::Null);
        let configured = if pyval::truthy(&configured) {
            configured
        } else {
            Value::Array(Vec::new())
        };
        let seen = self.failure_seen_at()?;
        let failure = crate::seen::unseen_failure(marks.as_ref(), seen);
        let unconfirmed = crate::seen::unseen_unconfirmed(marks.as_ref(), seen);
        if let Some(fields) = extra
            && let Some(at) = failure.into_iter().chain(unconfirmed).reduce(f64::max)
        {
            fields.insert("failure_through".into(), Value::Float(at));
        }
        Ok(Observed {
            version: self.host.version(),
            edition: edition::shown(self.plug()),
            enabled,
            observe_only: observe,
            watcher,
            upgrade_pending: legacy,
            startup_enabled: self.startup_enabled(),
            pending,
            states: observed::counts(counts),
            codes,
            failure_unseen: failure.is_some(),
            unconfirmed_unseen: unconfirmed.is_some(),
            settings: values,
            managed: held
                .active()
                .then(|| Value::Array(held.codes().into_iter().map(Value::from).collect())),
            codex_homes: self.homes_view(&configured, &watcher_homes)?,
            power_action: self.power_view()?,
        })
    }

    /// One rendering and one edition question for every consumer, including the dashboard and MCP.
    pub fn get_status(&self) -> Res<Value> {
        self.render_status(self.observe()?)
    }

    pub(crate) fn render_status(&self, observed: Observed) -> Res<Value> {
        let mut facts = observed.into_value();
        if let Answer::Is(added) = self.plug().surface(Surface::Status, &facts)
            && let Value::Object(status) = &mut facts
        {
            // v0.6.26 final: the last usage reading is the newest of the watcher's and the meter's (domain/usage.newest),
            // the one every surface says. Only a plug's meter can make it another - a new object, which is what the
            // reference tests for (`is not`) - so the standard edition's status is exactly what it was.
            let reading = match status.get("watcher") {
                Some(Value::Object(fields)) => fields.get("usage").cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            };
            let made =
                car_machine::domain::usage::newest_made(&reading, &added).map_err(other_class)?;
            status.insert(Str::from(car_policy::plug::EXTRA), added);
            if let Some(newest) = made
                && let Some(Value::Object(fields)) = status.get_mut("watcher")
            {
                // `dict(watcher, usage=newest)`: the key keeps its place, or comes last where it was not there.
                fields.insert(Str::from("usage"), newest);
            }
        }
        if let Value::Object(status) = &mut facts
            && let Some(mut desktop) = self
                .host
                .parts()
                .desktop(&self.host.codex_home(), &self.paths)
        {
            desktop.shift_remove("home");
            desktop.shift_remove("identity");
            status.insert("desktop".into(), Value::Object(desktop));
        }
        Ok(facts)
    }
}

/// `poweraction.FILE_LIMIT`.
const POWER_FILE_LIMIT: u64 = 32 * 1024;

/// A Python exception named by a pure function's error.
pub(crate) fn other_class(class: &'static str) -> Failure {
    Failure::Other(class.to_owned())
}
