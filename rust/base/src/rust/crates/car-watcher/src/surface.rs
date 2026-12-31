//! The catalog, popup and icon actions shared with the host through events.
//! * the catalog's locale and letters (`locale_of(strings)`, `fonts._letters(locale)`), in `surfaces` and `strings`;
//! * the popup's model (car-surface `PopupModel`): read as `perform(("read",), control, source=names)` reads it, its
//!   `view(now)`, each task's row menu and `attention()` - the snapshot's `popup` field
//!   `{view, menus: [[id, row_menu]], read, attention}`;
//! * the three answers the icon asked its control layer (ui/tray/clicks.py `_failure_unseen`, `_unconfirmed_unseen`;
//!   ui/tray/menu.py `_power_armed`), as the snapshot's `failure_unseen`, `unconfirmed_unseen` and `power_armed`;
//! * a popup click (`popup {call, args}`): `(kind, *args)` rebuilt and done as `perform` does it, with the popup's own
//!   pending source, its outcome applied to the model the next snapshot is drawn from.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use car_control::{Control, Failure, parts::Names};
use car_machine::json::{Map, Value};
use car_surface::popup::model::{self, Ctx, PopupModel};
use car_surface::popup::view::Readiness;
use car_surface::seam::{PopupControl, Raised};

/// ui/tray/menu.py `POWER_OFF_WORDS`' keys: the armed actions the icon's menu offers to take back.
pub const POWER_OFF_WORDS: [&str; 3] = ["sleep", "hibernate", "shut_down"];

/// The Interface language's catalog, as the icon is handed it, with what the host cannot derive.
#[derive(Clone, Debug, PartialEq)]
pub struct Catalog {
    /// `interface.catalog()`.
    pub strings: Map,
    /// `l10n.current()`: the language the process speaks (the popup's `Ctx.current`).
    pub language: String,
    /// `locale_of(strings)`.
    pub locale: String,
    /// `fonts._letters(locale)`: every letter that locale's whole catalog draws.
    pub letters: String,
}

/// `interface.catalog()` and its locale and letters, for the language a `system` choice resolves to: Windows' preferred
/// UI languages (car-platform `languages`, as v0.6.26's `l10n._windows_preferred`), then the environment's.
pub fn catalog() -> Catalog {
    catalog_for(&Map::new())
}

pub(crate) fn language(settings: &Map) -> &'static str {
    car_words::interface::resolve(
        settings
            .get("interface_language")
            .and_then(car_machine::pyval::text),
        &|name: &str| std::env::var(name).ok(),
        &car_platform::languages::preferred_ui_languages,
    )
}

pub(crate) fn catalog_for(settings: &Map) -> Catalog {
    let language = language(settings);
    let table = car_words::l10n::catalog(language);
    let mut strings = Map::new();
    for (key, value) in table.iter() {
        strings.insert(key.as_str().into(), Value::from(value.as_str()));
    }
    let locale = car_surface::popup::words::locale_of(&strings, language).to_owned();
    let letters = letters_of(&locale);
    Catalog {
        strings,
        language: language.to_owned(),
        locale,
        letters,
    }
}

/// `fonts._letters(locale)`: `typeface.letters(l10n.catalog(locale).values())`.
pub fn letters_of(locale: &str) -> String {
    let table = car_words::l10n::catalog(locale);
    let texts: Vec<&str> = table.iter().map(|(_, value)| value.as_str()).collect();
    car_platform::typeface::letters(&texts)
}

/// The popup's names (`App.source()`): the app's own state, read-only, with the state folder's split chains.
pub fn names(host: &dyn car_control::host::Host, chains: &str) -> Option<Box<dyn Names>> {
    host.parts()
        .names(host.os(), &host.codex_home(), Some(chains))
}

fn raised(failure: Failure) -> Raised {
    match failure {
        Failure::Control(error) => Raised::coded("ControlError", Value::from(error.code.as_str())),
        Failure::Other(class) => Raised::new(&class),
    }
}

mod read;
pub use read::ControlPopup;
pub(crate) use read::{Acted, tick_view, unavailable};

