//! The window owns this view and draft. The shared portion is only a
//! translated status key. Never associate a late read with a different thread.
use crate::{
    keep_on::affirm,
    lists::{Shared, State},
    model::*,
    page::Features,
    schedule::result,
    work::Choices,
};
use car_machine::json::Map;
use car_ui::{dialog::Outcome, light, tree::NodeId};
use car_window::{
    bridge::Mode,
    data::Data,
    display::{object, text, yes},
    hero::Hero,
    page::{Effect, Key, Message, ResultOf},
    prompts,
};
pub const READ: Key = "advanced-chat-read";
pub const SEND: Key = "advanced-chat-send";
pub const CANCEL: Key = "advanced-chat-cancel";
pub const CLICKS: [Key; 3] = ["page", "chat", "codex"];
pub fn armed(c: &Catalog) -> bool {
    c.rows()
        .any(|m| get(m, "id") == "codex_chat" && get(m, "state") == "armed")
}
pub fn hero(state: &State, h: &mut Hero) {
    if !matches!(h.light, light::State::Idle | light::State::Attention)
        && armed(&state.c)
        && let Some(k) = state.saying
    {
        let title = state.c.w(k);
        if !title.is_empty() {
            h.headline = title;
            h.light = light::State::Checking
        }
    }
}
pub fn saying(view: &Map) -> Option<Key> {
    let full = object(view, "limit").is_some_and(|l| yes(l, "full"));
    let mut flying = false;
    for m in maps(view, "messages") {
        match get(m, "state") {
            "waiting" if !full => return Some("chat.sending"),
            "in_flight" => flying = true,
            _ => {}
        }
    }
    flying.then_some("chat.sent")
}
pub fn ongoing(view: &Map) -> bool {
    maps(view, "turns").any(|t| get(t, "status") == "inProgress")
        || maps(view, "messages").any(|m| matches!(get(m, "state"), "waiting" | "in_flight"))
}
fn waiting_id(view: &Map) -> Option<&car_machine::json::Value> {
    maps(view, "messages")
        .find(|m| get(m, "state") == "waiting")?
        .get("chat_id")
}
pub fn waiting(view: &Map) -> bool {
    waiting_id(view).is_some()
}
pub fn notice(d: &Data) -> &str {
    d.dashboard_status()
        .and_then(|s| object(s.as_map(), "settings"))
        .and_then(|m| text(m, "notice_click"))
        .unwrap_or("page")
}
#[derive(Default)]
pub struct Chat {
    pub warm: Features,
    pub shared: Shared,
    pub thread: Option<String>,
    pub view: Option<Map>,
    pub offered: Choices,
    pub down: Option<NodeId>,
    pub asked: Option<String>,
    pub reading: Option<String>,
    pub next: f64,
    pub approved: Option<Map>,
    pub pending: Option<Key>,
    revision: u64,
    /// What the page as it stands says of the snapshot.
    pub seen: Vec<String>,
    /// The last read of the conversation got no answer.
    missed: bool,
    /// What was sent or cancelled was accepted and its conversation not shown yet: read once more, on another page too.
    pub(crate) owed: bool,
}
impl Chat {
    pub fn update_saying(&self) {
        let mut s = self.shared.borrow_mut();
        s.saying = if self.thread.is_some() && armed(&self.warm.c) {
            self.view.as_ref().and_then(saying)
        } else {
            None
        };
    }
    pub fn ready(&self) -> bool {
        armed(&self.warm.c)
            && self.pending.is_none()
            && self.thread.is_some()
            && self.view.is_some()
            && !self.warm.fields.value("chat.words").trim().is_empty()
    }
    fn read(&mut self, out: &mut Vec<Effect>) {
        if self.reading.is_none()
            && armed(&self.warm.c)
            && let Some(id) = self.thread.clone()
        {
            self.reading = Some(id.clone());
            out.push(call(READ, fields([("thread_id", id.into())]), false));
        }
    }
    pub fn select(&mut self, id: String, out: &mut Vec<Effect>) {
        if self.thread.as_ref() == Some(&id) || self.pending.is_some() {
            return;
        }
        self.approved = None;
        self.view = None;
        self.thread = Some(id);
        self.missed = false;
        self.update_saying();
        self.read(out);
        out.push(Effect::Rebuild)
    }
    pub fn pick(&mut self, k: Key, i: usize, d: &Data, out: &mut Vec<Effect>) {
        if d.busy.waiting() || !armed(&self.warm.c) {
            return;
        }
        match k {
            "chat.conversation" => {
                if let Some((id, _)) = self.offered.get(i) {
                    self.select(id.clone(), out)
                }
            }
            "chat.click" => {
                if let Some(&choice) = CLICKS.get(i)
                    && notice(d) != choice
                {
                    let mut e = call("update", fields([("notice_click", choice.into())]), true);
                    if let Effect::Call(_, c, _) = &mut e {
                        c.mode = Mode::Normal
                    }
                    out.push(e)
                }
            }
            _ => {}
        }
    }
    fn begin(&mut self, d: &Data, out: &mut Vec<Effect>) {
        self.revision = d.snapshot_revision;
        self.warm.refresh(out);
        if armed(&self.warm.c) {
            if let Some(id) = self.asked.take() {
                self.select(id, out)
            }
            self.read(out)
        }
    }
    fn listing(&mut self, d: &Data, out: &mut Vec<Effect>) {
        if armed(&self.warm.c) {
            if let Some(id) = self.asked.take() {
                self.select(id, out)
            }
            if self.missed && self.view.is_none() {
                self.read(out)
            }
        } else {
            self.approved = None;
            if !self.warm.c.list.is_empty() {
                self.view = None;
                self.missed = false;
                if d.page == "chat" {
                    out.push(Effect::Show("advanced"))
                }
            }
        }
        self.update_saying()
    }
    fn tick(&mut self, d: &Data, out: &mut Vec<Effect>) {
        if self.revision != d.snapshot_revision {
            self.revision = d.snapshot_revision;
            if self.seen != crate::seen::chat(&self.shared.borrow().names, d) {
                out.push(Effect::Rebuild)
            }
            if d.page == "chat" {
                self.warm.refresh(out)
            }
        }
        if !d.busy.waiting()
            && due(d.now, self.next, 2.)
            && (self.owed
                || self.missed && d.page == "chat"
                || self
                    .view
                    .as_ref()
                    .is_some_and(|m| ongoing(m) && (d.page == "chat" || saying(m).is_some())))
        {
            self.next = d.now + 2.;
            self.read(out)
        }
    }
    fn confirm(&mut self, out: &mut Vec<Effect>) {
        if !self.ready() || self.approved.is_some() {
            return;
        }
        let c = &self.warm.c;
        let args = fields([
            ("thread_id", self.thread.clone().unwrap().into()),
            ("words", self.warm.fields.value("chat.words").into()),
            ("generation", c.generation()),
        ]);
        self.approved = Some(args);
        out.push(prompts::careful(
            &c.locale,
            "chat.confirm",
            c.w("confirm.chat"),
            affirm(&c.w("chat.send")),
        ))
    }
    pub fn handle(&mut self, msg: Message, d: &Data, out: &mut Vec<Effect>) {
        match msg {
            Message::Shown => self.begin(d, out),
            Message::Tick => self.tick(d, out),
            Message::Press("chat.send") if !d.busy.waiting() => self.confirm(out),
            Message::Answered("chat.confirm", answer) => {
                if let Some(args) = self.approved.take()
                    && matches!(answer, ResultOf::Dialog(Outcome::Accept, _))
                    && !d.busy.waiting()
                    && self.ready()
                    && text(&args, "thread_id") == self.thread.as_deref()
                    && get(&args, "words") == self.warm.fields.value("chat.words")
                    && args["generation"] == self.warm.c.generation()
                {
                    self.warm.fields.submitting(SEND, &args);
                    self.pending = Some(SEND);
                    out.push(call(SEND, args, true))
                }
            }
            Message::Press("chat.cancel")
                if !d.busy.waiting()
                    && self.pending.is_none()
                    && armed(&self.warm.c)
                    && self.view.as_ref().is_some_and(waiting) =>
            {
                if let Some(id) = &self.thread
                    && let Some(chat_id) = self.view.as_ref().and_then(waiting_id)
                {
                    self.pending = Some(CANCEL);
                    out.push(call(
                        CANCEL,
                        fields([
                            ("thread_id", id.clone().into()),
                            ("chat_id", chat_id.clone()),
                            ("generation", self.warm.c.generation()),
                        ]),
                        true,
                    ))
                }
            }
            Message::Reply(READ, a) => {
                let Some(previous) = self.reading.take() else {
                    return;
                };
                if self.thread.as_ref() != Some(&previous) {
                    return self.read(out);
                }
                // Off, it is nobody's. While the features cannot be read it is kept, as what is on the page is.
                if !armed(&self.warm.c) && !self.warm.c.list.is_empty() {
                    return;
                }
                let r = result(a);
                self.owed = false;
                self.missed = r.is_empty() || get(&r, "refusal") == "state_unavailable";
                if !self.missed || self.view.is_none() {
                    let next = yes(&r, "done").then_some(r);
                    if next != self.view {
                        self.view = next;
                        out.push(Effect::Rebuild)
                    }
                }
                self.next = d.now + 2.;
                self.update_saying()
            }
            Message::Reply(cmd @ (SEND | CANCEL), a) if self.pending == Some(cmd) => {
                self.pending = None;
                let r = result(a);
                if yes(&r, "done") {
                    if cmd == SEND {
                        self.warm.fields.clear_submitted("chat.words");
                        self.shared.borrow_mut().chat_note = true;
                    }
                    self.missed = !r.contains_key("words_limit");
                    if !self.missed {
                        self.view = Some(r);
                    } else {
                        self.owed = true;
                        self.read(out);
                    }
                    self.next = d.now + 2.;
                } else {
                    let c = &self.warm.c;
                    self.warm.tell(
                        if get(&r, "refusal") == "not_on" {
                            c.w("refused.not_on")
                        } else {
                            c.refusal(&r)
                        },
                        out,
                    )
                }
                self.update_saying();
                self.warm.refresh(out);
                out.push(Effect::Rebuild)
            }
            Message::Reply("update", _) => out.push(Effect::Refresh),
            Message::Reply(k, a) => {
                use car_window::page::Page;
                self.warm.receive(Message::Reply(k, a), d, out);
                if k == "advanced-list" {
                    self.listing(d, out)
                }
            }
            _ => {}
        }
    }
}
