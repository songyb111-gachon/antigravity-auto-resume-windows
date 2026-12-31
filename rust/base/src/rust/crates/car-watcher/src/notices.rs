//! The watcher's notices by exactly one route (runtime/app.py `_notifier`'s announce, `_deliver`, `_watcher_notice`,
//! `_show_watcher_notice`): the card where the host attached its stack and Windows says a card may be shown now
//! (`notice_presence`, car-platform `presence`), else today's toast.
//!
//! A card goes to the host as the `notice` event (`events::Events::hand_over`); the host ends it with
//! `notice_complete {id, shown}` (`notifier.complete`: the silent history copy once it was seen, else the toast).

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use car_machine::json::{Map, Value};
use car_machine::localclock::LocalClock;
use car_store::Store;
use car_surface::notice_inbox::Inbox;
use car_surface::notifier::Notice;
use car_surface::seam::{PowerShell, Raised};

use crate::app::Probe;
use crate::events::Events;
use crate::fail::{Fault, Res};
use crate::toasts::Toasts;

/// A test's stand-ins for this PC's presence probes and its toast's PowerShell (seat ui6: car-harness's `app.announce`
/// only). The product never installs one: with none, `presence` and every toast are this PC's own.
#[doc(hidden)]
#[derive(Clone)]
pub struct StandIn {
    /// `notifier._presence()` as the test has it.
    pub presence: Arc<dyn Fn() -> Result<Value, Raised> + Send + Sync>,
    /// `pwsh.executable()` and `pwsh.run` as the test has them.
    pub powershell: Arc<dyn PowerShell + Send + Sync>,
    /// `notify._local_time` as the test has it (it patches it), where it differs from this PC's clock.
    pub clock: Option<Arc<dyn LocalClock + Send + Sync>>,
}

static STAND_IN: Mutex<Option<StandIn>> = Mutex::new(None);

/// Puts `seam` in place of this PC's presence and toast until the next call (None: this PC's own again).
#[doc(hidden)]
pub fn stand_in(seam: Option<StandIn>) {
    *STAND_IN.lock().unwrap_or_else(PoisonError::into_inner) = seam;
}

