//! What the watcher says to its host (P6-DESIGN 1.5, the event table car-host's `abi.rs` holds): one queue the host
//! pulls with `next_event`. Startup is asynchronous. Only shutdown waits for a host reply.
//!
//! Each event is `{"kind": ..., <its fields in the table's order>}`; `ended` is always the last.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use car_machine::json::{Map, Value};

use car_surface::notice_inbox::Inbox;
use car_surface::notifier::Notice;

use crate::surface::Catalog;

/// Maximum wait for the icon thread to close.
pub const SURFACE_WAIT_SECONDS: f64 = 5.0;

#[derive(Default)]
struct Queue {
    hidden: bool,
    events: VecDeque<Value>,
    /// The host said the icon came up (`tray_started`) or went (`closed`).
    started: Option<bool>,
    attempts: u8,
    closing: bool,
    closed: bool,
    ended: bool,
    /// The host asked this watcher to stop (`car_stop`), whenever it asked: kept, so a stop that comes before the
    /// watcher's stop event exists is not lost (REVRACE F1).
    stop_asked: bool,
}

impl Queue {
    fn tray_can_start(&self) -> bool {
        !self.ended && !self.closing && (!self.closed || self.attempts == 0) && self.attempts < 3
    }
}

/// The queue and the waits, and the card stack's inbox (`App._inbox`): attached while the host's stack is
/// (`cards_attached`), each notice it takes handed over as a `notice` event under an id of its own, kept until the
/// host ends it (`notice_complete`).
#[derive(Default)]
pub struct Events {
    pub(crate) pending: car_surface::notice_inbox::Pending,
    pub(crate) hosted: bool,
    queue: Mutex<Queue>,
    ready: Condvar,
    inbox: Inbox<Notice>,
    posted: Mutex<(i64, BTreeMap<i64, Notice>)>,
    clicks: Arc<crate::plugnotices::Clicks>,
}

fn event<const N: usize>(kind: &str, fields: [(&str, Value); N]) -> Value {
    crate::numbers::COUNTS.event(kind);
    let mut map = Map::new();
    map.insert("kind".into(), Value::from(kind));
    for (name, value) in fields {
        map.insert(name.into(), value);
    }
    Value::Object(map)
}

