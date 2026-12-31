use crate::{
    keep_on::affirm,
    lists::{self, Shared, State},
    model::*,
    slot::{MESSAGE, SLOT},
};
use car_machine::json::{Map, Value};
use car_surface::wire::{Part, Reply};
use car_ui::{controls::button::Weight, dialog::Outcome, list::List, tree::Label};
use car_window::{
    bridge::Answer,
    data::Data,
    display::{number, object, yes},
    page::{Effect, Key, Message, Page, ResultOf, View},
    prompts,
};
use std::collections::VecDeque;

pub fn result(reply: Answer) -> Map {
    if let Ok(Reply::Ok(mut m)) = reply
        && let Some(r) = m.shift_remove("result").and_then(|v| v.into_object().ok())
    {
        r
    } else {
        Map::new()
    }
}
impl Catalog {
    pub fn schedule_error(&self, r: &Map) -> String {
        match get(r, "refusal") {
            "stale_generation" | "unknown_rule" => self.w("refused.choice"),
            s @ ("occasion_invalid" | "resets_full" | "message_refused" | "already_scheduled"
            | "being_sent" | "conversation_off" | "not_on" | "prompt_refused"
            | "queue_full" | "dependency_unknown" | "image_refused" | "images_unavailable"
            | "keep_count_invalid") => self.w(&format!("refused.{s}")),
            _ => self.refusal(r),
        }
    }
}
const BUTTONS: [(Key, Key); 5] = [
    ("schedule.edit", "queue.edit"),
    ("schedule.go", "queue.go_on"),
    ("schedule.cancel", "resets.cancel"),
    ("schedule.add", "scheduled.add"),
    ("message.follow", "follow.button"),
];
#[derive(Default)]
pub struct Bar {
    editor: Option<crate::editor::Editor>,
    follow: Option<crate::find::Sheet>,
    following: Option<String>,
    pending: bool,
    pub shared: Shared,
    revision: Option<u64>,
    badge: Map,
    selection: String,
    /// The message's or rule's buttons the slot was last shared among.
    kind: Option<Vec<Key>>,
    note: Option<(String, String)>,
    reads: VecDeque<Key>,
    reading: Option<Key>,
    clear: Option<(Map, bool)>,
}
impl Bar {
    pub fn new(pending: bool) -> Self {
        Self {
            pending,
            ..Default::default()
        }
    }
    fn chosen<'a>(&self, s: &'a State) -> Option<&'a Map> {
        (if self.pending { &s.pending } else { &s.history })
            .iter()
            .find(|m| get(m, "row_key") == self.selection)
    }
    fn button(&self, s: &State, k: Key) -> (bool, bool) {
        let queue = s.standing("prompt_queue");
        if k == "schedule.add" {
            return (queue, !s.prompts.is_empty());
        }
        let Some(row) = self.chosen(s) else {
            return (false, false);
        };
        let Some(m) = object(row, "row_source") else {
            return (false, false);
        };
        let kind = get(row, "row_kind");
        let state = get(m, "state");
        let message = kind == "message";
        match k {
            "schedule.edit" => (message, crate::editor::editable(m) && !s.prompts.is_empty()),
            "schedule.go" => (message || kind == "rule", state == "held"),
            "schedule.cancel" => (
                message || kind == "rule",
                !yes(m, "being_sent") && get(m, "reason") != "withdraw_refused",
            ),
            "message.follow" => (
                queue && kind == "message_done" && get(m, "reason") == "delivered",
                true,
            ),
            _ => (false, false),
        }
    }
    fn queue(&mut self, cmd: Key) {
        if !self.reads.contains(&cmd) {
            self.reads.push_back(cmd)
        }
    }
    fn next(&mut self, out: &mut Vec<Effect>) {
        if self.reading.is_none()
            && let Some(cmd) = self.reads.pop_front()
        {
            let args = if cmd == "advanced-words" {
                self.shared.borrow().c.locale_args(None)
            } else {
                Map::new()
            };
            self.reading = Some(cmd);
            out.push(call(cmd, args, false))
        }
    }
    fn refresh(&mut self, d: &Data, shown: bool, out: &mut Vec<Effect>) {
        let shared = self.shared.clone();
        let mut s = shared.borrow_mut();
        if self.revision != Some(d.snapshot_revision) || shown {
            self.revision = Some(d.snapshot_revision);
            s.snapshot(d.snapshot.as_ref());
            s.rebuild(d);
            if s.c.words.is_empty() {
                self.queue("advanced-words")
            }
            if s.c.list.is_empty() || self.badge != s.status {
                self.badge.clone_from(&s.status);
                self.queue("advanced-list")
            }
            if s.counts_changed() {
                self.queue("advanced-resets")
            } else if s.standing("prompt_queue") && s.prompts.is_empty() {
                self.queue("advanced-prompts")
            }
            if shown && self.pending && s.standing("prompt_queue") {
                self.queue("advanced-conversations")
            }
        }
        if !self.pending && std::mem::take(&mut s.clear) && !d.busy.waiting() {
            self.ask_clear(&s, d, out)
        }
        let open = s.opening.take();
        drop(s);
        // The double click chose it. The page is not laid out again before this.
        if let Some(key) = open {
            self.selection = key;
            if !self.pending {
                self.press("message.follow", out)
            } else if !d.busy.waiting() {
                self.press("schedule.edit", out)
            }
        }
        self.next(out)
    }
    fn ask_clear(&mut self, s: &State, d: &Data, out: &mut Vec<Effect>) {
        let ids: Vec<Value> = s.completed().map(Value::from).collect();
        if ids.is_empty() || s.c.list.is_empty() {
            return;
        }
        let n = match d.snapshot.as_ref().map(|s| &s.history) {
            Some(Part::Got(rows)) => rows
                .iter()
                .map(|r| r.record().to_row())
                .filter(|m| {
                    !yes(m, "demo") && get(m, "row_kind").is_empty() && number(m, "outcome_at") > 0.
                })
                .count(),
            _ => 0,
        };
        let body =
            s.c.fill(
                if n > 0 {
                    "confirm.clear_both"
                } else {
                    "confirm.clear"
                },
                "n",
                ids.len(),
            )
            .replace("{recoveries}", &s.c.embed(n));
        let generation = if crate::joined::numeric(&s.prompts, "generation") {
            int(&s.prompts, "generation").into()
        } else {
            s.c.generation()
        };
        self.clear = Some((
            fields([("prompts", Value::Array(ids)), ("generation", generation)]),
            n > 0,
        ));
        out.push(prompts::careful(
            &s.c.locale,
            "schedule.clear",
            body,
            affirm(&d.word(&s.c.locale, "action.clear_history")),
        ))
    }
    fn clear_messages(&mut self, out: &mut Vec<Effect>) {
        if let Some((args, _)) = self.clear.take() {
            out.push(call("advanced-prompts-clear-done", args, true))
        }
    }
    fn press(&mut self, k: Key, out: &mut Vec<Effect>) {
        if self.editor.is_some() {
            return;
        }
        let s = self.shared.borrow();
        if BUTTONS.iter().any(|&(key, _)| key == k)
            && k != "schedule.add"
            && !self.selection.is_empty()
            && self.chosen(&s).is_none()
        {
            let word = if self.selection.starts_with("prompt ") {
                "refused.prompt_moved"
            } else {
                "refused.choice"
            };
            out.push(prompts::say(
                &s.c.locale,
                "advanced.notice",
                s.c.w(word),
                None,
            ));
            return;
        }
        if self.button(&s, k) != (true, true) || s.c.list.is_empty() {
            return;
        }
        if matches!(k, "schedule.add" | "schedule.edit") {
            if s.composing() {
                return;
            }
            let edit = if k == "schedule.edit" {
                self.chosen(&s).and_then(|r| object(r, "row_source"))
            } else {
                None
            };
            self.editor =
                crate::editor::Editor::open(&s.c, &s.prompts, s.schedule_choices(), edit, out);
            s.track(&self.editor);
            return;
        }
        let Some(row) = self.chosen(&s) else { return };
        let Some(m) = object(row, "row_source") else {
            return;
        };
        if k == "message.follow" && self.following.is_none() {
            self.following = Some(s.name(get(m, "thread_id")));
            out.push(call(
                "advanced-prompt-follow",
                fields([("prompt", int(m, "prompt_id").into())]),
                false,
            ));
            return;
        }
        let (cmd, key) = match (get(row, "row_kind"), k) {
            ("message", "schedule.go") => ("advanced-prompt-go-on", "prompt"),
            ("message", "schedule.cancel") => ("advanced-prompt-cancel", "prompt"),
            ("rule", "schedule.go") => ("advanced-reset-go-on", "rule"),
            ("rule", "schedule.cancel") => ("advanced-reset-cancel", "rule"),
            _ => return,
        };
        out.push(call(
            cmd,
            fields([
                (key, int(m, &format!("{key}_id")).into()),
                ("generation", s.c.generation()),
            ]),
            true,
        ))
    }
    fn reply(&mut self, k: Key, a: Answer, d: &Data, out: &mut Vec<Effect>) {
        // The composer that asked for it has been closed.
        if crate::editor::Editor::handles(k) {
            return;
        }
        if k == "clear-history" {
            prompts::report(&self.shared.borrow().c.locale, &a, out);
            out.push(Effect::AfterChange);
            self.clear_messages(out);
            return;
        }
        let r = result(a);
        if k == "advanced-prompt-follow" {
            if let Some(name) = self.following.take() {
                let s = self.shared.borrow();
                let sheet = s.c.follow(d, &r, &name);
                out.push(sheet.ask(&s.c, "follow"));
                self.follow = Some(sheet);
            }
            return;
        }
        let done = yes(&r, "done");
        let shared = self.shared.clone();
        let mut s = shared.borrow_mut();
        if self.reading == Some(k) {
            self.reading = None;
            if k == "advanced-words" {
                if done && let Some(words) = object(&r, "words") {
                    s.c.words = words.clone()
                }
            } else {
                let active = s.standing("prompt_queue");
                s.adopt(k, &r, d);
                if self.pending && k == "advanced-list" && !active && s.standing("prompt_queue") {
                    self.queue("advanced-conversations")
                }
            }
            if k == "advanced-resets"
                || (k == "advanced-list"
                    && s.standing("prompt_queue")
                    && s.prompts.is_empty()
                    && !self.reads.contains(&"advanced-resets"))
            {
                self.queue("advanced-prompts")
            }
        } else {
            if k == "advanced-prompts-clear-done" {
                if done {
                    let skipped = int(&r, "skipped");
                    let note =
                        s.c.fill(
                            if skipped > 0 {
                                "done.cleared_kept"
                            } else {
                                "done.cleared"
                            },
                            "deleted",
                            int(&r, "deleted"),
                        )
                        .replace("{skipped}", &s.c.embed(skipped));
                    self.note = Some((self.selection.clone(), note));
                    s.adopt(k, &r, d)
                } else {
                    self.queue("advanced-prompts")
                }
            } else {
                if done {
                    let note = s.c.w(match k {
                        "advanced-reset-go-on" => "done.go_on",
                        "advanced-prompt-go-on" => "done.prompt_added",
                        "advanced-prompt-cancel" if get(&r, "cancelled") == "withdraw_refused" => {
                            "queue.state.refused"
                        }
                        _ => "done.reset_cancelled",
                    });
                    self.note = Some((self.selection.clone(), note));
                }
                self.queue("advanced-list");
                self.queue(if k.starts_with("advanced-reset") {
                    "advanced-resets"
                } else {
                    "advanced-prompts"
                });
            }
            if !done {
                out.push(prompts::say(
                    &s.c.locale,
                    "advanced.notice",
                    s.c.schedule_error(&r),
                    None,
                ))
            }
        }
        drop(s);
        self.next(out);
        out.push(Effect::Rebuild)
    }
}
impl Page for Bar {
    fn draft_write(&self, tag: Key) -> bool {
        crate::editor::SAVE.contains(&tag)
    }
    fn settle(&mut self, key: Key, composing: bool) -> Option<bool> {
        if key != "compose" {
            return None;
        }
        self.editor.as_mut()?.settle(composing)
    }
    fn dirty(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(crate::editor::Editor::dirty)
    }
    fn draft_tab(&self) -> Option<(Key, String)> {
        let (name, tab) = if self.pending {
            ("pending", "nav.pending")
        } else {
            ("history", "nav.history")
        };
        Some((
            name,
            car_window::hero::word(&self.shared.borrow().c.locale, tab),
        ))
    }
    fn build(&mut self, v: &mut View<'_>) {
        if let Some(s) = lists::shared(v) {
            self.shared = s
        }
        self.kind = None;
        let mut s = self.shared.borrow_mut();
        s.c.locale = v.locale.into();
        if s.c.words.is_empty() {
            s.c.words = v.plug.catalog().unwrap_or_default()
        }
        let words = s.c.words.clone();
        drop(s);
        v.plug.adopt_catalog(v.locale, &words);
        let s = self.shared.borrow();
        if s.c.words.is_empty() {
            return;
        }
        for (k, key) in BUTTONS {
            if self.pending != (k == "message.follow") {
                let slot = v.nodes.id(SLOT).filter(|_| MESSAGE.contains(&k));
                let id = v.button(slot.unwrap_or(v.host), k, &s.c.w(key), Weight::Plain);
                v.tree.show(id, false);
            }
        }
    }
    fn take_selection(&mut self, v: &View<'_>) -> Option<Message> {
        if !self.pending {
            return None;
        }
        let mut s = self.shared.borrow_mut();
        let key = s.saved.as_ref()?;
        let list = v.tree.get::<List>(v.nodes.id("records")?)?;
        if list.rows().iter().any(|r| r.key == *key) {
            Some(Message::Virtual(
                "records",
                car_ui::access::Act::Choose,
                car_ui::list::providers::Part::Row(s.saved.take()?),
            ))
        } else {
            None
        }
    }
    fn update(&mut self, v: &mut View<'_>) {
        self.selection = v
            .nodes
            .id("records")
            .and_then(|id| v.tree.get::<List>(id))
            .and_then(List::selected)
            .map(|r| r.key.clone())
            .unwrap_or_default();
        let s = self.shared.borrow();
        let mut kind = vec![];
        for (k, _) in BUTTONS {
            let Some(id) = v.nodes.id(k) else { continue };
            let (shown, enabled) = self.button(&s, k);
            v.tree.show(id, shown);
            v.enable(id, shown && enabled && !s.c.list.is_empty());
            v.nodes.stops.retain(|&i| i != id);
            if k == "schedule.add" {
                v.tree.show(v.host, shown)
            }
            if shown && MESSAGE.contains(&k) {
                // In the slot before Cancel all, which the Tab key follows.
                let list = v.nodes.id("records");
                let after = v.nodes.stops.iter().position(|&i| Some(i) == list);
                let at = after.map_or(0, |i| i + 1) + kind.len();
                v.nodes.stops.insert(at, id);
                kind.push(k)
            } else if shown {
                v.nodes.stops.push(id)
            }
        }
        if let Some(slot) = v.nodes.id(SLOT)
            && self.kind.as_ref() != Some(&kind)
        {
            crate::slot::spread(v, slot, &kind);
            self.kind = Some(kind)
        }
        if !self.pending
            && s.completed().next().is_some()
            && let Some(id) = v.nodes.id("history.clear")
        {
            v.enable(id, !s.c.list.is_empty())
        }
        if self
            .note
            .as_ref()
            .is_some_and(|(key, _)| key != &self.selection)
        {
            self.note = None
        }
        let note = self
            .chosen(&s)
            .filter(|m| get(m, "row_kind") == "steer")
            .map(|m| get(m, "row_said"))
            .or_else(|| self.note.as_ref().map(|p| p.1.as_str()));
        if let Some(note) = note
            && let Some(id) = v.nodes.id(if self.pending {
                "pending.note"
            } else {
                "history.note"
            })
        {
            v.tree.show(id, true);
            v.tree.change::<Label>(id, |l| l.set_text(note));
        }
    }
    fn dialog(
        &mut self,
        k: Key,
        s: &car_ui::dialog::Session,
        e: Option<&car_platform::ui::window::Event>,
        _: &Data,
        _: &mut Vec<Effect>,
    ) {
        if let Some(editor) = &mut self.editor {
            editor.route(k, s, e)
        }
        if k == "follow"
            && let Some(f) = &mut self.follow
        {
            f.route(s, e)
        }
    }
    fn receive(&mut self, m: Message, d: &Data, out: &mut Vec<Effect>) {
        if let Some(editor) = &mut self.editor
            && matches!(&m,Message::Answered(k,_)|Message::Reply(k,_) if crate::editor::Editor::handles(k))
        {
            let words = {
                let shared = self.shared.borrow();
                let c = &shared.c;
                Catalog {
                    words: c.words.clone(),
                    locale: c.locale.clone(),
                    list: c.list.clone(),
                    ..Default::default()
                }
            };
            match editor.receive(m, &words, Some(&self.shared), d, out) {
                crate::editor::Finish::Open => {}
                crate::editor::Finish::Closed => self.editor = None,
                crate::editor::Finish::Saved(note) => {
                    self.editor = None;
                    self.note = Some((self.selection.clone(), note));
                    self.queue("advanced-list");
                    self.queue("advanced-prompts");
                    self.next(out);
                    out.push(Effect::Rebuild)
                }
            }
            return;
        }
        match m {
            Message::Shown | Message::Tick => self.refresh(d, matches!(m, Message::Shown), out),
            Message::Press(k) if !d.busy.waiting() => self.press(k, out),
            Message::Answered("follow", _) => self.follow = None,
            Message::Answered("schedule.clear", r) => {
                if !d.busy.waiting() && matches!(r, ResultOf::Dialog(Outcome::Accept, _)) {
                    if self.clear.as_ref().is_some_and(|p| p.1) {
                        let mut e = call("clear-history", Map::new(), true);
                        if let Effect::Call(_, c, _) = &mut e {
                            c.argument.clear()
                        }
                        out.push(e)
                    } else {
                        self.clear_messages(out)
                    }
                } else {
                    self.clear = None
                }
            }
            Message::Reply(k, a) => self.reply(k, a, d, out),
            _ => {}
        }
    }
}