fn standing() -> Option<StandIn> {
    STAND_IN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The local clock a notice's words are spoken with (`notify._local_time`): this PC's, or a test's stand-in.
pub fn local_clock() -> Arc<dyn LocalClock + Send + Sync> {
    standing()
        .and_then(|seam| seam.clock)
        .unwrap_or_else(|| Arc::new(car_platform::localclock::Crt))
}

/// `notifier._presence()`: `notice_presence.snapshot(notify.aumid())`, each answer an int, a bool or None.
pub fn presence() -> Result<Value, Raised> {
    if let Some(seam) = standing() {
        return (seam.presence)();
    }
    let found = car_platform::presence::snapshot(Some(car_surface::notify::aumid()));
    let int = |answer: Option<i32>| answer.map_or(Value::Null, |n| Value::from(i64::from(n)));
    let flag = |answer: Option<bool>| answer.map_or(Value::Null, Value::Bool);
    let mut map = Map::new();
    map.insert("notification_state".into(), int(found.notification_state));
    map.insert("notification_mode".into(), int(found.notification_mode));
    map.insert("app_notifications".into(), int(found.app_notifications));
    map.insert("screen_reader".into(), flag(found.screen_reader));
    map.insert("remote_session".into(), flag(found.remote_session));
    map.insert("session_locked".into(), flag(found.session_locked));
    Ok(Value::Object(map))
}

/// `notify.show_content(content, silent)` through this PC's PowerShell.
fn show(content: &Map, silent: bool) -> car_machine::pyval::Py<bool> {
    if let Some(seam) = standing() {
        return car_surface::notify::show_content(seam.powershell.as_ref(), content, silent);
    }
    let shell = car_surface::seam::SystemPowerShell::system();
    car_surface::notify::show_content(&shell, content, silent)
}

/// `settings.get(CARD_SETTING, True) is True`.
pub fn card_setting(values: &Value) -> Value {
    let chosen = match values {
        Value::Object(map) => map.get(car_surface::notifier::CARD_SETTING).cloned(),
        _ => None,
    };
    Value::Bool(matches!(chosen, None | Some(Value::Bool(true))))
}

/// `notifier.deliver(notice, inbox=..., setting=...)` with this PC's presence and toast: whether it was shown.
pub fn deliver(notice: &Notice, inbox: Option<&Inbox<Notice>>, setting: &Value) -> Res<bool> {
    let (_, shown) = car_surface::notifier::deliver(notice, inbox, setting, &presence, &show)
        .map_err(|class| Fault::named(class, ""))?;
    Ok(shown)
}

/// `notifier.complete(notice, shown)`: the silent history copy, or today's toast. Runs PowerShell.
pub fn complete(notice: &Notice, shown: &Value) -> bool {
    car_surface::notifier::complete(notice, shown, &show).unwrap_or(false)
}

/// v0.6.27 beta.2 (NU5): the switch a watcher notice is told under: its own, but for the notice of a label of Codex's this
/// version does not know, which goes under the needs-you switch as a conversation that needs a person does - it is one
/// nothing here will recover.
pub fn governing(event: &str) -> &str {
    if event == "unknown_label" {
        "needs_you"
    } else {
        event
    }
}

/// What a route needs of the watcher: its settings in force, its plug (P20), its state folder and its events.
#[derive(Clone)]
pub struct Route {
    pub settings: Arc<Mutex<Map>>,
    pub plug: Arc<car_policy::plug::Guarded>,
    pub state_dir: String,
    pub events: Arc<Events>,
}

impl Route {
    pub fn values(&self) -> Value {
        Value::Object(
            self.settings
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        )
    }

    /// `App._deliver(notice, detail, inbox=..., setting=...)`: told first to a plug that wants it, then delivered.
    pub fn deliver(&self, notice: &Notice, detail: &Map, card: bool, setting: &Value) -> Res<bool> {
        let detail = Value::Object(detail.clone());
        let state_dir = self.state_dir.clone();
        let opened = || -> Result<Value, Raised> {
            let store = Store::open_with(
                Path::new(&state_dir),
                car_store::Options::new(Arc::new(Probe)),
            )
            .map_err(|_| Raised::new("StoreError"))?;
            store
                .pending()
                .map(|rows| Value::Array(rows.into_iter().map(Value::Object).collect()))
                .map_err(|_| Raised::new("StoreError"))
        };
        self.plug.notice(&|| {
            car_surface::notifier::told(
                notice,
                &detail,
                Some(&opened),
                Value::Float(crate::clock::wall()),
            )
            .ok()
        });
        let inbox = card.then(|| self.events.inbox());
        deliver(notice, inbox, setting)
    }

    /// `_show_watcher_notice(event, detail, final)`: a notice about the watcher itself; the power action's are raised
    /// whatever the switches say, and a `final` one is the toast (the card's host ends with this watcher).
    pub fn watcher_notice(&self, event: &str, detail: &Map, last: bool) -> Res<bool> {
        let values = self.values();
        let fail = |class: &'static str| Fault::named(class, "");
        let power = car_surface::notifier::POWER_STATUS
            .iter()
            .any(|(name, _)| *name == event);
        // v0.6.27 beta.2 (NU5): the notice of a label this version does not know is told under the needs-you switch,
        // as a conversation that needs a person is: it is one that nothing here will recover.
        if !power
            && !car_policy::settings::notification_enabled(&values, governing(event))
                .map_err(fail)?
        {
            return Ok(false);
        }
        let locale = match &values {
            Value::Object(settings) => crate::surface::language(settings),
            _ => crate::surface::language(&Map::new()),
        };
        let clock = local_clock();
        let speech = car_surface::speech::Speech::new(locale, clock.as_ref());
        let stay = Value::Array(
            car_policy::settings::notice_kinds::chosen(&values)
                .into_iter()
                .map(Value::from)
                .collect(),
        );
        let built = car_surface::notifier::build(
            &speech,
            &Value::from(event),
            &Value::Object(detail.clone()),
            &car_machine::json::NULL,
            false,
            // About the watcher itself: it has no conversation that a click could open elsewhere.
            car_surface::notifier::click_destination(&values, false),
            &stay,
        )
        .map_err(fail)?;
        let Some(notice) = built else {
            return Ok(false);
        };
        if event == crate::afterwork::GRACE {
            // Windows can accept a toast while suppressing its popup.
            use car_surface::notice_presence::{
                APP_ENABLED, MODE_UNRESTRICTED, QUNS_ACCEPTS_NOTIFICATIONS,
            };
            let Ok(Value::Object(facts)) = &presence() else {
                return Ok(false);
            };
            if facts.get("notification_state") != Some(&Value::from(QUNS_ACCEPTS_NOTIFICATIONS))
                || facts.get("notification_mode") != Some(&Value::from(MODE_UNRESTRICTED))
                || facts.get("app_notifications") != Some(&Value::from(APP_ENABLED))
                || facts.get("session_locked") != Some(&Value::Bool(false))
            {
                return Ok(false);
            }
        }
        let card = card_for(event, last, &values);
        self.deliver(&notice, detail, !last, &Value::Bool(card))
    }
}

/// `_watcher_notice(event, detail, final=...)`: a final one raised now, the rest queued off the tick path on the
/// watcher's own Toasts (made at the first).
pub struct WatcherNotices {
    route: Route,
    log: crate::toasts::Log,
    toasts: OnceLock<Toasts>,
}

impl WatcherNotices {
    pub fn new(route: Route, log: crate::toasts::Log) -> WatcherNotices {
        WatcherNotices {
            route,
            log,
            toasts: OnceLock::new(),
        }
    }

    pub fn notice(&self, event: &str, detail: Map, last: bool) -> Res<bool> {
        // The countdown may start only if the card or toast actually accepted it.
        if last || event == crate::afterwork::GRACE {
            let accepted = self.route.watcher_notice(event, &detail, last)?;
            if !accepted && event == crate::afterwork::GRACE {
                return Err(Fault::named(
                    "OSError",
                    "power countdown notice unavailable",
                ));
            }
            return Ok(accepted);
        }
        let toasts = self.toasts.get_or_init(|| {
            let route = self.route.clone();
            Toasts::new(
                Arc::new(move |event: &str, detail: &Map| {
                    route.watcher_notice(event, detail, false)
                }),
                Arc::clone(&self.log),
            )
            .tracked(&self.route.events.pending)
        });
        Ok(toasts.call(event, &detail))
    }
}

/// The `notice` event's notice (CardStack.Show): `{id, key, title, stays, view, letters}`, the view
/// `notice_card.view(notice)` and the letters `fonts._letters(view["locale"])`.
pub fn card_event(id: i64, notice: &Notice) -> Value {
    let view = car_surface::notice_card::view(notice);
    let locale = match view.get("locale") {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    };
    let mut map = Map::new();
    map.insert("id".into(), Value::from(id));
    let key = if notice.kind == crate::afterwork::GRACE {
        Value::from(crate::afterwork::GRACE)
    } else {
        notice.key.clone()
    };
    map.insert("key".into(), key);
    map.insert("title".into(), notice.title.clone());
    map.insert("stays".into(), Value::Bool(notice.stays));
    map.insert("view".into(), Value::Object(view));
    map.insert(
        "letters".into(),
        Value::from(crate::surface::letters_of(&locale).as_str()),
    );
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(title: &str, stays: bool) -> Notice {
        Notice {
            kind: "resumed".into(),
            status: "resumed".into(),
            title: Value::from(title),
            line: Value::from("A line"),
            origin: Value::Null,
            chip: None,
            chip_tone: None,
            actions: Vec::new(),
            content: Vec::new(),
            locale: "ko".into(),
            key: Value::from("thread-1"),
            click: "default".into(),
            stays,
        }
    }

    #[test]
    fn a_posted_notice_is_handed_to_the_host_as_one_card_event_and_ended_once() {
        let events = Arc::new(Events::new());
        // Not attached: the inbox refuses, and the caller raises the toast.
        assert!(!events.inbox().post(notice("first", false)));
        events.attach_cards();
        assert!(events.cards_attached());
        assert!(events.inbox().post(notice("Codex Auto Resume", true)));
        assert!(events.inbox().post(notice("second", false)));
        let first = events
            .next(std::time::Duration::from_millis(10))
            .expect("a notice event");
        let Value::Object(event) = &first else {
            panic!("{first:?}")
        };
        assert_eq!(event.get("kind"), Some(&Value::from("notice")));
        let Some(Value::Object(card)) = event.get("notice") else {
            panic!("{first:?}")
        };
        let names: Vec<&str> = card.keys().filter_map(|key| key.as_str()).collect();
        assert_eq!(names, ["id", "key", "title", "stays", "view", "letters"]);
        assert_eq!(card.get("id"), Some(&Value::from(1i64)));
        assert_eq!(card.get("key"), Some(&Value::from("thread-1")));
        assert_eq!(card.get("title"), Some(&Value::from("Codex Auto Resume")));
        assert_eq!(card.get("stays"), Some(&Value::Bool(true)));
        let Some(Value::Object(view)) = card.get("view") else {
            panic!("{card:?}")
        };
        assert_eq!(view.get("locale"), Some(&Value::from("ko")));
        let letters = crate::surface::letters_of("ko");
        assert_eq!(card.get("letters"), Some(&Value::from(letters.as_str())));
        let second = events
            .next(std::time::Duration::from_millis(10))
            .expect("the second");
        let Value::Object(second) = &second else {
            unreachable!()
        };
        let Some(Value::Object(card)) = second.get("notice") else {
            unreachable!()
        };
        assert_eq!(card.get("id"), Some(&Value::from(2i64)));
        // Ended once, by its id as the host's reader writes it (a double) or as an int.
        assert!(events.take_posted(&Value::Float(1.0)).is_some());
        assert!(events.take_posted(&Value::from(1i64)).is_none());
        assert!(events.take_posted(&Value::from("2")).is_none());
        assert!(events.take_posted(&Value::from(2i64)).is_some());
        // Detached: refused again; once ended, a wake hands nothing over.
        assert!(events.detach_cards().is_empty());
        assert!(!events.inbox().post(notice("third", false)));
        events.attach_cards();
        events.end(0);
        assert!(!events.inbox().post(notice("fourth", false)));
    }

    #[test]
    fn the_notice_of_an_unknown_label_is_told_under_the_needs_you_switch_and_the_master_switch() {
        let told = |settings: &str| {
            let values = car_machine::json::from_str(settings).expect("settings");
            car_policy::settings::notification_enabled(&values, governing("unknown_label"))
                .expect("a switch")
        };
        // The needs-you notices are off until a person turns them on, and this one follows them.
        assert!(!told("{}"), "off until the needs-you notices are turned on");
        assert!(told("{\"notify_needs_you\": true}"));
        assert!(!told("{\"notify_needs_you\": false}"));
        assert!(told(
            "{\"notify_needs_you\": true, \"notify_starting\": false}"
        ));
        assert!(!told(
            "{\"notify_needs_you\": true, \"notifications\": false}"
        ));
        // No switch of its own: a setting by that name decides nothing.
        assert!(told(
            "{\"notify_needs_you\": true, \"notify_unknown_label\": false}"
        ));
        assert!(!told(
            "{\"notify_needs_you\": false, \"notify_unknown_label\": true}"
        ));
        // Every other notice is told under its own name, as before.
        for event in ["resumed", "needs_you", "near_limit", "python_returned"] {
            assert_eq!(governing(event), event);
        }
    }

    #[test]
    fn the_card_setting_is_true_only_when_unset_or_exactly_true() {
        let with = |value: Value| {
            let mut map = Map::new();
            map.insert(car_surface::notifier::CARD_SETTING.into(), value);
            card_setting(&Value::Object(map))
        };
        assert_eq!(card_setting(&Value::Object(Map::new())), Value::Bool(true));
        assert_eq!(with(Value::Bool(true)), Value::Bool(true));
        assert_eq!(with(Value::Bool(false)), Value::Bool(false));
        assert_eq!(with(Value::from(1i64)), Value::Bool(false));
        assert_eq!(with(Value::Null), Value::Bool(false));
    }

    #[test]
    fn presence_answers_the_six_names_card_allowed_reads() {
        let Ok(Value::Object(map)) = &presence() else {
            panic!()
        };
        let names: Vec<&str> = map.keys().filter_map(|key| key.as_str()).collect();
        assert_eq!(
            names,
            [
                "notification_state",
                "notification_mode",
                "app_notifications",
                "screen_reader",
                "remote_session",
                "session_locked"
            ]
        );
    }
}

fn card_for(event: &str, last: bool, values: &Value) -> bool {
    event != crate::afterwork::GRACE && !last && matches!(card_setting(values), Value::Bool(true))
}
#[test]
fn grace_cannot_depend_on_an_unacknowledged_card() {
    assert!(!card_for(
        crate::afterwork::GRACE,
        false,
        &car_machine::json::NULL
    ));
    assert!(card_for("ordinary", false, &car_machine::json::NULL));
}

#[test]
fn a_suppressed_warning_cannot_authorize_power() {
    struct Accepted;
    impl PowerShell for Accepted {
        fn available(&self) -> bool {
            true
        }
        fn run(
            &self,
            _: &str,
            _: &[(&str, &str)],
            _: std::time::Duration,
        ) -> Result<i32, car_surface::seam::NotRun> {
            Ok(0)
        }
    }
    let route = Route {
        settings: Arc::new(Mutex::new(Map::new())),
        plug: Arc::new(car_policy::plug::Guarded::null()),
        state_dir: String::new(),
        events: Arc::new(Events::new()),
    };
    let detail = Map::from([
        ("action".into(), "sleep".into()),
        ("until".into(), Value::Float(1.8e9)),
        ("nonce".into(), "aaaaaaaaaaaaaaaa".into()),
    ]);
    for mode in [0, 1] {
        stand_in(Some(StandIn {
            presence: Arc::new(move || {
                Ok(Value::Object(Map::from([
                    ("notification_state".into(), 5.into()),
                    ("notification_mode".into(), mode.into()),
                    ("app_notifications".into(), 0.into()),
                    ("screen_reader".into(), Value::Bool(false)),
                    ("remote_session".into(), Value::Bool(false)),
                    ("session_locked".into(), Value::Bool(false)),
                ])))
            }),
            powershell: Arc::new(Accepted),
            clock: None,
        }));
        let accepted = route.watcher_notice(crate::afterwork::GRACE, &detail, false);
        stand_in(None);
        assert_eq!(accepted.unwrap(), mode == 0);
    }
}
