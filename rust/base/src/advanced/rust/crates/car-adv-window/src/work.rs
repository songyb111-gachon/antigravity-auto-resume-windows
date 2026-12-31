//! Selections stay keyed by bridge value across card rebuilds.
use crate::{
    dropdown,
    frame::*,
    keep_on::button,
    model::*,
    options::{named, row},
    page::Features,
};
use car_machine::json::Map;
use car_ui::{theme::Token, tree::NodeId};
use car_window::{
    display::{object, yes},
    page::{Effect, Key, View},
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};
pub type Choices = Vec<(String, String)>;
#[derive(Default)]
pub struct Draft {
    values: RefCell<HashMap<Key, (String, String)>>,
    choices: RefCell<HashMap<Key, Choices>>,
    pub ticks: HashSet<String>,
    pub failed: bool,
    pub interrupted: bool,
    pub find: Option<crate::find::Sheet>,
}
impl Draft {
    pub fn reset_power(&mut self) {
        self.failed = false;
        self.interrupted = false;
    }
    pub fn select(&mut self, k: Key, value: (String, String)) {
        self.values.get_mut().insert(k, value);
    }
    pub fn pick(&mut self, k: Key, i: usize) {
        if let Some(value) = self
            .choices
            .get_mut()
            .get(k)
            .and_then(|a| a.get(i))
            .cloned()
        {
            self.select(k, value)
        }
    }
    pub fn get(&self, k: Key) -> String {
        self.values
            .borrow()
            .get(k)
            .map(|p| p.0.clone())
            .unwrap_or_default()
    }
    pub fn label(&self, k: Key) -> String {
        self.values
            .borrow()
            .get(k)
            .map(|p| p.1.clone())
            .unwrap_or_default()
    }
    pub fn combo(
        &self,
        v: &mut View<'_>,
        p: NodeId,
        k: Key,
        title: String,
        opts: Choices,
        width: f32,
    ) {
        let mut chosen = self.get(k);
        if k == "powertasks.grace" && chosen.is_empty() {
            chosen = "5".into();
        }
        // PickDraft selects the first offered choice if there is no draft.
        let selected = opts
            .iter()
            .find(|p| p.0 == chosen)
            .or_else(|| opts.first())
            .cloned()
            .unwrap_or_default();
        self.values.borrow_mut().insert(k, selected.clone());
        self.choices.borrow_mut().insert(k, opts.clone());
        let r = row(v, p, &title);
        let (id, _) = dropdown::add(
            v.tree,
            r,
            v.measure,
            v.locale,
            dropdown::Pick {
                title,
                live: !opts.is_empty(),
                options: opts,
                selected: &selected.0,
                width: Some(width),
            },
        );
        named(v, k, id);
    }
}
impl Features {
    pub fn conversation_choices(&self) -> Choices {
        self.shared
            .as_ref()
            .map(|s| s.borrow().names.clone())
            .unwrap_or_default()
    }
    pub fn name_for(&self, m: &Map) -> String {
        let id = get(m, "thread_id");
        self.shared
            .as_ref()
            .map_or_else(|| id.chars().take(8).collect(), |s| s.borrow().name(id))
    }
    pub fn special_cards(&self, v: &mut View<'_>, p: NodeId, m: &Map) {
        if !standing(m) {
            return;
        }
        let c = &self.c;
        match c.open.as_str() {
            "prompt_queue" if c.cards.contains_key("advanced-prompts") => {
                let panel = card(v, p, c.w("queue.title"));
                line(
                    v,
                    panel,
                    c.fill("queue.moved", "pending", v.word("nav.pending")),
                    Token::Secondary,
                );
                button(v, panel, "queue.add", &c.w("scheduled.add"), true)
            }
            "keep_going" => self.keep_card(v, p),
            "reset_credit" | "reset_message" => self.reset_card(v, p),
            _ => {}
        }
    }
    fn keep_card(&self, v: &mut View<'_>, p: NodeId) {
        let c = &self.c;
        let Some(m) = c.cards.get("advanced-keep-going") else {
            return;
        };
        let panel = card(v, p, c.w("keep.title"));
        let rows: Vec<_> = maps(m, "rows")
            .filter(|r| get(r, "state") == "on")
            .collect();
        if rows.is_empty() {
            line(v, panel, c.w("keep.none"), Token::Secondary)
        }
        let ids = rows.iter().map(|r| get(r, "thread_id").to_owned());
        let seats = c.seats("keep.stop.", ids);
        for (r, i) in rows.into_iter().zip(seats) {
            let s = c
                .fill("keep.line", "conversation", self.name_for(r))
                .replace("{used}", &c.embed(int(r, "used")))
                .replace("{allowed}", &c.embed(int(r, "allowed")));
            line(v, panel, s.clone(), Token::Ink);
            {
                let k = c.bind(slot("keep.stop.", i), get(r, "thread_id"));
                crate::keep_on::row_button(v, panel, k, &c.w("keep.stop"), true, &s)
            }
        }
        self.draft.combo(
            v,
            panel,
            "keep.conversation",
            c.w("resets.field.conversation"),
            self.conversation_choices(),
            260.,
        );
        if self.draft.get("keep.conversation").is_empty() {
            line(v, panel, c.w("resets.no_conversation"), Token::Secondary)
        }
        self.draft.combo(
            v,
            panel,
            "keep.count",
            c.w("keep.count"),
            (1..=10).map(|n| (n.to_string(), n.to_string())).collect(),
            120.,
        );
        if yes(m, "count_capped") {
            let n = object(m, "limits").map_or(0, |a| int(a, "unmeasured"));
            line(
                v,
                panel,
                c.fill(
                    if yes(m, "count_failed") {
                        "keep.capped_failed"
                    } else {
                        "keep.capped"
                    },
                    "n",
                    n,
                ),
                Token::Secondary,
            )
        }
        button(
            v,
            panel,
            "keep.add",
            &c.w("keep.button"),
            !self.draft.get("keep.conversation").is_empty(),
        )
    }
    pub fn special_action(&mut self, k: Key, out: &mut Vec<Effect>) {
        if self.c.row().is_none_or(|r| !standing(r)) {
            return;
        }
        let c = &self.c;
        match c.open.as_str() {
            "keep_going" if c.cards.contains_key("advanced-keep-going") => {
                if k == "keep.add" {
                    let thread = self.draft.get("keep.conversation");
                    let Ok(count @ 1..=10) = self.draft.get("keep.count").parse::<i32>() else {
                        return;
                    };
                    if thread.is_empty() {
                        return;
                    }
                    let q = c
                        .fill(
                            "confirm.keep_going",
                            "conversation",
                            self.draft.label("keep.conversation"),
                        )
                        .replace("{n}", &c.embed(count));
                    self.ask(
                        "advanced-keep-going-set",
                        fields([
                            ("thread_id", thread.into()),
                            ("count", count.into()),
                            ("generation", c.generation()),
                        ]),
                        q,
                        c.w("keep.button"),
                        out,
                    )
                } else if let Some(id) = c.target(k).filter(|_| k.starts_with("keep.stop.")) {
                    let Some(r) = maps(&c.cards["advanced-keep-going"], "rows")
                        .filter(|m| get(m, "state") == "on")
                        .find(|m| get(m, "thread_id") == id)
                    else {
                        return self.tell(c.w("refused.choice"), out);
                    };
                    if get(r, "thread_id").is_empty() {
                        return;
                    }
                    self.act(
                        "advanced-keep-going-stop",
                        fields([
                            ("thread_id", get(r, "thread_id").into()),
                            ("generation", c.generation()),
                        ]),
                        out,
                    )
                }
            }
            "reset_credit" | "reset_message" => self.reset_action(k, out),
            "power_after_tasks" => self.power_action(k, out),
            _ => {}
        }
    }
    pub fn special_done(&mut self, cmd: Key, args: &Map, r: &Map, out: &mut Vec<Effect>) -> bool {
        let key = match cmd {
            "advanced-keep-going-set" => "done.keep_going",
            "advanced-reset-add" => "done.reset_added",
            "advanced-credit-now" => "done.credit_now",
            "advanced-reset-go-on" => "done.go_on",
            "advanced-power-tasks-arm" => "done.power_after_tasks",
            "advanced-reset-cancel" | "advanced-keep-going-stop" => "done.reset_cancelled",
            _ => return false,
        };
        if yes(r, "done") {
            self.note = self.c.w(key);
            if cmd == "advanced-power-tasks-arm" {
                self.draft.reset_power();
                self.draft.ticks.clear();
            }
            if cmd == "advanced-reset-add" && args.contains_key("words") {
                self.fields.clear_submitted("message.words");
            }
        } else {
            let msg = match get(r, "refusal") {
                "no_turn_running" => self.c.w("refused.power_no_turn"),
                "power_refused" => self.c.w("refused.power_refused"),
                _ => self.c.schedule_error(r),
            };
            self.tell(msg, out)
        }
        if cmd == "advanced-power-tasks-arm" {
            self.card_read("advanced-power-tasks", Map::new(), out)
        } else {
            self.refresh(out)
        }
        true
    }
}

