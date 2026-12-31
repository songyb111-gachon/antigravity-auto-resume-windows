//! `engine/push.py` (seat S7.3b): send notices to your phone or inbox (push_notices).
//!
//! At P20 core tells the plug of each notice it hands to the card or the toast - its kind, its category word, its
//! record's place in Pending and when. Here that kind is mapped to a closed event ([`event_of`]; a kind not in the map
//! is not pushed), held to the events the person picked (a bit set in [`EVENTS`]' order) and to the channels switched
//! on, and written to the outbox, one row a channel - only while it stands on and recovery is not paused, and only as
//! far as the outbox's hour leaves room. Watched, nothing is written: the answer says it would have been pushed. At P8
//! the errand starts the courier where a row waits (at most once a minute).
//!
//! How the watcher before this one ended (WADV2-2) is told here too, at a watcher's first tick: core has no notice of
//! it, for a watcher that is gone tells nothing. Core's heartbeat still says it then - this watcher writes its own after
//! the tick - and one message is written for it ([`ended`], [`PushNotices::tell_ended`]): that it restarted where the
//! memory guard had stopped it or crash_restart started it again, else that it stopped unexpectedly. The memory guard's
//! own notice is not pushed: the courier would go with the watcher that is about to end.

use std::sync::Arc;

use car_config::Paths;
use car_machine::json::Value;
use car_policy::plug::{Errand, Guards, HookFailed, Point, View};

use crate::capabilities::{Binding, Code, Raised, Said, Spoke};
use crate::control::courier::events;
use crate::courier::outbox;
use crate::courier::scoped::CourierScoped;
use crate::state::scoped::Scoped;
use crate::state::sql;
use crate::vocabulary::{CourierChannel, CourierEvent};

pub const CAPABILITY: &str = "push_notices";
pub const USAGE_LIMIT: &str = "usage_limit";
pub const ON: i64 = 1;
pub const OFF: i64 = 2;
/// The notice of the memory guard's stop.
const MEMORY_STOPPED: &str = "memory_stopped";

/// `bit(event)`.
pub fn bit(event: CourierEvent) -> i64 {
    let at = events().iter().position(|each| *each == event).unwrap_or(0);
    1 << at
}

/// `DEFAULT_EVENTS`.
pub fn default_events() -> i64 {
    [
        CourierEvent::UsageLimitDetected,
        CourierEvent::Recovered,
        CourierEvent::Failed,
        CourierEvent::NeedsYou,
    ]
    .into_iter()
    .map(bit)
    .sum()
}

/// `KINDS[kind]`: the notifier's kinds as the events they are.
fn kind_event(kind: &str) -> Option<CourierEvent> {
    match kind {
        "resumed" => Some(CourierEvent::Recovered),
        "failed" | "stopped" => Some(CourierEvent::Failed),
        "needs_you" => Some(CourierEvent::NeedsYou),
        "memory_stopped" => Some(CourierEvent::StoppedUnexpectedly),
        "restarted" => Some(CourierEvent::Restarted),
        "update_offered" => Some(CourierEvent::UpdateOffered),
        _ => None,
    }
}

/// `event_of(facts)`: the closed event of a notice core told of, or None.
pub fn event_of(facts: &Value) -> Option<CourierEvent> {
    let Value::Object(facts) = facts else {
        return None;
    };
    let kind = match facts.get("kind") {
        Some(Value::Str(kind)) => kind.as_str()?,
        _ => return None,
    };
    if kind == "interruption" {
        let category = facts.get("category").and_then(crate::state::py::text);
        return (category == Some(USAGE_LIMIT)).then_some(CourierEvent::UsageLimitDetected);
    }
    kind_event(kind)
}

/// `picked(bits, event)`.
pub fn picked(bits: &Value, event: CourierEvent) -> bool {
    match bits {
        Value::Int(bits) => {
            bits.as_i64().is_some_and(|bits| bits & bit(event) != 0)
                || bits.as_i64().is_none() && false
        }
        _ => false,
    }
}

/// Whether recovery is paused (`report.records.paused`: None where it cannot be told), and how the courier is started
/// (`launch.start_due(paths, now)`): the seams a test fills.
pub type Paused = Arc<dyn Fn(&Paths) -> Option<bool> + Send + Sync>;
pub type Launch = Arc<dyn Fn(&Paths, f64) -> bool + Send + Sync>;

/// A watcher that ended and was not stopped by anyone: when it was last known, and whether its memory guard ended it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ended {
    pub seen: f64,
    pub guard: bool,
}
pub type Before = Arc<dyn Fn(&Paths) -> Option<Ended> + Send + Sync>;

