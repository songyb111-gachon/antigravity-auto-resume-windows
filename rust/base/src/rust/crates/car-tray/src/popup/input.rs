//! Keep the painted view alive with its targets. A snapshot can arrive
//! between a button press and its release, even before either is dispatched.
use crate::{plan::*, surfaces::Open, wire::*, words::flag};
use car_machine::json::Value;
use car_surface::wire::{NotReady, PopupField, PopupView};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Gate {
    pub visible: bool,
    pub keyboard: bool,
    pub pending: Option<Duration>,
    hidden: Option<Duration>,
    double: Option<Duration>,
    key: Option<Duration>,
    pub count: u64,
}
impl Gate {
    pub fn open(&mut self, why: Open, now: Duration) {
        let recent = |at: Option<Duration>, ms| {
            at.and_then(|t| now.checked_sub(t))
                .is_some_and(|d| d < Duration::from_millis(ms))
        };
        let active = self.visible || self.pending.is_some();
        match why {
            Open::Select { keyboard } => {
                if keyboard && recent(self.key.replace(now), 300) {
                    return;
                }
                if recent(self.double, 600) {
                    if active {
                        return;
                    }
                } else if active {
                    self.hide(now);
                    return;
                } else if recent(self.hidden, 500) {
                    return;
                }
                self.keyboard = keyboard;
            }
            Open::Double => {
                self.double = Some(now);
                if active {
                    return;
                }
                self.keyboard = false
            }
            Open::Show => self.keyboard = false,
        }
        self.pending = Some(now + Duration::from_millis(300));
    }
    pub fn hide(&mut self, now: Duration) {
        self.pending = None;
        if self.visible {
            self.hidden = Some(now)
        }
        self.visible = false;
    }
    pub fn present(&mut self, field: Option<&PopupField>, now: Duration) -> bool {
        let (Some(at), Some(f)) = (self.pending, field) else {
            return false;
        };
        // Even after the first timeout, never invent a view or draw an empty map.
        if f.view.is_none() || (now < at && f.ready() == Err(NotReady::NeverRead)) {
            return false;
        }
        self.pending = None;
        self.visible = true;
        self.count += 1;
        true
    }
}
pub(crate) fn next(order: &[Value], current: Option<&Value>, back: bool) -> Option<Value> {
    let n = order.len();
    if n == 0 {
        return None;
    }
    let index = match current.and_then(|v| order.iter().position(|i| i == v)) {
        Some(i) => {
            if back {
                (i + n - 1) % n
            } else {
                (i + 1) % n
            }
        }
        None => {
            if back {
                n - 1
            } else {
                0
            }
        }
    };
    Some(order[index].clone())
}
#[derive(Default)]
pub(super) struct Press {
    pub down: Option<Value>,
    order: Option<Vec<Value>>,
}
impl Press {
    pub fn at(view: &PopupView, down: Option<Value>) -> Self {
        let order = down.as_ref().and_then(|key| action_for(view, key));
        Self { down, order }
    }
    pub fn release(&mut self, hit: Self) -> Option<Vec<Value>> {
        let pressed = std::mem::take(self);
        pressed
            .order
            .filter(|order| pressed.down == hit.down && hit.order.as_ref() == Some(order))
    }
}
pub(super) fn action_for(view: &PopupView, target: &Value) -> Option<Vec<Value>> {
    match list(target) {
        [k, id] if k == &Value::from("check") => {
            let t = view
                .tasks()?
                .iter()
                .find(|t| get(t, "interruption_id") == id)?;
            if flag(t, "busy") {
                return None;
            }
            Some(vec![
                "recovery".into(),
                id.clone(),
                get(t, "thread_id").clone(),
                (!flag(t, "checked")).into(),
            ])
        }
        [k] if k == &Value::from("toggle") && view.toggle_busy() != Some(true) => {
            Some(vec!["enabled".into(), view.paused()?.into()])
        }
        [k] if k == &Value::from("dashboard") => Some(vec!["dashboard".into()]),
        _ => None,
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Busy {
    Toggle,
    Check(Value),
    Row(Value),
}
pub(super) struct Call {
    pub kind: String,
    pub action: Action,
    pub key: Option<Busy>,
}
pub(super) fn fields(parts: &[Value]) -> Option<Call> {
    use PopupCall::*;
    let (Value::Str(s), args) = parts.split_first()? else {
        return None;
    };
    let kind = s.as_str()?;
    let mut key = None;
    let action = match (kind, args) {
        ("dashboard", []) => Action::Dashboard {
            page: "pending".into(),
            row: Value::Null,
        },
        ("dashboard_row", [Value::Str(dialog), _, _])
            if matches!(dialog.as_str(), Some("message" | "once_words")) =>
        {
            Action::Dashboard {
                page: "pending".into(),
                row: Value::Array(args.to_vec()),
            }
        }
        _ => {
            let call = match kind {
                "enabled" => {
                    key = Some(Busy::Toggle);
                    SetEnabled
                }
                "recovery" => {
                    key = Some(Busy::Check(args.first()?.clone()));
                    SetInterruptionRecovery
                }
                k => {
                    key = Some(Busy::Row(args.first()?.clone()));
                    match k {
                        "postpone" => Postpone,
                        "unpostpone" => Unpostpone,
                        "release" => ReleaseHold,
                        "tier" => SetThreadTier,
                        "project" => SetProjectRule,
                        "unsay" => SetOnceWords,
                        _ => return None,
                    }
                }
            };
            Action::Popup(call, Value::Array(args.to_vec()))
        }
    };
    Some(Call {
        kind: kind.into(),
        action,
        key,
    })
}

#[derive(Default)]
pub(super) struct Model {
    pub field: Option<PopupField>,
    busy: Vec<(Busy, Option<u64>)>,
    revision: u64,
}
fn revision(v: &Value) -> Option<u64> {
    if let Value::Int(n) = get(v, "revision") {
        n.as_i64().and_then(|i| i.try_into().ok())
    } else {
        None
    }
}
impl Model {
    pub fn loading(&mut self, catalog: &Value) {
        let word = |k| Value::from(text(catalog, k));
        let view = object([
            ("title", word("tray.title")),
            ("state_text", word("status.loading")),
            ("toggle_busy", true.into()),
            ("toggle_text", word("status.loading")),
            ("dashboard_text", word("popup.open_dashboard")),
        ]);
        self.field = PopupField::read(object([
            ("read", false.into()),
            ("view", view),
            ("menus", Value::Array(vec![])),
            ("attention", false.into()),
        ]));
    }
    pub fn display_snapshot(&mut self, v: &Value) -> bool {
        if !self.snapshot(v) {
            return false;
        }
        // A completed, failed read withdraws the last status. Never turn
        // an unanswered request into an empty popup.
        if let Some(field) = self.field.as_mut()
            && field.read
            && field.view.is_none()
        {
            field.view = PopupView::read(Value::Object(Default::default()));
            field.menus.clear();
        }
        true
    }
    pub fn snapshot(&mut self, v: &Value) -> bool {
        let Some(field) = PopupField::read(v.clone()) else {
            return false;
        };
        if let Some(n) = revision(v) {
            if n < self.revision {
                return false;
            }
            self.revision = n;
        }
        self.busy
            .retain(|(_, answered)| answered.is_none_or(|n| n > self.revision));
        self.field = Some(field);
        true
    }
    pub fn begin(&mut self, parts: &[Value]) -> Option<Call> {
        let call = fields(parts)?;
        if let Some(key) = &call.key {
            if self.busy.iter().any(|(k, _)| k == key) {
                return None;
            }
            self.busy.push((key.clone(), None))
        }
        Some(call)
    }
    pub fn finish(&mut self, key: Option<Busy>, kind: &str, reply: &Value) -> Option<String> {
        if let Some(k) = key
            && let Some((_, answered)) = self.busy.iter_mut().find(|(b, _)| *b == k)
        {
            *answered = Some(revision(reply).unwrap_or(0));
            self.busy
                .retain(|(_, r)| r.is_none_or(|n| n == 0 || n > self.revision));
        }
        if flag(reply, "ok") {
            None
        } else {
            let e = get(reply, "error");
            let reason = if e == &Value::Null {
                "RuntimeError".into()
            } else {
                car_machine::pytext::py_str(e)
            };
            Some(format!("tray popup {kind} failed ({reason})"))
        }
    }
    pub fn overlay(&self, day: Option<&str>, aside: Option<&str>) -> Option<PopupView> {
        self.overlay_at(day, aside, crate::icon::now())
    }
    pub fn overlay_at(
        &self,
        day: Option<&str>,
        aside: Option<&str>,
        now: f64,
    ) -> Option<PopupView> {
        let field = self.field.as_ref()?;
        let source = field.view.as_ref()?;
        let mut vm = Value::Object(source.as_map().clone());
        advance(&mut vm, now);
        if let Some(day) = day {
            set(&mut vm, "scene", day)
        }
        if let Some(aside) = aside {
            set(&mut vm, "state_text", aside)
        }
        for (key, _) in &self.busy {
            match key {
                Busy::Toggle => set(&mut vm, "toggle_busy", true),
                Busy::Check(id) => {
                    if let Value::Object(m) = &mut vm
                        && let Some(Value::Array(tasks)) = m.get_mut("tasks")
                    {
                        for t in tasks {
                            if get(t, "interruption_id") == id {
                                set(t, "busy", true)
                            }
                        }
                    }
                }
                Busy::Row(_) => {}
            }
        }
        PopupView::read(vm)
    }
}
#[derive(Default)]
pub(super) struct Aside {
    animated: bool,
    presses: car_brand::days::PressRun,
    start: Option<u64>,
}
impl Aside {
    pub fn press(&mut self, ms: u64, held: bool) {
        if self.presses.press(car_brand::data::Num::I(ms as i64)) {
            self.animated = !held;
            self.start = Some(ms + if held { 0 } else { 850 })
        }
    }
    pub fn shown(&self, ms: u64) -> bool {
        self.start
            .is_some_and(|start| (start..start + 4150).contains(&ms))
    }
    pub fn sweep(&self, ms: u64) -> Option<u64> {
        let start = self.start?;
        (self.animated && ms < start + 1050).then(|| ms + 850 - start)
    }
}

fn advance(vm: &mut Value, now: f64) {
    let left = |due: f64| car_words::words::countdown(&Value::Float((due - now).max(0.))).ok();
    let Value::Object(view) = vm else { return };
    if view
        .get("notice_until")
        .and_then(number)
        .is_some_and(|until| now >= until)
    {
        view.insert("notice".into(), Value::Null);
    }
    if let Some(time) = view.get("next_at").and_then(number).and_then(left)
        && let Some(Value::Array(counts)) = view.get_mut("counts")
        && let Some(Value::Array(pair)) = counts.get_mut(2)
        && let Some(value) = pair.get_mut(1)
    {
        *value = time.into();
    }
    let mut zero = false;
    if let Some(Value::Array(tasks)) = view.get_mut("tasks") {
        for task in tasks {
            if let Some(due) = number(get(task, "due"))
                && let Some(time) = left(due)
            {
                let status = text(task, "pattern").replace("{time}", &time);
                set(task, "status", status);
                set(task, "at_zero", now >= due);
                zero |= now >= due;
            }
        }
    }
    if let Some(note) = view.get("zero_text").cloned() {
        view.insert("zero_note".into(), if zero { note } else { Value::Null });
    }
}
