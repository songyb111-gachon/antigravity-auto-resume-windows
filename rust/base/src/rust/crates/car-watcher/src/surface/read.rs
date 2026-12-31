//! Live popup reads and the borrowed reads of one tick share all acting calls.
use super::*;
use car_control::{error::Res, look::Look};
use car_store::Store;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Debug, Default)]
pub(crate) struct Acted(Arc<AtomicU64>);
impl Acted {
    pub(crate) fn count(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }
    pub(crate) fn finished(&self) {
        self.0.fetch_add(1, Ordering::Release);
    }
}

/// car-control's `Control` as the popup calls it: every write with the reference's default actor, `gui`, and the
/// popup's own pending source for `list_pending` and `set_project_rule`.
pub struct ControlPopup<'a, R = Option<Box<dyn Names>>> {
    pub control: &'a Control,
    pub source: R,
}

trait Read {
    fn names(&self) -> Option<&dyn Names>;
    fn pending(&self, control: &Control) -> Res<Vec<Value>>;
    fn status(&self, control: &Control) -> Res<Value>;
}

impl Read for Option<Box<dyn Names>> {
    fn names(&self) -> Option<&dyn Names> {
        self.as_deref()
    }
    fn pending(&self, control: &Control) -> Res<Vec<Value>> {
        control.list_pending(false, self.names())
    }
    fn status(&self, control: &Control) -> Res<Value> {
        control.get_status()
    }
}

/// Borrows the loop's connection for the duration of the popup read only.
struct TickRead<'a> {
    store: &'a Store,
    look: &'a Look,
    names: Option<Box<dyn Names>>,
}
impl Read for TickRead<'_> {
    fn names(&self) -> Option<&dyn Names> {
        self.names.as_deref()
    }
    fn pending(&self, control: &Control) -> Res<Vec<Value>> {
        control.pending_with(self.store, self.look, self.names())
    }
    fn status(&self, control: &Control) -> Res<Value> {
        control.get_status_with(self.store, self.look)
    }
}

impl<R: Read> PopupControl for ControlPopup<'_, R> {
    fn list_pending(&self, _source: Option<&Value>) -> Result<Value, Raised> {
        self.source
            .pending(self.control)
            .map(Value::Array)
            .map_err(raised)
    }
    fn get_status(&self) -> Result<Value, Raised> {
        self.source.status(self.control).map_err(raised)
    }
    fn set_enabled(&self, enabled: bool) -> Result<Value, Raised> {
        self.control.set_enabled(enabled).map_err(raised)
    }
    fn set_interruption_recovery(
        &self,
        interruption_id: &Value,
        thread_id: &Value,
        enabled: bool,
    ) -> Result<Value, Raised> {
        self.control
            .set_interruption_recovery(interruption_id, thread_id, enabled, "gui")
            .map_err(raised)
    }
    fn postpone(
        &self,
        interruption_id: &Value,
        thread_id: &Value,
        preset: &Value,
    ) -> Result<Value, Raised> {
        self.control
            .postpone(
                interruption_id,
                thread_id,
                &car_machine::json::NULL,
                preset,
                &car_machine::json::NULL,
                "gui",
            )
            .map_err(raised)
    }
    fn unpostpone(&self, interruption_id: &Value, thread_id: &Value) -> Result<Value, Raised> {
        self.control
            .unpostpone(interruption_id, thread_id, "gui")
            .map_err(raised)
    }
    fn release_hold(&self, interruption_id: &Value, thread_id: &Value) -> Result<Value, Raised> {
        self.control
            .release_hold(interruption_id, thread_id, "gui")
            .map_err(raised)
    }
    fn set_thread_tier(
        &self,
        thread_id: &Value,
        tier: &Value,
        interruption_id: &Value,
    ) -> Result<Value, Raised> {
        self.control
            .set_thread_tier(thread_id, tier, interruption_id, "gui")
            .map_err(raised)
    }
    fn set_project_rule(
        &self,
        interruption_id: &Value,
        thread_id: &Value,
        always: bool,
        _source: Option<&Value>,
    ) -> Result<Value, Raised> {
        self.control
            .set_project_rule(
                interruption_id,
                thread_id,
                always,
                self.source.names(),
                "gui",
            )
            .map_err(raised)
    }
    fn set_once_words(
        &self,
        interruption_id: &Value,
        thread_id: &Value,
        words: &Value,
    ) -> Result<Value, Raised> {
        self.control
            .set_once_words(interruption_id, thread_id, words)
            .map_err(raised)
    }
}

pub(crate) fn unavailable(popup: &Popup, events: &crate::events::Events, before: u64) {
    let Some(mut shared) = turn(popup) else {
        return;
    };
    if shared.acted.count() != before {
        return;
    }
    shared.read = true;
    shared.model.read_failed = true;
    let snapshot = Map::from([("unavailable".into(), true.into())]);
    let field = shared.draw(&snapshot, crate::clock::wall());
    events.queue_snapshot(Value::Object(snapshot), field);
}