/// Read the failure flags and the power action, its batch nonce and countdown together.
/// An unreadable power document cannot confirm the countdown has ended.
pub fn icon_answers(control: &Control, snapshot: &mut Map) {
    let marks = snapshot
        .get("failures")
        .filter(|found| car_machine::pyval::truthy(found))
        .cloned();
    let (failed, unconfirmed) = match &marks {
        Some(Value::Object(marks)) => (
            control.failure_unseen(Some(marks)) == Ok(true),
            control.unconfirmed_unseen(Some(marks)) == Ok(true),
        ),
        _ => (false, false),
    };
    snapshot.insert("failure_unseen".into(), Value::Bool(failed));
    snapshot.insert("unconfirmed_unseen".into(), Value::Bool(unconfirmed));
    use car_policy::settings::poweraction::{READ_OK, READ_UNREADABLE};
    let power = match control.read_power_action() {
        Ok((why, doc)) if why == READ_OK => Some(doc),
        Ok((why, _)) if why != READ_UNREADABLE => None,
        _ => {
            for k in ["power_countdown", "power_nonce", "power_armed"] {
                snapshot.shift_remove(k);
            }
            return;
        }
    };
    let nonce = power.as_ref().and_then(|doc| {
        let Value::Object(doc) = doc else { return None };
        let Value::Object(armed) = doc.get("armed")? else {
            return None;
        };
        armed.get("nonce").cloned()
    });
    snapshot.insert("power_nonce".into(), nonce.unwrap_or(Value::Null));
    let counting = matches!(&power,Some(Value::Object(view)) if matches!(view.get("shown"),
        Some(Value::Object(shown)) if shown.get("phase")==Some(&Value::from("grace"))));
    snapshot.insert("power_countdown".into(), counting.into());
    snapshot.insert("power_armed".into(), power_armed(power));
}

fn power_armed(power: Option<Value>) -> Value {
    let Some(Value::Object(view)) = &power else {
        return Value::Null;
    };
    let Some(Value::Object(armed)) = view.get("armed") else {
        return Value::Null;
    };
    match armed.get("action") {
        Some(Value::Str(word)) => match word.as_str() {
            Some(word) if POWER_OFF_WORDS.contains(&word) => Value::from(word),
            _ => Value::Null,
        },
        _ => Value::Null,
    }
}

/// perform's action kind for one of the ten `CONTROL_CALLS` (the two reads are the popup's `read`).
pub fn kind_of(call: &str) -> Option<&'static str> {
    Some(match call {
        "list_pending" | "get_status" => "read",
        "set_enabled" => "enabled",
        "set_interruption_recovery" => "recovery",
        "postpone" => "postpone",
        "unpostpone" => "unpostpone",
        "release_hold" => "release",
        "set_thread_tier" => "tier",
        "set_project_rule" => "project",
        "set_once_words" => "unsay",
        _ => return None,
    })
}

/// What the popup knows between snapshots: its model, whether its first read is done, the language it speaks, and the
/// last tray snapshot sent (so a snapshot can follow a `strings` event or a click at once).
#[derive(Debug, Default)]
pub struct Shared {
    pub(crate) acted: Acted,
    pub model: PopupModel,
    pub read: bool,
    pub language: String,
    pub snapshot: Option<Map>,
}

/// One watcher's popup, held by App (the tick's snapshot) and the Watcher (a click, a `strings` event).
pub type Popup = Arc<Mutex<Shared>>;

pub fn new_popup() -> Popup {
    Arc::new(Mutex::new(Shared::default()))
}

pub fn held(popup: &Popup) -> MutexGuard<'_, Shared> {
    popup.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The watch loop's turn at the popup after a tick (`update_tray`): the popup's read and view, and the tick's snapshot
/// kept for a click's - or None at once, nothing read, while a click holds the popup (REVRACE F3). A click's action
/// holds it across its store writes, which can wait out SQLite's busy time; the tick does not wait behind them: the
/// click sends a snapshot of its own when it is done (`Watcher::snapshot_now`), and the next tick draws all of it again.
pub fn tray_view(
    popup: &Popup,
    control: &dyn PopupControl,
    snapshot: &Map,
    now: f64,
) -> Option<Value> {
    let mut shared = turn(popup)?;
    shared.read(control, now);
    Some(shared.draw(snapshot, now))
}