impl Catalog {
    pub fn tail(&self, m: &Map, queue: &mut std::collections::VecDeque<(Key, Map)>) {
        let key = self.open.as_str();
        let mut push = |cmd| queue.push_back((cmd, Map::new()));
        match key {
            "usage_wrap_up" => queue.push_back(("advanced-wordings", self.capability())),
            "telegram_remote" if standing(m) => push("advanced-remote-pair-state"),
            "local_api" if standing(m) => push("advanced-api"),
            crate::account::AUTO | crate::account::ACCOUNT => {
                push("advanced-accounts");
                if key == crate::account::ACCOUNT && standing(m) {
                    push("advanced-account")
                }
            }
            "fleet_view" => push("advanced-fleet"),
            "power_after_tasks" if standing(m) => push("advanced-power-tasks"),
            "usage_analytics" => push("advanced-analytics"),
            "push_notices" => push("advanced-courier"),
            "prompt_queue" => push("advanced-prompts"),
            "keep_going" => push("advanced-keep-going"),
            "reset_message" | "reset_credit" => {
                push("advanced-resets");
                push("advanced-prompts")
            }
            _ => {}
        }
    }
}
impl Features {
    pub fn work_press(&mut self, k: Key, d: &car_window::data::Data, out: &mut Vec<Effect>) {
        if k == "queue.add"
            && self.editor.is_none()
            && !self.shared.as_ref().is_some_and(|s| s.borrow().composing())
            && self.c.open == "prompt_queue"
            && self.c.row().is_some_and(standing)
            && let Some(m) = self.c.cards.get("advanced-prompts")
        {
            let choices = self
                .shared
                .as_ref()
                .map(|s| s.borrow().schedule_choices())
                .unwrap_or_default();
            self.editor = crate::editor::Editor::open(&self.c, m, choices, None, out);
            if let Some(s) = &self.shared {
                s.borrow().track(&self.editor);
            }
        }
        if k == "examples"
            && self.c.statement().is_some()
            && let Some(effect) = self.examples.ask(&self.c, d)
        {
            out.push(effect)
        }
        if k == "chat.open" && self.c.open == "codex_chat" && crate::chat::armed(&self.c) {
            out.push(Effect::Show("chat"))
        }
        self.special_action(k, out);
        self.stop_run(k, d, out);
    }
    pub fn on_listing(&self, out: &mut Vec<Effect>) {
        let Some(shared) = &self.shared else { return };
        let mut s = shared.borrow_mut();
        s.c.open.clone_from(&self.c.open);
        if s.standing("prompt_queue")
            && s.prompts.is_empty()
            && !matches!(
                self.c.open.as_str(),
                "prompt_queue" | "reset_credit" | "reset_message"
            )
            && let Effect::Call(_, call, work) = call("advanced-prompts", Map::new(), false)
        {
            out.push(Effect::Call("schedule.listing", call, work))
        }
    }
}