/// How the watcher of core's heartbeat `status` ended, read by the watcher `pid` in this sign-in and start of Windows:
/// None for one that was stopped, that went with Windows or a sign-out, or that is `pid` itself.
pub fn ended(
    status: &car_machine::json::Map,
    pid: i64,
    sign_in: Option<&str>,
    booted_at: Option<f64>,
) -> Option<Ended> {
    use car_machine::vocab_gen::domain_vocabulary::WatcherEnd;
    if status.get("pid") == Some(&Value::from(pid)) {
        return None;
    }
    let (how, seen) =
        car_control::status::how_it_ended(Some(status), Some(false), sign_in, booted_at);
    let guard = how == Value::from(WatcherEnd::MemoryGuard.as_str());
    if !guard && how != Value::from(WatcherEnd::Unexpected.as_str()) {
        return None;
    }
    let seen = crate::state::py::as_f64(&seen)?;
    Some(Ended { seen, guard })
}

/// [`ended`] of this installation's heartbeat, asked by this process; None where there is no state to read.
fn ended_before(paths: &Paths) -> Option<Ended> {
    let state = std::path::Path::new(&paths.state_dir);
    if !state.join(car_config::names::DATABASE).is_file() {
        return None;
    }
    let store = car_store::Store::open(state, Arc::new(car_control::host::Probe)).ok()?;
    let status = store.watcher_status().ok()??;
    ended(
        &status,
        i64::from(std::process::id()),
        car_platform::ownprocess::sign_in().as_deref(),
        car_platform::ownprocess::booted_at(),
    )
}

/// The channels switched on in `options`, where the person picked `event`.
fn channels_for(options: &sql::Row, event: CourierEvent) -> Vec<Value> {
    if !picked(options.get("push_events").unwrap_or(&Value::Null), event) {
        return Vec::new();
    }
    let on = |channel: &&CourierChannel| {
        sql::py_eq(
            options.get(channel.as_str()).unwrap_or(&Value::Null),
            &Value::from(ON),
        )
    };
    let channels = CourierChannel::ALL.iter().filter(on);
    channels.map(|each| Value::from(each.as_str())).collect()
}

/// `PushNotices(paths)`.
pub struct PushNotices {
    pub paths: Paths,
    /// How the watcher before this one ended: asked once, at the first tick.
    pub before: Option<Before>,
    pending_end: Option<Ended>,
    binding: Option<Binding>,
    paused: Paused,
    launch: Launch,
}

struct StartErrand {
    paths: Paths,
    now: f64,
    launch: Launch,
}

impl Errand for StartErrand {
    fn run(&self, _view: &dyn View, _guards: &mut Guards<'_>) -> Result<Value, HookFailed> {
        (self.launch)(&self.paths, self.now);
        Ok(Value::Null)
    }
}

impl PushNotices {
    pub fn new(paths: Paths, paused: Paused, launch: Launch) -> PushNotices {
        PushNotices {
            paths,
            before: None,
            pending_end: None,
            binding: None,
            paused,
            launch,
        }
    }

    /// The one message for the watcher `ended`, written once: a row of either event raised since it was last known says
    /// it was told, where a watcher ended again before its first heartbeat.
    fn tell_ended(&self, scoped: &Scoped<'_>, ended: Ended) -> Result<bool, crate::state::Error> {
        let (stopped, restarted) = (CourierEvent::StoppedUnexpectedly, CourierEvent::Restarted);
        if !scoped.armed(&Value::from(CAPABILITY)) {
            return Ok(true);
        }
        match (self.paused)(&self.paths) {
            None => return Ok(false),
            Some(true) => return Ok(true),
            Some(false) => {}
        }
        if outbox::raised_since(scoped.state, &[stopped, restarted], ended.seen)? {
            return Ok(true);
        }
        let again = || -> Result<bool, crate::state::Error> {
            let since = scoped.state.restarts_since(&Value::Float(ended.seen))?;
            let last = since.last();
            Ok(last.is_some_and(|row| sql::truthy(sql::get(row, "restarted"))))
        };
        // started again after a crash is both: a person who picked only the stop is told of the stop
        let events: &[CourierEvent] = match ended.guard {
            true => &[restarted],
            false if again()? => &[restarted, stopped],
            false => &[stopped],
        };
        let options = scoped.options()?;
        for event in events {
            let channels = channels_for(&options, *event);
            if !channels.is_empty() {
                let (word, none) = (Value::from(event.as_str()), Value::Null);
                scoped
                    .outbox()
                    .enqueue(&channels, &word, &none, &none, scoped.now())?;
                break;
            }
        }
        Ok(true)
    }
}

impl Code for PushNotices {
    fn bind(&mut self, binding: Binding) -> Option<Result<(), Raised>> {
        self.binding = Some(binding);
        Some(Ok(()))
    }