fn turn(popup: &Popup) -> Option<MutexGuard<'_, Shared>> {
    match popup.try_lock() {
        Ok(shared) => Some(shared),
        Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

pub(crate) fn refresh_words(
    popup: &Popup,
    pending: &mut Option<Catalog>,
    events: &crate::events::Events,
) {
    if pending.is_none() {
        return;
    }
    let Some(mut popup) = turn(popup) else {
        return;
    };
    let Some(catalog) = pending.take() else {
        return;
    };
    popup.adopt(&catalog);
    events.queue_strings(&catalog);
    if let Some(last) = popup.snapshot.clone() {
        let field = Value::Object(popup.field(crate::clock::wall()).map);
        events.queue_snapshot(Value::Object(last), field);
    }
}

fn outcome(verdict: &str, payload: Value) -> [Value; 2] {
    [Value::from(verdict), payload]
}

/// Readiness stays beside the ordered event payload while the C# host reads it.
pub struct Field {
    pub map: Map,
    pub readiness: Readiness,
}

impl Shared {
    fn draw(&mut self, snapshot: &Map, now: f64) -> Value {
        let field = self.field(now);
        self.snapshot = Some(snapshot.clone());
        Value::Object(field.map)
    }

    /// A new catalog: the model's words and the language it speaks.
    pub fn adopt(&mut self, catalog: &Catalog) {
        self.model.strings = catalog.strings.clone();
        catalog.language.clone_into(&mut self.language);
    }

    /// The popup's read: `perform(("read",), control, source=names)`, its outcome applied.
    pub fn read(&mut self, control: &dyn PopupControl, _now: f64) {
        let action = [Value::from("read")];
        let (verdict, payload) = model::perform(&action, control, None, None);
        // perform has already checked each row and the status, including mapping-like inputs.
        if verdict == "ok"
            && let Ok(mut map) = payload.into_object()
            && let Some(Ok(rows)) = map.shift_remove("rows").map(Value::into_array)
            && let Some(Ok(status)) = map.shift_remove("status").map(Value::into_object)
        {
            if self.model.apply_read(rows, status).is_err() {
                self.model.read_failed = true;
            }
        } else {
            self.model.read_failed = true;
        }
        self.model.wants_read = false;
        self.read = true;
    }

    /// The snapshot's `popup` field: `{view, menus: [[id, row_menu]], read, attention}`.
    pub fn field(&mut self, now: f64) -> Field {
        let clock = car_platform::localclock::Crt;
        let ctx = Ctx {
            current: &self.language.clone(),
            clock: &clock,
        };
        let mut view = match self.model.view(&ctx, &Value::Float(now)) {
            Ok(view) => Value::Object(view),
            Err(_) => Value::Null,
        };
        self.deadlines(&mut view, now);
        let mut menus = Vec::new();
        if self.model.read_failed
            && let Value::Object(found) = &mut view
        {
            found.insert(
                "error".into(),
                self.model
                    .strings
                    .get("pending.unavailable")
                    .cloned()
                    .unwrap_or(Value::Null),
            );
            found.insert("toggle_busy".into(), true.into());
            if let Some(Value::Array(tasks)) = found.get_mut("tasks") {
                for task in tasks {
                    if let Value::Object(row) = task {
                        row.insert("busy".into(), true.into());
                    }
                }
            }
        }
        if !self.model.read_failed
            && let Value::Object(found) = &view
            && let Some(Value::Array(tasks)) = found.get("tasks")
        {
            for task in tasks {
                let id = match task {
                    Value::Object(task) => {
                        task.get("interruption_id").cloned().unwrap_or(Value::Null)
                    }
                    _ => Value::Null,
                };
                let menu = self
                    .model
                    .menu_for(&id)
                    .unwrap_or_else(|_| Value::Array(Vec::new()));
                menus.push(Value::Array(vec![id, menu]));
            }
        }
        let mut field = Map::new();
        field.insert("view".into(), view);
        field.insert("menus".into(), Value::Array(menus));
        field.insert("read".into(), Value::Bool(self.read));
        field.insert(
            "attention".into(),
            Value::Bool(self.model.attention().unwrap_or(false)),
        );
        Field {
            map: field,
            readiness: if self.model.read_failed {
                Readiness::ReadFailed
            } else {
                self.model.readiness()
            },
        }
    }

    /// A click: `popup {call, args}` -> `(kind, *args)`, begun (a second of the same is refused, as `begin` refuses
    /// it), done as `perform` does it, its outcome applied and the rows read again where the model wants them.
    /// The answer is `{"ok": <verdict is ok>, "outcome": [verdict, payload]}` (`outcome` null where it was not begun).
    pub fn act(&mut self, control: &dyn PopupControl, call: &str, args: &Value, now: f64) -> Value {
        let result = self.perform_click(control, call, args, now);
        self.acted.finished();
        result
    }

    fn perform_click(
        &mut self,
        control: &dyn PopupControl,
        call: &str,
        args: &Value,
        now: f64,
    ) -> Value {
        let mut answer = Map::new();
        let Some(kind) = kind_of(call) else {
            answer.insert("ok".into(), Value::Bool(false));
            answer.insert("outcome".into(), Value::Null);
            return Value::Object(answer);
        };
        if kind == "read" {
            self.read(control, now);
            answer.insert("ok".into(), Value::Bool(!self.model.read_failed));
            answer.insert("outcome".into(), Value::Null);
            return Value::Object(answer);
        }
        let mut action = vec![Value::from(kind)];
        if let Value::Array(items) = args {
            action.extend(items.iter().cloned());
        }
        if self.model.read_failed || !self.model.begin(&action).unwrap_or(false) {
            answer.insert("ok".into(), Value::Bool(false));
            answer.insert("outcome".into(), Value::Null);
            return Value::Object(answer);
        }
        let (verdict, payload) = model::perform(&action, control, None, None);
        let said = outcome(&verdict, payload);
        let _ = self.model.apply_outcome(&action, &said, now);
        if self.model.wants_read {
            self.read(control, now);
        }
        answer.insert("ok".into(), Value::Bool(verdict == "ok"));
        answer.insert("outcome".into(), Value::Array(said.to_vec()));
        Value::Object(answer)
    }
}

/// car-control's `Control` as a card's buttons call it, with the toast's actor (and as the command line's `activate`
/// hands it to `notifier.activate` for a power-stop URI: `control=Control(app.paths)`).
pub struct CardButtons<'a>(pub &'a Control);