impl Events {
    pub fn new() -> Events {
        Events::default()
    }
    pub(crate) fn for_host() -> Self {
        Self {
            hosted: true,
            ..Self::default()
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn push(&self, value: Value) {
        let mut queue = self.lock();
        if queue.ended {
            return;
        }
        queue.events.push_back(value);
        self.ready.notify_all();
    }

    /// `car_next_event(timeout)`: the next event, or None once the time ran out.
    pub fn next(&self, timeout: Duration) -> Option<Value> {
        let until = Instant::now() + timeout;
        let mut queue = self.lock();
        loop {
            if let Some(found) = queue.events.pop_front() {
                return Some(found);
            }
            let now = Instant::now();
            if now >= until {
                return None;
            }
            queue = self
                .ready
                .wait_timeout(queue, until - now)
                .map(|(guard, _)| guard)
                .unwrap_or_else(|poisoned| poisoned.into_inner().0);
        }
    }

    /// Queue the surfaces before any snapshot, without waiting for the host. The catalog's
    /// locale and letters go with it, so the first frame is drawn in that language (DECISIONS.md's addendum).
    pub fn start_surfaces(
        &self,
        icon: &str,
        catalog: &Catalog,
        settings: &Value,
        edition: &str,
        demo: &str,
    ) -> bool {
        {
            let mut queue = self.lock();
            if !queue.tray_can_start() {
                return false;
            }
            // An unsolicited close before the first request cannot answer it.
            queue.closed = false;
            queue.attempts += 1;
            queue.started = None;
        }
        self.push(event(
            "surfaces",
            [
                ("icon", Value::from(icon)),
                ("strings", Value::Object(catalog.strings.clone())),
                ("settings", settings.clone()),
                ("edition", Value::from(edition)),
                ("demo", Value::from(demo)),
                ("locale", Value::from(catalog.locale.as_str())),
                ("letters", Value::from(catalog.letters.as_str())),
            ],
        ));
        // Keep the update loop alive even if the host already replied.
        true
    }

    pub(crate) fn tray_can_start(&self) -> bool {
        self.lock().tray_can_start()
    }

    pub(crate) fn tray_requested(&self) -> bool {
        let queue = self.lock();
        !queue.closed && !queue.closing && !queue.ended && queue.started != Some(false)
    }

    fn wait(&self, seconds: f64, done: impl Fn(&Queue) -> bool) -> Option<bool> {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        let mut queue = self.lock();
        loop {
            if done(&queue) {
                return Some(queue.started.unwrap_or(false));
            }
            let now = Instant::now();
            if now >= until {
                return None;
            }
            queue = self
                .ready
                .wait_timeout(queue, until - now)
                .map(|(guard, _)| guard)
                .unwrap_or_else(|poisoned| poisoned.into_inner().0);
        }
    }

    /// The `close` event, and the wait for `closed` (`Tray.stop`'s join).
    pub fn close_surfaces(&self) {
        {
            let mut queue = self.lock();
            if queue.closing || queue.ended || queue.started == Some(false) {
                return;
            }
            queue.closing = true;
            queue.events.push_back(event("close", []));
            self.ready.notify_all();
        }
        let _ = self.wait(SURFACE_WAIT_SECONDS, |queue| queue.closed);
    }

    /// The tray's snapshot and the popup's ready view (`surface::Shared::field`).
    pub fn queue_snapshot(&self, snapshot: Value, popup: Value) {
        self.push(event(
            "snapshot",
            [("snapshot", snapshot), ("popup", popup)],
        ));
    }

    pub fn queue_settings(&self, settings: &Value) {
        let mut queue = self.lock();
        if !queue.ended {
            queue.hidden = matches!(settings,Value::Object(m) if m.get("show_tray")==Some(&Value::Bool(false)));
            queue
                .events
                .push_back(event("settings", [("settings", settings.clone())]));
            self.ready.notify_all();
        }
    }

    /// A new catalog with its locale and letters. The caller sends a snapshot right after it, drawn in those words.
    pub fn queue_strings(&self, catalog: &Catalog) {
        self.push(event(
            "strings",
            [
                ("strings", Value::Object(catalog.strings.clone())),
                ("locale", Value::from(catalog.locale.as_str())),
                ("letters", Value::from(catalog.letters.as_str())),
            ],
        ));
    }

    /// Where a click on a notice goes, as the edition's plug has it (`App._open_codex`, `App._chat`).
    pub fn clicks(&self) -> Arc<crate::plugnotices::Clicks> {
        Arc::clone(&self.clicks)
    }

    /// The card stack's inbox (`App._inbox`), which `notifier.deliver` posts to.
    pub fn inbox(&self) -> &Inbox<Notice> {
        &self.inbox
    }

    /// `cards_attached`: the inbox attached; its wake hands what was posted to the host at once.
    pub fn attach_cards(self: &Arc<Self>) {
        let events = Arc::downgrade(self);
        self.inbox.attach(Arc::new(move || {
            events.upgrade().is_some_and(|events| events.hand_over())
        }));
    }

    /// `cards_detached`: nothing more is accepted; what was posted and not yet handed over comes back, oldest first.
    pub fn detach_cards(&self) -> Vec<Notice> {
        self.inbox.detach()
    }

    // Under the queue lock only completions can change this count, and only downwards.
    fn room(&self) -> usize {
        Inbox::<Notice>::LIMIT.saturating_sub(
            self.posted
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .1
                .len(),
        )
    }

    /// A new id for a notice handed to the host, kept until the host ends it.
    fn posted_id(&self, notice: &Notice) -> i64 {
        let mut posted = self.posted.lock().unwrap_or_else(PoisonError::into_inner);
        posted.0 += 1;
        let id = posted.0;
        posted.1.insert(id, notice.clone());
        id
    }

    /// The stack's `WM_NOTICE`: every notice taken from the inbox, each a `notice` event under a new id. False once
    /// the watcher ended (the notice is then the toast's). The check, the take and the events are one step under the
    /// queue's lock (REVRACE F5): an `end` between them dropped a notice its poster was told the host had.
    fn hand_over(&self) -> bool {
        let mut queue = self.lock();
        if queue.ended || queue.closing || queue.hidden {
            return false;
        }
        let Some(batch) = self.inbox.take_if_fits(self.room()) else {
            return false;
        };
        for notice in batch {
            let id = self.posted_id(&notice);
            queue.events.push_back(event(
                "notice",
                [("notice", crate::notices::card_event(id, &notice))],
            ));
        }
        self.ready.notify_all();
        true
    }

    /// `show_demo`'s `inbox.post(notice)` as the event table carries it (S6.2b4): the made-up card as one `demo`
    /// event under an id of its own, while the host's card stack is attached; False otherwise (nothing is shown). One
    /// step under the queue's lock, as `hand_over` (REVRACE F5).
    pub fn post_demo(&self, notice: &Notice) -> bool {
        let mut queue = self.lock();
        if queue.ended
            || queue.closing
            || queue.hidden
            || self.room() == 0
            || !self.inbox.attached()
        {
            return false;
        }
        let id = self.posted_id(notice);
        queue.events.push_back(event(
            "demo",
            [("notice", crate::notices::card_event(id, notice))],
        ));
        self.ready.notify_all();
        true
    }

    /// The notice the host ends (`notice_complete {id}`), once: None for an id it was never given or already ended.
    pub fn take_posted(&self, id: &Value) -> Option<Notice> {
        let id = match id {
            Value::Int(number) => number.as_i64()?,
            Value::Float(number) if number.fract() == 0.0 => *number as i64,
            _ => return None,
        };
        self.posted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .1
            .remove(&id)
    }

    /// `ended {exit_code}`: always the last event.
    pub fn end(&self, code: i32) {
        self.pending
            .wait(Duration::from_secs_f64(SURFACE_WAIT_SECONDS));
        let mut queue = self.lock();
        if queue.ended {
            return;
        }
        queue.events.push_back(event(
            "ended",
            [("exit_code", Value::from(i64::from(code)))],
        ));
        queue.ended = true;
        self.ready.notify_all();
    }

    /// The host's answers and the card stack's attachment.
    pub fn tray_started(&self, started: bool) {
        let mut queue = self.lock();
        // A delayed acknowledgement cannot reopen a request the host already closed.
        if queue.closed || queue.closing || queue.ended || queue.started == Some(false) {
            return;
        }
        queue.started = Some(started);
        self.ready.notify_all();
    }

    pub fn closed(&self) {
        let mut queue = self.lock();
        if !queue.closing && queue.attempts != 0 && queue.started.is_none() {
            // The host closed a creation request without ever posting tray_started.
            queue.started = Some(false);
        } else {
            queue.closed = true;
        }
        self.ready.notify_all();
    }

    pub fn cards_attached(&self) -> bool {
        !self.lock().hidden && self.inbox.attached()
    }

    pub fn is_ended(&self) -> bool {
        self.lock().ended
    }

    /// `car_stop`: the host's stop, kept for the rest of this process - the launcher's waits end at it and start no
    /// watcher after it, and the watcher signals its own stop event with it once that event is made.
    pub fn ask_stop(&self) {
        self.lock().stop_asked = true;
        self.ready.notify_all();
    }

    /// Whether the host asked this watcher to stop.
    pub fn stop_asked(&self) -> bool {
        self.lock().stop_asked
    }

    /// The launcher's sleep: `seconds`, or less once the host asks a stop. Whether one was asked.
    pub fn sleep_unless_stopped(&self, seconds: f64) -> bool {
        self.wait(seconds.max(0.0), |queue| queue.stop_asked)
            .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_machine::json::NULL;

    #[test]
    fn tray_reload_off_routes_new_cards_to_toast_until_on() {
        let events = Arc::new(Events::new());
        events.attach_cards();
        for enabled in [true, false, false, true] {
            events.queue_settings(&Value::Object(Map::from([(
                "show_tray".into(),
                enabled.into(),
            )])));
            assert_eq!(events.inbox().post(notice(1)), enabled);
            assert_eq!(events.post_demo(&notice(2)), enabled);
        }
    }

    #[test]
    fn closing_and_full_stacks_leave_the_notice_to_the_toast() {
        let events = Arc::new(Events::new());
        events.attach_cards();
        for n in 0..8 {
            assert!(events.inbox().post(notice(n)));
        }
        assert!(!events.inbox().post(notice(8)));
        assert!(!events.post_demo(&notice(8)));
        assert!(events.take_posted(&1.into()).is_some());
        assert!(events.inbox().post(notice(9)));
        assert_eq!(events.posted.lock().unwrap().1.len(), 8);
    }
    #[test]
    fn close_refuses_even_before_detach() {
        let events = Arc::new(Events::new());
        events.attach_cards();
        events.closed();
        events.close_surfaces();
        assert!(!events.inbox().post(notice(1)));
        assert!(!events.post_demo(&notice(2)));
        assert!(events.detach_cards().is_empty());
        events.end(0);
        assert!(events.posted.lock().unwrap().1.is_empty());
    }

    #[test]
    fn closed_before_start_is_a_bounded_refusal() {
        let events = Events::new();
        let request = || events.start_surfaces("", &crate::surface::catalog(), &NULL, "", "");
        for _ in 0..3 {
            assert!(request());
            assert!(events.next(Duration::ZERO).is_some());
            events.closed();
            assert!(!events.tray_requested());
        }
        assert!(!request());
        assert!(events.next(Duration::ZERO).is_none());
    }

    #[test]
    fn a_late_refusal_ends_the_tray_request() {
        let events = Events::new();
        assert!(events.start_surfaces("", &crate::surface::catalog(), &NULL, "", ""));
        events.tray_started(false);
        assert!(!events.tray_requested());
        events.close_surfaces();
        assert!(events.next(Duration::ZERO).is_some());
        assert!(events.next(Duration::ZERO).is_none());
    }

    #[test]
    fn a_late_start_still_gets_a_snapshot_and_close() {
        let events = Events::new();
        let requested = events.start_surfaces("", &crate::surface::catalog(), &NULL, "", "");
        events.tray_started(true);
        assert!(requested);
        events.queue_snapshot(Value::Null, Value::Null);
        events.closed();
        events.close_surfaces();
        for kind in ["surfaces", "snapshot", "close"] {
            let Some(Value::Object(event)) = &events.next(Duration::ZERO) else {
                panic!()
            };
            assert_eq!(event.get("kind"), Some(&kind.into()));
        }
    }

    #[test]
    fn consecutive_countdowns_share_a_card_key() {
        for n in [1, 2] {
            let mut next = notice(n);
            next.kind = crate::afterwork::GRACE.into();
            next.key = Value::Null;
            let Value::Object(card) = &crate::notices::card_event(n, &next) else {
                panic!()
            };
            assert_eq!(card.get("key"), Some(&"power_grace".into()));
        }
    }

    fn notice(n: i64) -> Notice {
        Notice {
            kind: "info".into(),
            status: String::new(),
            title: Value::from("title"),
            line: Value::from(n),
            origin: Value::Null,
            chip: None,
            chip_tone: None,
            actions: Vec::new(),
            content: Vec::new(),
            locale: "en".into(),
            key: Value::from(n),
            click: String::new(),
            stays: false,
        }
    }

    /// REVRACE F5: a notice posted while the watcher ends is either the host's (a `notice` event before `ended`) or the
    /// poster's to toast (`post` false) - never told taken and then dropped. A post and an end raced many times over.
    #[test]
    fn a_notice_handed_over_as_the_watcher_ends_is_never_lost() {
        let mut lost = 0;
        for round in 0..100 {
            let events = Arc::new(Events::new());
            events.attach_cards();
            let start = Arc::new(std::sync::Barrier::new(2));
            let poster = {
                let events = Arc::clone(&events);
                let start = Arc::clone(&start);
                std::thread::spawn(move || {
                    start.wait();
                    events.inbox().post(notice(round))
                })
            };
            start.wait();
            events.end(0);
            let taken = poster.join().expect("the poster");
            let mut kinds = Vec::new();
            while let Some(Value::Object(found)) = &events.next(Duration::ZERO) {
                if let Some(Value::Str(kind)) = found.get("kind") {
                    kinds.push(kind.as_str().unwrap_or_default().to_owned());
                }
            }
            assert_eq!(kinds.last().map(String::as_str), Some("ended"), "{kinds:?}");
            if taken && !kinds.iter().any(|kind| kind == "notice") {
                lost += 1;
            }
        }
        assert_eq!(lost, 0, "notices told taken and never queued");
    }

    /// The made-up card (`post_demo`) as well: shown, or told not shown.
    #[test]
    fn a_demo_posted_as_the_watcher_ends_is_never_lost() {
        let mut lost = 0;
        for round in 0..100 {
            let events = Arc::new(Events::new());
            events.attach_cards();
            let start = Arc::new(std::sync::Barrier::new(2));
            let poster = {
                let events = Arc::clone(&events);
                let start = Arc::clone(&start);
                std::thread::spawn(move || {
                    start.wait();
                    events.post_demo(&notice(round))
                })
            };
            start.wait();
            events.end(0);
            let shown = poster.join().expect("the poster");
            let mut demo = false;
            while let Some(Value::Object(found)) = &events.next(Duration::ZERO) {
                demo |= matches!(found.get("kind"), Some(Value::Str(kind)) if kind.as_str() == Some("demo"));
            }
            if shown && !demo {
                lost += 1;
            }
        }
        assert_eq!(lost, 0, "demos told shown and never queued");
    }
}