#[test]
fn regression_joined_rows_refuse_a_missing_selection() {
    use car_ui::tree::{Label, Widget};
    let mut bar = Bar::new(true);
    bar.shared.borrow_mut().c.words = crate::tests::english();
    for (row, word) in [
        ("prompt 2", "refused.prompt_moved"),
        ("rule 1", "refused.choice"),
    ] {
        bar.selection = row.into();
        let mut out = vec![];
        bar.press("schedule.cancel", &mut out);
        assert!(matches!(
            out.as_slice(),
            [Effect::Ask("advanced.notice", _)]
        ));
        let q = crate::work_tests::build_dialog(out.pop().unwrap());
        assert_eq!(
            q.tree.get::<Label>(q.body).unwrap().name(),
            bar.shared.borrow().c.w(word)
        );
    }
}

#[test]
fn a_cancel_that_took_nothing_back_does_not_say_cancelled() {
    for (how, word) in [
        ("cancelled", "done.reset_cancelled"),
        ("withdraw_refused", "queue.state.refused"),
    ] {
        let mut bar = Bar::new(true);
        bar.shared.borrow_mut().c.words = crate::tests::english();
        bar.selection = "prompt 1".into();
        let said = fields([("done", true.into()), ("cancelled", how.into())]);
        let answer = Ok(Reply::Ok(fields([("result", said.into())])));
        bar.reply(
            "advanced-prompt-cancel",
            answer,
            &Data::default(),
            &mut vec![],
        );
        let word = bar.shared.borrow().c.w(word);
        assert!(!word.is_empty());
        assert_eq!(bar.note, Some(("prompt 1".into(), word)));
    }
}