    /// P20: the notice written to the outbox for each channel switched on, while on; NOTICE - what it did or would have
    /// done - or DEFER where it is not one to push.
    fn notice(&mut self, facts: &Value) -> Spoke {
        let Some(binding) = &self.binding else {
            return Ok(Said::Defer);
        };
        let Some(event) = event_of(facts) else {
            return Ok(Said::Defer);
        };
        if matches!(facts, Value::Object(facts) if facts.get("kind") == Some(&Value::from(MEMORY_STOPPED)))
        {
            return Ok(Said::Defer);
        }
        let paths = self.paths.clone();
        let paused = self.paused.clone();
        let answer = binding.with(|scoped| -> Result<Said, Raised> {
            let options = scoped
                .options()
                .map_err(|error| Raised::new(error.class()))?;
            let channels = channels_for(&options, event);
            if channels.is_empty() {
                return Ok(Said::Defer);
            }
            if !scoped.armed(&Value::from(CAPABILITY)) {
                return Ok(Said::Value(Value::from(Point::Notice.as_str())));
            }
            if paused(&paths) != Some(false) {
                return Ok(Said::Defer);
            }
            let Value::Object(facts) = facts else {
                return Ok(Said::Defer);
            };
            let category = match facts.get("category") {
                Some(Value::Str(text)) => Value::Str(text.clone()),
                _ => Value::Null,
            };
            // `isinstance(at, (int, float))` holds for a bool too: True is 1.0 and False 0.0, as `float(at)` reads them
            let at = match facts.get("at") {
                Some(Value::Bool(flag)) => f64::from(u8::from(*flag)),
                Some(at @ (Value::Int(_) | Value::Float(_))) => {
                    crate::state::py::as_f64(at).unwrap_or(f64::NAN)
                }
                _ => scoped.now(),
            };
            let task = outbox::alias(facts.get("alias_index").unwrap_or(&Value::Null));
            let written = scoped
                .outbox()
                .enqueue(
                    &channels,
                    &Value::from(event.as_str()),
                    &category,
                    &task,
                    at,
                )
                .map_err(|error| Raised::new(error.class()))?;
            Ok(if written != 0 {
                Said::Value(Value::from(Point::Notice.as_str()))
            } else {
                Said::Defer
            })
        });
        answer.unwrap_or(Ok(Said::Defer))
    }

    /// P8: the courier started where a row of the outbox waits (at most once a minute); at the first, a row for how the
    /// watcher before this one ended. Keep the previous heartbeat across a failed
    /// read or write. By the next tick the current watcher may have replaced it.
    fn tick(&mut self, _view: &dyn View) -> Spoke {
        if let Some(before) = self.before.take() {
            self.pending_end = before(&self.paths);
        }
        let Some(binding) = &self.binding else {
            return Ok(Said::Defer);
        };
        let mut settled = false;
        let found = binding.with(|scoped| {
            if let Some(ended) = self.pending_end {
                settled = self.tell_ended(scoped, ended).unwrap_or(false);
            }
            let now = scoped.now();
            match scoped.outbox().waiting(now) {
                Ok(true) => Some(now),
                _ => None,
            }
        });
        if settled {
            self.pending_end = None;
        }
        Ok(match found.flatten() {
            Some(now) => Said::Errand(Box::new(StartErrand {
                paths: self.paths.clone(),
                now,
                launch: self.launch.clone(),
            })),
            None => Said::Defer,
        })
    }
}

/// `make(paths)`.
pub fn make(paths: &Paths) -> Option<Box<dyn Code>> {
    let mut code = PushNotices::new(
        paths.clone(),
        Arc::new(|paths: &Paths| crate::report::reading::paused(paths)),
        Arc::new(|paths: &Paths, now: f64| {
            crate::courier::launch::start_due(paths, Some(now), &[])
        }),
    );
    code.before = Some(Arc::new(ended_before));
    Some(Box::new(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Links;
    impl car_config::Links for Links {
        fn is_symlink(&self, _: &std::path::Path) -> bool {
            false
        }
    }

    /// The product's read of core's heartbeat: nothing is made where there is no state, a watcher that is gone is told
    /// apart from this process.
    #[test]
    fn the_watcher_before_is_read_from_cores_heartbeat() {
        let folder =
            std::env::temp_dir().join(format!("car-v0629-push-before-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let root = folder.to_str().unwrap();
        let os = car_config::Os::here(false, Arc::new(Links));
        let paths = Paths::new(Some(root), root, &|_| None, os).unwrap();
        let state = std::path::Path::new(&paths.state_dir).to_path_buf();
        assert_eq!(ended_before(&paths), None);
        assert!(!state.join("state.sqlite").exists());
        let store = car_store::Store::open(&state, Arc::new(car_control::host::Probe)).unwrap();
        let own = i64::from(std::process::id());
        for (pid, found) in [(own + 1, true), (own, false)] {
            let beat = car_store::watcher::Beat {
                pid,
                session_id: "session".into(),
                started_at: Value::Float(1_000_000.0),
                ok: true,
                engine_state: "ok".into(),
                code_version: "0".into(),
                usage: None,
                awake_since: Value::Null,
                memory_peak: Value::Null,
                sign_in: Value::from(car_platform::ownprocess::sign_in().unwrap().as_str()),
                booted_at: Value::Float(car_platform::ownprocess::booted_at().unwrap()),
                homes: Value::Null,
            };
            store.heartbeat(1_000_060.0, &beat).unwrap();
            let seen = Ended {
                seen: 1_000_060.0,
                guard: false,
            };
            assert_eq!(ended_before(&paths), found.then_some(seen), "{pid}");
        }
        drop(store);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