impl Shared {
    /// A click can change the pending set and its earliest deadline as well as the switch.
    pub(crate) fn sync_counts(&self, snapshot: &mut Map) {
        if self.model.read_failed {
            return;
        }
        snapshot.shift_remove("unavailable");
        if let Some(Value::Object(status)) = &self.model.status
            && let Some(on @ Value::Bool(_)) = status.get("enabled")
        {
            snapshot.insert("enabled".into(), on.clone());
        }
        let Some(rows) = &self.model.rows else { return };
        let (mut waiting, mut held, mut unmatched) = (0usize, 0usize, 0usize);
        let mut next = Value::Null;
        for row in rows {
            if !model::is_waiting(row).unwrap_or(false) {
                continue;
            }
            waiting += 1;
            let Value::Object(row) = row else { continue };
            if row.get("hold").is_some_and(|v| !matches!(v, Value::Null)) {
                held += 1;
                continue;
            }
            if model::shown_overlay("app_server_unmatched")
                && row.get("thread_enabled") != Some(&Value::Bool(false))
                && matches!(row.get("overlays"), Some(Value::Array(tags)) if tags.contains(&"app_server_unmatched".into()))
            {
                unmatched += 1;
            }
            if let Some(due) = row.get("eligible_at")
                && car_machine::pyval::truthy(due)
                && (matches!(next, Value::Null)
                    || car_machine::pyval::less(due, &next).unwrap_or(false))
            {
                next = due.clone();
            }
        }
        for (key, count) in [
            ("waiting", waiting),
            ("running", rows.len() - waiting),
            ("held", held),
            ("unmatched", unmatched),
        ] {
            snapshot.insert(key.into(), Value::from(count as i64));
        }
        snapshot.insert("next_at".into(), next);
        recovery_label(
            snapshot,
            rows.iter()
                .filter_map(|row| car_machine::pyval::get(row, "state").ok()),
        );
    }
}

// The historical running count also includes submitting, queued and unconfirmed work.
fn recovery_label<'a>(snapshot: &mut Map, states: impl Iterator<Item = &'a Value>) {
    let mixed = states.into_iter().any(|state| {
        !car_machine::pyval::is(state, "turn_started")
            && !car_machine::pyval::in_set(state, car_machine::vocab_gen::domain_states::WAITING)
                .unwrap_or(false)
    });
    if mixed {
        snapshot.insert("recovering".into(), true.into());
    } else {
        snapshot.shift_remove("recovering");
    }
}

/// The tick's snapshot and the popup's view with it, sent - or nothing, while a click holds the popup.
pub(crate) fn tick_view(
    popup: &Popup,
    live: ControlPopup<'_>,
    (store, look): (&Store, &Look),
    before: u64,
    mut snapshot: Map,
    now: f64,
    events: &crate::events::Events,
) {
    // The click may have finished between the read and try_lock. Decide under the same lock
    // that covers its writes. A busy popup never makes the tick wait.
    let Some(mut shared) = turn(popup) else {
        return;
    };
    if shared.acted.count() != before {
        shared.read(&live, now);
        // What was asked before the click is of before it, the icon's own answers too.
        icon_answers(live.control, &mut snapshot);
        shared.sync_counts(&mut snapshot);
    } else {
        recovery_label(
            &mut snapshot,
            look.pending.iter().map(|row| row.field("state")),
        );
        shared.read(
            &ControlPopup {
                control: live.control,
                source: TickRead {
                    store,
                    look,
                    names: live.source,
                },
            },
            now,
        );
    }
    let field = shared.draw(&snapshot, now);
    // Sent before the popup is let go: a click after this one sends its own behind it, never before.
    events.queue_snapshot(Value::Object(snapshot), field);
}

impl Shared {
    // Only the host needs these. Keep the ordinary popup model and its reference answers unchanged.
    pub(super) fn deadlines(&self, view: &mut Value, now: f64) {
        use car_machine::pyval;
        use car_surface::popup::words::{kept, say};
        let Value::Object(view) = view else { return };
        if matches!(view.get("notice"), Some(Value::Str(_))) {
            view.insert("notice_until".into(), Value::Float(self.model.notice_until));
        }
        let Some(Value::Array(tasks)) = view.get_mut("tasks") else {
            return;
        };
        let keep = kept(&self.model.strings, &self.language);
        let mut next: Option<f64> = None;
        for row in self.model.rows.iter().flatten() {
            if model::is_waiting(row) != Ok(true) {
                continue;
            }
            let Value::Object(fields) = row else { continue };
            let Some(at) = fields
                .get("eligible_at")
                .and_then(|at| pyval::minus(at, &Value::from(0)).ok())
            else {
                continue;
            };
            next = Some(next.map_or(at, |n| n.min(at)));
            // Let task_item select the localized pattern, including RTL isolation and overlay precedence.
            let id = fields.get("interruption_id");
            let task = tasks
                .iter_mut()
                .find(|t| matches!(t, Value::Object(m) if m.get("interruption_id") == id));
            if let Some(Value::Object(task)) = task
                && let Ok(template) =
                    model::task_item(row, &self.model.strings, &Value::Float(now), &|_| {
                        keep("{time}")
                    })
                && let Some(Value::Str(status)) = template.get("status")
                && status.as_str().is_some_and(|s| s.contains("{time}"))
            {
                task.insert("pattern".into(), Value::Str(status.clone()));
                task.insert("due".into(), Value::Float(at));
            }
        }
        if let Some(next) = next {
            view.insert("next_at".into(), Value::Float(next));
            view.insert(
                "zero_text".into(),
                Value::from(say(&self.model.strings, "popup.zero_note", &[])),
            );
        }
    }
}
