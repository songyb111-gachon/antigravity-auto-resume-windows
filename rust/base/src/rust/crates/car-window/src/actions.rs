//! A click captures the record once. A question owns that request until it is spent.
use crate::{
    bridge::{Answer, Call},
    data::Data,
    display::{Words, conversation, items, number, object, text, yes},
    page::{Ask, Effect, Key, ResultOf, Work},
    prompts,
};
use car_machine::json::{Map, Value};
use car_surface::wire::{Part, Reply};
use car_ui::{
    controls::button::Weight,
    dialog::{self, Dialog, Outcome, Prompt},
    render_job::Json,
};

#[cfg(test)]
mod gaps;
mod notes;
pub(crate) mod order;
#[cfg(test)]
pub(crate) mod questions;
pub(crate) mod table;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod usage;
pub(crate) use notes::usage_check;

pub(crate) const TIERS: [Key; 4] = ["automatic", "objection_window", "ask_first", "notify_only"];
pub(crate) const PRESETS: [Key; 4] = ["30_minutes", "1_hour", "3_hours", "tomorrow_morning"];

pub(crate) fn status(d: &Data) -> Option<&Map> {
    match &d.snapshot.as_ref()?.status {
        Part::Got(s) => Some(s.as_map()),
        _ => None,
    }
}
pub(crate) fn default_tier(d: &Data) -> &str {
    status(d)
        .and_then(|s| object(s, "settings"))
        .and_then(|m| text(m, "default_tier"))
        .filter(|t| TIERS.contains(t))
        .unwrap_or(TIERS[0])
}
pub(crate) fn tier(w: &Words<'_>, t: &str) -> String {
    w.s(&format!("choice.{t}"))
}
pub(crate) fn edition(m: &Map) -> bool {
    text(m, "row_kind").is_some_and(|s| !s.is_empty())
}
pub(crate) fn real(m: &Map) -> bool {
    !yes(m, "demo") && !edition(m) && text(m, "interruption_id").is_some()
}
pub(crate) fn on(m: &Map) -> bool {
    matches!(
        m.get("thread_enabled"),
        None | Some(Value::Null | Value::Bool(true))
    )
}
pub(crate) fn overlay(m: &Map, name: &str) -> bool {
    items(m, "overlays")
        .iter()
        .any(|o| matches!(o,Value::Str(s) if s.as_str()==Some(name)))
}
pub(crate) fn waiting(m: &Map) -> bool {
    matches!(
        text(m, "code"),
        Some(
            "waiting_reset" | "waiting_usage" | "waiting_thread" | "scheduled" | "failed_retryable"
        )
    ) && !yes(m, "cancel_requested")
}
pub(crate) fn retry(m: &Map, now: f64) -> bool {
    waiting(m)
        && (number(m, "reset_at") <= now || text(m, "category") == Some("usage_limit"))
        && !["paused", "thread_disabled", "held"]
            .iter()
            .any(|s| overlay(m, s))
        && number(m, "not_before") <= now
}
pub(crate) fn cancel_word(w: &Words<'_>) -> String {
    w.data
        .lookup(w.locale, "action.cancel_recovery")
        .unwrap_or_else(|| w.s("action.cancel"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Retry,
    Cancel,
    Timeline,
    Thread,
    Switch,
    All,
    Rescan,
    Postpone(Key),
    Unpostpone,
    Release,
    Tier(Option<Key>),
    Project(bool),
    Message,
    Once,
    Remove,
    Reset,
    Clear,
}
use Action::*;
impl Action {
    pub fn offered(self, row: Option<&Map>, any: bool, now: f64) -> bool {
        if matches!(self, All | Rescan | Clear) {
            return any;
        }
        let Some(r) = row.filter(|m| real(m)) else {
            return false;
        };
        let thread = text(r, "thread_id").is_some();
        match self {
            Retry => retry(r, now),
            Cancel => !yes(r, "cancel_requested"),
            Timeline => true,
            Thread | Switch | Message => thread,
            Postpone(_) | Once => thread && waiting(r),
            Unpostpone => thread && waiting(r) && number(r, "postponed_until") > now,
            Release => {
                thread
                    && text(r, "hold").is_some_and(|h| !h.is_empty())
                    && !yes(r, "terminal")
                    && !yes(r, "cancel_requested")
            }
            Tier(_) | Project(_) => thread && !yes(r, "terminal"),
            Remove => thread && yes(r, "once_words"),
            Reset => {
                text(r, "code") == Some("exhausted")
                    && !yes(r, "cancel_requested")
                    && number(r, "budget_resets_left") > 0.
            }
            All | Rescan | Clear => any,
        }
    }
    fn question(self, w: &Words<'_>, r: &Map) -> Option<Effect> {
        let (key, word, careful) = match self {
            Cancel => ("confirm.cancel", cancel_word(w), true),
            Reset => ("confirm.reset", w.s("action.reset_budget"), false),
            Clear => ("confirm.clear", w.s("action.clear_history"), true),
            All => ("confirm.cancel_all", w.s("action.cancel_all"), true),
            Thread if on(r) => ("confirm.thread_off", w.s("action.thread_off"), true),
            Thread | Switch if !on(r) => ("confirm.thread_on", w.s("action.thread_on"), false),
            Rescan => ("confirm.rescan", w.s("action.rescan"), false),
            Release => ("confirm.release", w.s("action.continue"), false),
            Project(true) => ("confirm.project_always", w.s("menu.project_always"), false),
            Tier(t) => {
                let default = default_tier(w.data);
                let rank = |s: &str| TIERS.iter().position(|&k| k == s);
                let next = t.unwrap_or(default);
                if rank(next) >= rank(text(r, "tier").unwrap_or(default)) {
                    return None;
                }
                ("confirm.tier", tier(w, next), false)
            }
            _ => return None,
        };
        let body = w
            .field(key, "tier", &word)
            .replace("{name}", &w.embed(conversation(r)));
        if !careful {
            return Some(prompts::say(w.locale, "question", body, Some(&word)));
        }
        let close = w.s("action.close");
        let cancel = w.s("action.cancel");
        Some(Effect::Ask(
            "question",
            Ask::Dialog(Box::new(move |setter, m, room, skin| {
                Dialog::build(
                    Prompt {
                        title: car_brand::names::NAME,
                        body: &body,
                        close: &close,
                        answer: dialog::Answer::Question {
                            accept: &word,
                            cancel: if word.eq_ignore_ascii_case(&cancel) {
                                &close
                            } else {
                                &cancel
                            },
                            weight: Weight::Primary,
                            start_on_cancel: true,
                        },
                    },
                    setter,
                    m,
                    room.flow,
                    skin,
                )
            })),
        ))
    }
    fn call(self, r: &Map) -> Call {
        let id = Json::from(text(r, "interruption_id"));
        let thread = Json::from(text(r, "thread_id"));
        let both = format!(r#""interruption_id":{id},"thread_id":{thread}"#);
        let (name, fields) = match self {
            Retry | Cancel | Timeline => (
                match self {
                    Retry => "retry-now",
                    Cancel => "cancel",
                    _ => "timeline",
                },
                format!(r#""interruption_id":{id}"#),
            ),
            Thread if on(r) => ("cancel-thread", format!(r#""thread_id":{thread}"#)),
            Thread => (
                "thread-enabled",
                format!(r#""thread_id":{thread},"enabled":true"#),
            ),
            Switch => (
                "interruption-recovery",
                format!(r#"{both},"enabled":{}"#, !on(r)),
            ),
            All => return Call::read("cancel-all"),
            Clear => return Call::read("clear-history"),
            Reset => ("reset-budget", format!(r#""interruption_id":{id}"#)),
            Rescan => return Call::read("rescan"),
            Postpone(p) => ("postpone", format!(r#"{both},"preset":"{p}""#)),
            Unpostpone => ("unpostpone", both),
            Release => ("release-hold", both),
            Tier(t) => (
                "thread-tier",
                format!(
                    r#""thread_id":{thread},"tier":{},"interruption_id":{id}"#,
                    Json::from(t)
                ),
            ),
            Project(always) => ("project-rule", format!(r#"{both},"always":{always}"#)),
            Remove => ("once-words", format!(r#"{both},"text":null"#)),
            Message | Once => unreachable!("tool owns its calls"),
        };
        Call {
            argument: format!("{{{fields}}}"),
            ..Call::read(name)
        }
    }
}
struct Request {
    action: Action,
    row: Map,
}
#[derive(Default)]
pub(crate) struct Actions {
    question: Option<Request>,
    sent: Option<Request>,
    note: Option<notes::Note>,
    pub usage_asked: bool,
    pub timeline: crate::timeline::Timeline,
}
impl Actions {
    pub fn start(
        &mut self,
        action: Action,
        row: Option<&Map>,
        any: bool,
        w: &Words<'_>,
        out: &mut Vec<Effect>,
    ) {
        if self.question.is_some()
            || self.sent.is_some()
            || w.data.busy.waiting()
            || !action.offered(row, any, w.data.now)
        {
            return;
        }
        let row = row.cloned().unwrap_or_default();
        if matches!(action, Once | Message) {
            out.push(Effect::Tool(
                if action == Once {
                    "once_words"
                } else {
                    "message"
                },
                Value::Object(row),
            ));
        } else if let Some(q) = action.question(w, &row) {
            self.question = Some(Request { action, row });
            out.push(q)
        } else {
            self.submit(Request { action, row }, out)
        }
    }
    fn submit(&mut self, r: Request, out: &mut Vec<Effect>) {
        out.push(Effect::Call("record", r.action.call(&r.row), Work::Action));
        self.sent = Some(r);
    }
    pub fn awaiting(&self) -> Option<&str> {
        let r = self.sent.as_ref()?;
        (r.action == Switch).then(|| text(&r.row, "interruption_id"))?
    }
    pub fn receive(&mut self, m: crate::page::Message, w: &Words<'_>, out: &mut Vec<Effect>) {
        match m {
            crate::page::Message::Answered("question", answer) => {
                if let Some(r) = self.question.take()
                    && matches!(answer, ResultOf::Dialog(Outcome::Accept, _))
                    && !w.data.busy.waiting()
                {
                    self.submit(r, out);
                }
            }
            crate::page::Message::Reply("record", a) => {
                if let Some(r) = self.sent.take() {
                    self.finish(r, a, w, out)
                }
            }
            _ => {}
        }
    }
    fn finish(&mut self, r: Request, a: Answer, w: &Words<'_>, out: &mut Vec<Effect>) {
        prompts::report(w.locale, &a, out);
        if let Ok(Reply::Ok(m)) = &a {
            let empty = Map::new();
            let result = object(m, "result").unwrap_or(&empty);
            if r.action == Timeline {
                self.timeline.open(&r.row, result, w, out);
                return;
            }
            if r.action == Reset && object(m, "result").is_some() {
                let body = reset_reply(w, result);
                out.push(prompts::say(w.locale, "restored", body, None));
            }
            self.note_reply(r.action, &r.row, result, w);
        }
        if r.action != Timeline {
            out.push(Effect::AfterChange)
        }
    }
    pub fn note_reply(&mut self, action: Action, row: &Map, result: &Map, w: &Words<'_>) {
        if matches!(action, Retry | Rescan) && text(result, "usage_check") == Some("asked") {
            self.usage_asked = true
        }
        if let Some(note) = notes::Note::new(action, row, result, w) {
            self.note = Some(note)
        }
    }
    pub fn tool_note(&mut self, id: Option<String>, body: String) {
        self.note = Some(notes::Note::tool(id, body));
    }
    pub fn selected(&mut self) {
        if self.note.as_ref().is_some_and(|n| n.id.is_none()) {
            self.note = None
        }
    }
    pub fn note(
        &mut self,
        w: &Words<'_>,
        chosen: Option<&str>,
        rows: &[car_ui::list::Row],
    ) -> String {
        if w.data.snapshot.is_none()
            || self
                .note
                .as_ref()
                .and_then(|n| n.id.as_ref())
                .is_some_and(|id| !rows.iter().any(|r| r.key == *id))
        {
            self.note = None
        }
        self.note
            .as_ref()
            .filter(|n| n.id.is_none() || n.id.as_deref() == chosen)
            .map_or_else(String::new, |n| n.words(w))
    }
}

fn reset_reply(w: &Words<'_>, result: &Map) -> String {
    let mut body = format!("{} {}", w.s("history.reset_done"), w.s("retry.next_poll"));
    if text(result, "note")
        .is_some_and(|s| !s.is_empty() && s != "every safety check still applies")
    {
        body.push_str("\r\n\r\n");
        body.push_str(&w.s("history.reset_thread_off"));
    }
    body
}