impl car_surface::seam::CardControl for CardButtons<'_> {
    fn cancel_interruption(&self, interruption_id: &str, actor: &str) -> Result<Value, Raised> {
        self.0
            .cancel_interruption(&Value::from(interruption_id), actor)
            .map_err(raised)
    }
    fn stop_power_countdown(&self, nonce: &str, actor: &str) -> Result<Value, Raised> {
        self.0
            .stop_power_once(&Value::from(nonce), actor)
            .map(Value::from)
            .map_err(raised)
    }
}

/// `App._notice_action(uri)`: what a card's button asks, done in process (`notifier.activate`); its one word.
pub fn activate(
    watcher: &crate::api::Watcher,
    control: &Control,
    paths: &car_config::Paths,
    uri: &Value,
) -> String {
    let press = Press {
        log: &|line: &str| watcher.info(line),
        events: watcher.events(),
        open_dashboard: &|home: &std::path::Path, page: &str| {
            crate::dashboard::open_dashboard(home, Some(page), None)
        },
        open_chat: &|home: &std::path::Path, thread: &str| {
            crate::dashboard::open_chat(home, &Value::from(thread))
        },
    };
    activate_with(&press, control, paths, uri)
}

/// What a card's press reaches beyond the control layer: the watcher's log, its events' card inbox, and the openers of
/// the Dashboard and of a conversation's chat (`activate` hands the watcher's own; car-harness `app.notice_action`, seat
/// ui6, hands a test's).
pub struct Press<'a> {
    pub log: &'a dyn Fn(&str),
    pub events: &'a crate::events::Events,
    pub open_dashboard:
        &'a dyn Fn(&std::path::Path, &str) -> Result<bool, crate::dashboard::OpenError>,
    pub open_chat: &'a dyn Fn(&std::path::Path, &str) -> Result<bool, crate::dashboard::OpenError>,
}

