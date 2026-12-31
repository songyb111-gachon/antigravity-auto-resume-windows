//! One serialized read chain. A later selection coalesces into one more pass.
use crate::{
    arm::{Arm, Confirmation},
    model::*,
};
use car_machine::json::Map;
use car_platform::ui::window::Event;
use car_surface::wire::Reply;
use car_ui::dialog::Outcome;
use car_window::{
    bridge::Answer,
    data::Data,
    display::yes,
    page::{Effect, Key, Message, Page, ResultOf, View},
    prompts,
};
use std::collections::VecDeque;

mod changes;

/// The page's own Find. The editor's has the command's name, and each answer goes to the one that asked.
pub const FIND: Key = "reset.conversations";

pub fn create() -> Box<dyn Page> {
    let mut f = Box::<Features>::default();
    f.remote.private_copy = Some(car_platform::ui::clipboard::put_private);
    f
}
#[derive(Default)]
pub(crate) struct Features {
    pub c: Catalog,
    pub draft: crate::work::Draft,
    pub examples: crate::examples::Examples,
    pub editor: Option<crate::editor::Editor>,
    pub shared: Option<crate::lists::Shared>,
    pub feed: std::rc::Rc<std::cell::Cell<bool>>,
    pub hold: std::rc::Rc<std::cell::Cell<bool>>,
    pub report: crate::report::Report,
    pub hidden: bool,
    pub courier: crate::courier::Courier,
    pub remote: crate::remote::Remote,
    pub analytics: crate::analytics::Analytics,
    pub accounts: crate::accounts::Accounts,
    pub custom: Option<crate::usage::Custom>,
    pub question: Option<(Key, Map)>,
    pub rule_kind: usize,
    pub fields: crate::options::Fields,
    pub note: String,
    pub held: bool,
    pub reveal: bool,
    pub list_top: Option<i32>,
    pub list_anchor: Option<String>,
    pub list_row: Option<usize>,
    pub order: Option<(usize, bool)>,
    pub scroll_top: bool,
    /// Open the notices card was pressed (AdvancedRemote.cs OpenNoticesCard): the column goes to the courier's card once it
    /// has been read.
    pub landing: Landing,
    pub last_y: f32,
    revision: u64,
    reading: Option<Key>,
    owner: String,
    again: bool,
    read_recent: bool,
    queue: VecDeque<(Key, Map)>,
    retry: Option<Arm>,
    need: Option<String>,
    confirm: Option<Confirmation>,
    action: Option<(Key, Map)>,
    /// The ticks an action has stood while the window waits for none.
    untaken: u8,
    /// What the page as it stands says of the snapshot.
    seen: Vec<String>,
    /// The capability whose Find is out. It is no part of the chain: the page goes on reading.
    finding: Option<String>,
    reconnecting: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Landing {
    #[default]
    No,
    /// Until the card is read.
    Asked,
    /// It is read; the page is made with it next.
    Read,
    /// The page stands with it.
    Now,
}
impl Features {
    fn read(&mut self, cmd: Key, args: Map, out: &mut Vec<Effect>) {
        self.reading = Some(cmd);
        out.push(call(cmd, args, false));
    }
    pub fn card_read(&mut self, cmd: Key, args: Map, out: &mut Vec<Effect>) {
        if self.reading.is_none() {
            self.owner = self.c.open.clone();
            self.read(cmd, args, out)
        } else if self.owner == self.c.open {
            self.queue.push_back((cmd, args))
        } else {
            self.again = true
        }
    }
    pub fn find_conversation(&mut self, out: &mut Vec<Effect>) {
        if self.finding.replace(self.c.open.clone()).is_none()
            && let Effect::Call(_, request, work) =
                call("advanced-conversations", Map::new(), false)
        {
            out.push(Effect::Call(FIND, request, work))
        }
    }
    /// The host drops an action that meets another one's. No answer comes for it, so the page lets go of it: at the
    /// second tick, as one asked for in this turn is not with the host yet.
    fn let_go(&mut self, out: &mut Vec<Effect>) {
        self.untaken = if self.action.is_some() {
            self.untaken + 1
        } else {
            0
        };
        if self.untaken > 1 {
            self.untaken = 0;
            self.action = None;
            self.confirm = None;
            self.refresh(out);
            out.push(Effect::Rebuild)
        }
    }
    fn poll_accounts(&mut self, now: f64, out: &mut Vec<Effect>) {
        if !due(now, self.accounts.next, 2.) || self.reading.is_some() {
            return;
        }
        self.accounts.next = now + 2.;
        if self.c.saved().is_some_and(crate::accounts::poll) {
            self.card_read("advanced-accounts", Map::new(), out)
        }
        if self
            .c
            .cards
            .get("advanced-account")
            .is_some_and(crate::account::poll)
        {
            self.card_read("advanced-account", Map::new(), out)
        }
    }
    pub fn refresh(&mut self, out: &mut Vec<Effect>) {
        if self.reading.is_some() {
            self.again = true;
            return;
        }
        self.again = false;
        if self.c.words.is_empty() {
            self.read("advanced-words", self.c.locale_args(None), out)
        } else {
            self.read("advanced-list", Map::new(), out)
        }
    }
    pub fn open(&mut self, id: String, out: &mut Vec<Effect>) {
        if id == self.c.open {
            return;
        }
        self.fields.edits.retain(|key, _| {
            key.starts_with("wrap_custom_")
                || *key == "message.words"
                || key.starts_with("fleet.")
                || matches!(*key, "report.login" | "report.word")
        });
        self.draft.reset_power();
        self.fields.close_list();
        self.c.select(id);
        self.read_recent = true;
        self.remember_view();
        self.list_top = None;
        self.list_anchor = None;
        self.prune_secrets();
        self.scroll_top = true;
        self.landing = Landing::No;
        self.retry = None;
        self.refresh(out);
        out.push(Effect::Rebuild);
    }
    fn next(&mut self, d: &Data, out: &mut Vec<Effect>) {
        if let Some((cmd, args)) = self.queue.pop_front() {
            self.read(cmd, args, out);
        } else if self.again {
            self.refresh(out)
        } else if let Some(arm) = self.retry.take() {
            self.arm(arm, d, out)
        }
    }
    pub fn counts(&mut self, out: &mut Vec<Effect>) {
        if self
            .shared
            .as_ref()
            .is_some_and(|s| s.borrow_mut().counts_changed())
        {
            self.card_read("advanced-resets", Map::new(), out);
            self.card_read("advanced-prompts", Map::new(), out);
        }
    }
    fn more(&mut self) {
        let c = &self.c;
        let Some(m) = c.row() else { return };
        for (k, cmd) in [
            ("rules_editor", "advanced-rules"),
            ("samples", "advanced-samples"),
        ] {
            if yes(m, k) {
                self.queue.push_back((cmd, Map::new()));
            }
        }
        if get(m, "kind") != "action" {
            self.queue.push_back(("advanced-watch-log", c.capability()));
        }
        c.tail(m, &mut self.queue);
        if c.open == "prompt_queue" && standing(m) && std::mem::take(&mut self.read_recent) {
            self.queue.push_back(("advanced-conversations", Map::new()));
        }
    }
    // An entire card may vanish between a read and rebuilding the tree.
    // A bound press which then has no handler still needs a refusal.
    pub fn row_outcome(&self, key: Key, before: usize, out: &mut Vec<Effect>) {
        if before == out.len() && self.c.targets.borrow().contains_key(key) {
            self.tell(self.c.w("refused.choice"), out);
        }
    }
    pub fn tell(&self, body: String, out: &mut Vec<Effect>) {
        if !self.reconnecting {
            out.push(prompts::say(&self.c.locale, "advanced.notice", body, None))
        }
    }
    pub fn arm(&mut self, arm: Arm, d: &Data, out: &mut Vec<Effect>) {
        if self.reading.is_some() {
            self.retry = Some(arm);
            return;
        }
        if self.c.open == arm.id
            && self.c.statement().is_some()
            && self.c.admits(arm.state)
            && let Some(id) = arm
                .needs(&self.c)
                .into_iter()
                .find(|id| !self.c.statements.contains_key(id))
        {
            self.retry = Some(arm);
            self.read("advanced-statement", self.c.locale_args(Some(&id)), out);
            self.need = Some(id);
            return;
        }
        match arm.question(&self.c, d) {
            Ok(q) => {
                out.push(q.ask(&self.c));
                self.confirm = Some(q);
            }
            Err(s) => self.tell(s, out),
        }
    }
    pub fn act(&mut self, key: Key, args: Map, out: &mut Vec<Effect>) {
        if self.action.is_some() {
            return;
        }
        // Book coalesces pending calls by tag. A status read must never
        // take a copy reply or cause the copy request to be discarded.
        self.fields.submitting(key, &args);
        let retained = crate::courier::retained(key, &args);
        let mut request = call(key, args, true);
        let mut tag = key;
        if key == "advanced-api"
            && let Effect::Call(k, _, _) = &mut request
        {
            tag = crate::remote::COPY;
            *k = tag;
        }
        self.untaken = 0;
        self.action = Some((tag, retained));
        out.push(request);
    }
    fn reply(&mut self, cmd: Key, a: Answer, d: &Data, out: &mut Vec<Effect>) {
        if cmd == "schedule.listing" {
            if let Some(s) = &self.shared {
                s.borrow_mut()
                    .adopt("advanced-prompts", &crate::schedule::result(a), d)
            }
            return;
        }
        if cmd == "power-disarm" {
            if matches!(a, Ok(Reply::Ok(_))) {
                self.note = self.c.w("done.reset_cancelled");
            } else {
                prompts::report(&self.c.locale, &a, out);
            }
            self.card_read("advanced-power-tasks", Map::new(), out);
            return;
        }
        if cmd == "advanced-feed-refresh" {
            return;
        }
        if cmd == FIND {
            if self.finding.take().as_ref() == Some(&self.c.open) && !self.hidden {
                let sheet = crate::find::Sheet::find(&self.c, &crate::schedule::result(a));
                out.push(sheet.ask(&self.c, "reset.find"));
                self.draft.find = Some(sheet);
            }
            return;
        }
        let reconnected =
            matches!(&a,Ok(Reply::Refused(r)) if r.error_code.as_str()==Some("reconnecting"));
        if reconnected {
            self.note = d.word(&self.c.locale, "note.reconnecting");
            if !self.reconnecting || self.action.as_ref().is_some_and(|a| a.0 == cmd) {
                out.push(prompts::say(
                    &self.c.locale,
                    "advanced.notice",
                    self.note.clone(),
                    None,
                ));
            }
        }
        self.reconnecting = reconnected;
        let mut r = match a {
            Ok(Reply::Ok(mut m)) => m
                .shift_remove("result")
                .and_then(|v| v.into_object().ok())
                .unwrap_or_default(),
            _ => Map::new(),
        };
        if cmd == "advanced-report-job" {
            return self.report_end(r, out);
        }
        if self.action.as_ref().is_some_and(|a| a.0 == cmd) {
            let (_, args) = self.action.take().unwrap();
            if cmd.starts_with("advanced-report-") {
                self.report_started(cmd, &r, d.now)
            } else if !self.special_done(cmd, &args, &r, out) {
                self.changed(cmd, args, &r, out);
            }
            out.push(Effect::Rebuild);
            return;
        }
        if matches!(
            cmd,
            "advanced-api" | "advanced-courier" | "advanced-remote-pair-state"
        ) {
            r.shift_remove("code");
            // Never retain a private field, even in a malformed status answer.
            r.shift_remove("copy_url");
            r.shift_remove("copy_token");
        }
        if self.reading != Some(cmd) {
            return;
        }
        self.reading = None;
        if let Some(s) = &self.shared {
            s.borrow_mut().adopt(cmd, &r, d)
        }
        if cmd == "advanced-conversations" {
            self.next(d, out);
            return;
        }
        if cmd == "advanced-power-tasks" && car_window::display::object(&r, "armed").is_some() {
            self.draft.reset_power();
            self.draft.ticks.clear()
        }
        let done = yes(&r, "done");
        let mut rebuild = true;
        match cmd {
            "advanced-words" => {
                if done
                    && let Some(words) = r.shift_remove("words").and_then(|v| v.into_object().ok())
                    && !words.is_empty()
                {
                    self.c.words = words;
                    self.refresh(out);
                }
            }
            "advanced-list" => {
                rebuild = self.c.list != r;
                self.c.adopt(r);
                if self.c.open != "power_after_tasks" || !self.c.row().is_some_and(standing) {
                    self.draft.reset_power();
                }
                self.on_listing(out);
                if self
                    .c
                    .rows()
                    .any(|m| get(m, "id") == "status_feed" && get(m, "state") == "armed")
                    && !self.feed.replace(true)
                {
                    out.push(call("advanced-feed-refresh", Map::new(), false))
                }
                if self.c.row().is_some() {
                    self.owner = self.c.open.clone();
                    self.read(
                        "advanced-statement",
                        self.c.locale_args(Some(&self.owner)),
                        out,
                    )
                } else {
                    self.next(d, out)
                }
            }
            "advanced-statement" => {
                if let Some(id) = self.need.take() {
                    self.c.read_statement(&id, r);
                    if !self.c.statements.contains_key(&id) {
                        self.retry = None;
                        self.tell(self.c.w("refused.unread"), out);
                    }
                } else {
                    rebuild = self.c.statements.get(&self.owner) != Some(&r);
                    self.c.read_statement(&self.owner, r);
                    if self.owner == self.c.open {
                        self.more();
                    }
                }
                self.next(d, out)
            }
            _ => {
                rebuild = false;
                if self.owner == self.c.open {
                    if done {
                        rebuild = self.c.cards.get(cmd) != Some(&r);
                        if cmd == "advanced-remote-pair-state" && !yes(&r, "pairing") {
                            self.remote.code = None
                        }
                        if cmd == "advanced-courier"
                            && !car_window::display::object(&r, "telegram")
                                .is_some_and(|t| yes(t, "pairing"))
                        {
                            self.courier.code = None;
                        }
                        self.c.cards.insert(cmd, r);
                    } else {
                        rebuild = self.c.cards.remove(cmd).is_some();
                    }
                    if cmd == "advanced-courier" && self.landing == Landing::Asked {
                        self.landing = Landing::Read;
                        rebuild = true;
                    }
                }
                self.next(d, out)
            }
        }
        if rebuild {
            out.push(Effect::Rebuild)
        }
    }
}
impl Page for Features {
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
        Some(("advanced", self.c.w("nav")))
    }
    fn perform(&mut self, m: Message, v: &mut View<'_>, out: &mut Vec<Effect>) {
        use car_ui::{access::Act, list::providers::Part};
        match m {
            Message::Access(crate::frame::LIST, act) => self.list_access(act, None, v, out),
            Message::Virtual(crate::frame::LIST, act, part) => {
                self.list_access(act, Some(part), v, out)
            }
            Message::Access(k, a @ (Act::Write(_) | Act::ShowText(..) | Act::SelectText(_))) => {
                self.edit_access(k, a, v)
            }
            Message::Access(k, act) if crate::open_list::is(v, k) => {
                self.pick_access(k, act, None, v, out)
            }
            Message::Virtual(k, act, Part::Choice(i)) => self.pick_access(k, act, Some(i), v, out),
            _ => self.receive(m, v.data, out),
        }
    }
    fn hidden(&mut self) {
        self.hidden = true;
        self.fields.leave();
        self.prune_secrets();
    }
    fn render(
        &mut self,
        f: car_ui::render_job::window::Frame<'_>,
        v: &mut View<'_>,
        a: &car_ui::render_job::Answers,
        notes: &mut Vec<String>,
    ) {
        if let Err(e) = self.frame(f, v, a) {
            notes.push(e)
        }
    }
    fn build(&mut self, v: &mut View<'_>) {
        self.hidden = false;
        self.prune_secrets();
        self.attach_view(v);
        self.c.locale = v.locale.into();
        self.c.preference = preference(v.data, v.locale);
        if let Some(feed) = v.plug.shared_flag("feed") {
            self.feed = feed;
        }
        if let Some(hold) = v.plug.shared_flag("report") {
            self.hold = hold;
        }
        if let Some(id) = v.plug.take_target("advanced") {
            self.c.requested = Some(id)
        }
        self.remember_view();
        if self.c.words.is_empty() {
            self.c.words = v.plug.catalog().unwrap_or_default();
        }
        if self
            .shared
            .as_ref()
            .is_some_and(|s| std::mem::take(&mut s.borrow_mut().chat_note))
        {
            self.note = self.c.w("done.chat")
        }
        self.reveal = true;
        if self.landing == Landing::Read {
            self.landing = Landing::Now
        }
        self.fields.reset();
        v.plug.adopt_catalog(v.locale, &self.c.words);
        self.build_frame(v);
        self.fields.reopen(v);
        self.seen = self.seen(v.data);
    }
    fn update(&mut self, v: &mut View<'_>) {
        self.sync_fields(v);
        self.update_frame(v);
        self.fields.place_list(v);
        self.reset_update(v)
    }
    fn input(
        &mut self,
        e: &Event,
        key: Option<Key>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) -> bool {
        self.field_input(e, key, v, out) || self.list_input(e, key, v, out)
    }
    fn dialog(
        &mut self,
        key: Key,
        s: &car_ui::dialog::Session,
        e: Option<&Event>,
        _: &Data,
        _: &mut Vec<Effect>,
    ) {
        if let Some(editor) = &mut self.editor {
            editor.route(key, s, e)
        }
        if key == "examples"
            && let Some(e) = e
        {
            self.examples.route(s, e)
        }
        if key == "reset.find"
            && let Some(f) = &mut self.draft.find
        {
            f.route(s, e)
        }
        if key == "custom"
            && let Some(c) = self.custom.as_mut()
        {
            c.route(s, e)
        }
    }
    fn receive(&mut self, m: Message, d: &Data, out: &mut Vec<Effect>) {
        if let Some(editor) = &mut self.editor
            && matches!(&m,Message::Answered(k,_)|Message::Reply(k,_) if crate::editor::Editor::handles(k))
        {
            match editor.receive(m, &self.c, self.shared.as_ref(), d, out) {
                crate::editor::Finish::Open => {}
                crate::editor::Finish::Closed => self.editor = None,
                crate::editor::Finish::Saved(note) => {
                    self.note = note;
                    self.editor = None;
                    self.refresh(out)
                }
            }
            return;
        }
        if matches!(m, Message::Tick) && !d.busy.waiting() {
            self.let_go(out);
            self.poll_report(d.now, out);
            if self.action.is_none() && self.confirm.is_none() && self.question.is_none() {
                self.hourly(d.now, out);
            }
            self.poll_accounts(d.now, out);
        }
        match m {
            Message::Access(k, a) if !d.busy.waiting() => self.access(k, a, d.now, out),
            Message::Answered("report.save", r) => self.save_report(r, out),
            Message::Answered("analytics.csv", r) => self.save_csv(r, out),
            Message::Answered("fleet.pick", r) => self.picked_folder(r, out),
            Message::Answered("reset.find", r) => self.found(r, out),
            Message::Answered("custom", r) => self.custom_done(r, out),
            Message::Shown | Message::Tick
                if matches!(m, Message::Shown) || self.revision != d.snapshot_revision =>
            {
                self.revision = d.snapshot_revision;
                self.read_recent |= matches!(m, Message::Shown);
                self.counts(out);
                self.refresh(out);
                if self.seen != self.seen(d) {
                    out.push(Effect::Rebuild)
                }
            }
            Message::Reply(cmd, a) => {
                self.reply(cmd, a, d, out);
                self.prune_secrets();
            }
            Message::Press(k)
                if !d.busy.waiting()
                    && self.action.is_none()
                    && self.confirm.is_none()
                    && self.c.allowed(k) =>
            {
                match k {
                    "turn_on" | "watch" => self.arm(
                        Arm::new(
                            &self.c,
                            if k == "turn_on" { "armed" } else { "shadow" },
                            false,
                        ),
                        d,
                        out,
                    ),
                    "turn_off" => self.act("advanced-disarm", self.c.capability(), out),
                    "all_off" => self.act("advanced-disarm-all", Map::new(), out),
                    _ => {}
                }
            }
            Message::Press(k)
                if self.question.is_none()
                    && (crate::keep_on::free(k) || !d.busy.waiting() && self.action.is_none()) =>
            {
                let before = out.len();
                self.rule_action(k, out);
                self.courier_action(k, out);
                self.report_action(k, out);
                self.remote_action(k, out);
                self.fleet_action(k, out);
                self.analytics_action(k, out);
                self.account_action(k, out);
                self.profile_action(k, d.now, out);
                self.save_words(k, out);
                self.work_press(k, d, out);
                self.kept_action(k, d, out);
                self.row_outcome(k, before, out);
            }
            Message::Answered("advanced.confirm", r) => {
                if let Some((cmd, args)) = self.question.take()
                    && matches!(r, ResultOf::Dialog(Outcome::Accept, _))
                    && !d.busy.waiting()
                {
                    self.act(cmd, args, out);
                }
            }
            Message::Answered("arm", result) => {
                if let Some(q) = &self.confirm
                    && self.action.as_ref().is_none_or(|a| a.0 != "advanced-arm")
                {
                    if let ResultOf::Dialog(Outcome::Accept, tick) = result
                        && !d.busy.waiting()
                        && self.action.is_none()
                        && q.arm.id == self.c.open
                        && self.c.admits(q.arm.state)
                    {
                        self.act("advanced-arm", q.accepted(tick), out);
                    } else {
                        self.confirm = None
                    }
                }
            }
            _ => {}
        }
    }
}