/// `activate` with the press's parts given.
pub fn activate_with(
    press: &Press<'_>,
    control: &Control,
    paths: &car_config::Paths,
    uri: &Value,
) -> String {
    let values = control.get_settings().unwrap_or_default();
    let locale = language(&values);
    let clock = crate::notices::local_clock();
    let speech = car_surface::speech::Speech::new(locale, clock.as_ref());
    let home = std::path::PathBuf::from(&paths.home);
    let settings = Value::Object(values);
    let stay = Value::Array(
        car_policy::settings::notice_kinds::chosen(&settings)
            .into_iter()
            .map(Value::from)
            .collect(),
    );
    let open_dashboard = |page: &str| -> Result<Value, Raised> {
        (press.open_dashboard)(&home, page)
            .map(Value::Bool)
            .map_err(|refused| Raised::new(refused.class()))
    };
    let open_chat = |thread: &str| -> Result<Value, Raised> {
        (press.open_chat)(&home, thread)
            .map(Value::Bool)
            .map_err(|refused| Raised::new(refused.class()))
    };
    let open_link = |link: &str| -> Result<Value, Raised> {
        let root = std::env::var("SystemRoot").ok();
        car_surface::codex_link::open_in_codex(
            &Value::from(link),
            root.as_deref(),
            &car_surface::seam::SystemLaunch,
        )
        .map(Value::Bool)
        .map_err(Raised::new)
    };
    let log = |line: &str| -> Result<(), Raised> {
        (press.log)(line);
        Ok(())
    };
    let setting = crate::notices::card_setting(&settings);
    let announce = |notice: car_surface::notifier::Notice| -> Result<(), Raised> {
        let on = press.events.clicks().open_codex();
        let notice = car_surface::notifier::with_open_codex(&notice, on).map_err(Raised::new)?;
        crate::notices::deliver(&notice, Some(press.events.inbox()), &setting)
            .map(|_| ())
            .map_err(|failed| Raised::new(failed.class()))
    };
    let buttons = CardButtons(control);
    let with = car_surface::notifier::Activation {
        control: Some(&buttons),
        open_dashboard: Some(&open_dashboard),
        announce: Some(&announce),
        log: Some(&log),
        open_link: Some(&open_link),
        stay,
        open_chat: Some(&open_chat),
    };
    car_surface::notifier::activate(&speech, uri, &with).unwrap_or_else(|class| class.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_popup_call_has_a_kind_and_nothing_else_does() {
        for call in [
            "list_pending",
            "get_status",
            "set_enabled",
            "set_interruption_recovery",
            "postpone",
            "unpostpone",
            "release_hold",
            "set_thread_tier",
            "set_project_rule",
            "set_once_words",
        ] {
            assert!(kind_of(call).is_some(), "{call}");
        }
        for call in ["cancel_all", "send", "", "dashboard", "read"] {
            assert_eq!(kind_of(call), None, "{call}");
        }
    }

    #[test]
    fn the_catalog_carries_its_locale_and_every_letter_of_it() {
        let english = letters_of("en");
        assert!(english.contains('A') && !english.contains(' '));
        let korean = letters_of("ko");
        assert!(
            korean
                .chars()
                .any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c))
        );
        let found = catalog();
        assert_eq!(found.letters, letters_of(&found.locale));
        assert!(!found.strings.is_empty());
    }

    #[test]
    fn the_catalog_follows_each_saved_interface_language() {
        for language in ["ko", "de", "en"] {
            let settings = Map::from([("interface_language".into(), language.into())]);
            let found = catalog_for(&settings);
            assert_eq!(found.locale, language);
            assert_eq!(found.letters, letters_of(language));
        }
    }

    #[test]
    fn a_field_before_any_read_says_so() {
        let mut shared = Shared::default();
        shared.adopt(&Catalog {
            strings: car_words::l10n::catalog("en")
                .iter()
                .map(|(key, value)| (key.as_str().into(), Value::from(value.as_str())))
                .collect(),
            language: "en".into(),
            locale: "en".into(),
            letters: String::new(),
        });
        let field = shared.field(1_700_000_000.0).map;
        let keys: Vec<&str> = field.keys().filter_map(|key| key.as_str()).collect();
        assert_eq!(keys, ["view", "menus", "read", "attention"]);
        assert_eq!(field.get("read"), Some(&Value::Bool(false)));
    }

    /// A click's control whose `set_enabled` waits as a store write waits on SQLite's busy time (here until the test
    /// lets it go, 3 s at most), and whose reads are counted.
    struct SlowWrite {
        entered: std::sync::mpsc::Sender<()>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
        reads: std::sync::atomic::AtomicUsize,
        rows: Option<Vec<Value>>,
    }

    impl PopupControl for SlowWrite {
        fn list_pending(&self, _source: Option<&Value>) -> Result<Value, Raised> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.rows
                .clone()
                .map(Value::Array)
                .ok_or_else(|| raised(Failure::Other("StoreError".into())))
        }
        fn get_status(&self) -> Result<Value, Raised> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(Value::Object(Map::new()))
        }
        fn set_enabled(&self, _enabled: bool) -> Result<Value, Raised> {
            let _ = self.entered.send(());
            let _ = self
                .release
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .recv_timeout(std::time::Duration::from_secs(3));
            Ok(Value::Object(Map::new()))
        }
        fn set_interruption_recovery(
            &self,
            _: &Value,
            _: &Value,
            _: bool,
        ) -> Result<Value, Raised> {
            unreachable!()
        }
        fn postpone(&self, _: &Value, _: &Value, _: &Value) -> Result<Value, Raised> {
            unreachable!()
        }
        fn unpostpone(&self, _: &Value, _: &Value) -> Result<Value, Raised> {
            unreachable!()
        }
        fn release_hold(&self, _: &Value, _: &Value) -> Result<Value, Raised> {
            unreachable!()
        }
        fn set_thread_tier(&self, _: &Value, _: &Value, _: &Value) -> Result<Value, Raised> {
            unreachable!()
        }
        fn set_project_rule(
            &self,
            _: &Value,
            _: &Value,
            _: bool,
            _: Option<&Value>,
        ) -> Result<Value, Raised> {
            unreachable!()
        }
        fn set_once_words(&self, _: &Value, _: &Value, _: &Value) -> Result<Value, Raised> {
            unreachable!()
        }
    }

    mod readiness;

    /// REVRACE F3: while a click's action waits on a store write holding the popup, the watch loop's turn at it
    /// (`update_tray`) gives up at once and reads nothing; once the click is done, the turn reads, draws and keeps the
    /// tick's snapshot.
    #[test]
    fn the_ticks_turn_at_the_popup_does_not_wait_behind_a_clicks_store_write() {
        let popup = new_popup();
        let (entered, inside) = std::sync::mpsc::channel();
        let (release, held_until) = std::sync::mpsc::channel();
        let click = SlowWrite {
            entered,
            release: Mutex::new(held_until),
            reads: std::sync::atomic::AtomicUsize::new(0),
            rows: Some(Vec::new()),
        };
        let (unused, _) = std::sync::mpsc::channel();
        let tick = SlowWrite {
            entered: unused,
            release: Mutex::new(std::sync::mpsc::channel().1),
            reads: std::sync::atomic::AtomicUsize::new(0),
            rows: Some(Vec::new()),
        };
        let mut snapshot = Map::new();
        snapshot.insert("tick".into(), Value::from(1));
        std::thread::scope(|scope| {
            let acting = scope.spawn(|| {
                held(&popup).act(
                    &click,
                    "set_enabled",
                    &Value::Array(vec![Value::Bool(true)]),
                    1_700_000_000.0,
                )
            });
            inside
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the click reached its store write");
            let mut pending = Some(catalog());
            let events = crate::events::Events::new();
            let asked = std::time::Instant::now();
            refresh_words(&popup, &mut pending, &events);
            assert!(pending.is_some());
            let turn = tray_view(&popup, &tick, &snapshot, 1_700_000_000.0);
            assert!(
                asked.elapsed() < std::time::Duration::from_secs(1),
                "the tick waited behind the click's store write"
            );
            assert!(turn.is_none());
            assert_eq!(tick.reads.load(std::sync::atomic::Ordering::SeqCst), 0);
            let _ = release.send(());
            let said = acting.join().expect("the click");
            refresh_words(&popup, &mut pending, &events);
            assert!(pending.is_none());
            assert!(matches!(&said, Value::Object(map) if map.contains_key("ok")));
        });
        assert!(tray_view(&popup, &tick, &snapshot, 1_700_000_000.0).is_some());
        assert!(tick.reads.load(std::sync::atomic::Ordering::SeqCst) > 0);
        assert_eq!(held(&popup).snapshot.as_ref(), Some(&snapshot));
    }
}
