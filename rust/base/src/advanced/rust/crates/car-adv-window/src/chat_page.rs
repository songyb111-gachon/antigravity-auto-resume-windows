//! Chat has a page of its own. Reads replace the transcript, never the draft.
use crate::{
    chat::*,
    dropdown,
    frame::*,
    input,
    keep_on::button,
    lists,
    model::*,
    options::{named, row},
};
use car_machine::json::{self, Map, Value};
use car_platform::ui::window::Event;
use car_ui::{
    controls::Input,
    edit::Kind as Edit,
    layout::{Edges, Kind, Style},
    list::providers::Part,
    render_job::{Answers, Json, window::Frame},
    theme::Token,
    tree::NodeId,
};
use car_window::{
    data::Data,
    display::{object, yes},
    page::{Effect, Key, Message, Page, View},
    pages::PageSpec,
};
pub const PAGE: PageSpec = PageSpec {
    name: "chat",
    tab: "page.chat.nav",
    create: || Box::<Chat>::default(),
};
impl Catalog {
    pub fn transcript(&self, r: &Map) -> Vec<(String, Token)> {
        let mut lines = vec![];
        for turn in maps(r, "turns") {
            for m in maps(turn, "messages") {
                let who = self.w(if get(m, "from") == "you" {
                    "chat.you"
                } else {
                    "chat.codex"
                });
                lines.push((format!("{who}: {}", get(m, "words")), Token::Ink))
            }
            if let Some(counts) = object(turn, "counts") {
                let (commands, files) = (int(counts, "commands"), int(counts, "files"));
                if commands > 0 || files > 0 {
                    lines.push((
                        self.fill("chat.counts", "commands", commands)
                            .replace("{files}", &self.embed(files)),
                        Token::Secondary,
                    ))
                }
            }
            if get(turn, "status") == "inProgress" {
                lines.push((self.w("chat.in_progress"), Token::Secondary))
            }
        }
        let full = object(r, "limit").is_some_and(|m| yes(m, "full"));
        for m in maps(r, "messages") {
            let key = match get(m, "state") {
                "waiting" if full => "chat.limit",
                "waiting" => "chat.sending",
                "in_flight" => "chat.sent",
                _ if get(m, "reason") == "not_taken" => "chat.not_taken",
                _ => continue,
            };
            lines.push((self.w(key), Token::Ink))
        }
        lines
    }
}
fn combo(
    v: &mut View<'_>,
    panel: NodeId,
    k: Key,
    title: String,
    options: crate::work::Choices,
    selected: Option<&str>,
) {
    let pair = row(v, panel, &title);
    let (id, _) = dropdown::add(
        v.tree,
        pair,
        v.measure,
        v.locale,
        dropdown::Pick {
            title,
            live: !options.is_empty(),
            options,
            selected: selected.unwrap_or(""),
            width: Some(260.),
        },
    );
    if selected.is_none()
        && let Some(f) = v.tree.get::<dropdown::Field>(id)
    {
        f.combo.borrow_mut().select(None)
    }
    named(v, k, id)
}
impl Chat {
    fn controls(&mut self, v: &mut View<'_>, click: &str) {
        let c = &self.warm.c;
        v.tree.set_style(v.host, column(0.));
        let scroll = group(
            v,
            v.host,
            Style::of(Kind::Page).grow(1).pad(Edges::all(16.)),
        );
        v.nodes.scroll = Some(scroll);
        let stack = group(v, scroll, column(14.));
        if c.words.is_empty() {
            return;
        }
        let panel = card(v, stack, c.w("chat.title"));
        if !armed(c) {
            line(
                v,
                panel,
                c.w(if c.list.is_empty() {
                    "unavailable"
                } else {
                    "refused.not_on"
                }),
                Token::Secondary,
            );
            return;
        }
        self.offered = self.shared.borrow().names.clone();
        if let Some(id) = &self.thread
            && !self.offered.iter().any(|p| &p.0 == id)
        {
            self.offered
                .push((id.clone(), id.chars().take(8).collect()))
        }
        combo(
            v,
            panel,
            "chat.conversation",
            c.w("resets.field.conversation"),
            self.offered.clone(),
            self.thread.as_deref(),
        );
        if self.offered.is_empty() {
            line(v, panel, c.w("resets.no_conversation"), Token::Secondary)
        }
        if self.thread.is_none() {
            line(v, panel, c.w("chat.none"), Token::Secondary)
        } else if let Some(r) = &self.view {
            for (text, token) in c.transcript(r) {
                line(v, panel, text, token)
            }
            let words = c.w("chat.words");
            caption(v, panel, words.clone());
            let e = self.warm.fields.field(
                "chat.words",
                &words,
                Edit::Multi,
                int(r, "words_limit").max(1) as usize,
                "",
            );
            let id = put(v, panel, Style::default().least(0., 72.), e);
            named(v, "chat.words", id);
            button(v, panel, "chat.send", &c.w("chat.send"), true);
            if waiting(r) {
                button(v, panel, "chat.cancel", &c.w("chat.cancel"), true)
            }
        } else {
            line(v, panel, c.w("chat.unread"), Token::Secondary)
        }
        combo(
            v,
            panel,
            "chat.click",
            c.w("chat.click"),
            CLICKS
                .map(|k| (k.into(), c.w(&format!("chat.click.{k}"))))
                .to_vec(),
            Some(click),
        );
        put(v, v.host, Style::default(), self.warm.fields.layer.clone());
    }
    fn recorded(frame: Frame<'_>, locale: &str, a: &Answers) -> Option<Self> {
        let read = |k: &str, m: Map| {
            let arg = json::to_string(&Value::Object(m), &json::Options::wire())
                .ok()?
                .parse::<Json>()
                .ok()?;
            let reply = a.ask(k, Some(&arg));
            if reply["ok"] != true {
                return None;
            }
            let r = json::from_str(&reply["result"].to_string())
                .ok()?
                .into_object()
                .ok()?;
            yes(&r, "done").then_some(r)
        };
        let mut chat = Self::default();
        let c = &mut chat.warm.c;
        c.locale = locale.into();
        let words = read("advanced-words", c.locale_args(None))?;
        c.words = object(&words, "words")?.clone();
        c.adopt(read("advanced-list", Map::new())?);
        if armed(c)
            && let Some(id) = frame.text("chat").filter(|s| crate::thread_id(s))
        {
            chat.thread = Some(id.to_owned());
            chat.view = read(READ, fields([("thread_id", id.into())]));
        }
        Some(chat)
    }
}
impl Page for Chat {
    fn working(&self) -> bool {
        armed(&self.warm.c) && (self.owed || self.view.as_ref().and_then(saying).is_some())
    }
    fn hidden(&mut self) {
        self.warm.fields.leave()
    }
    fn build(&mut self, v: &mut View<'_>) {
        if let Some(s) = lists::shared(v) {
            self.shared = s.clone();
            self.warm.shared = Some(s)
        }
        if let Some(flag) = v.plug.shared_flag("feed") {
            self.warm.feed = flag
        }
        if let Some(id) = v.plug.take_target("chat") {
            self.asked = Some(id)
        }
        let c = &mut self.warm.c;
        c.locale = v.locale.into();
        if c.words.is_empty() {
            c.words = v.plug.catalog().unwrap_or_default()
        }
        v.plug.adopt_catalog(v.locale, &c.words);
        {
            let s = self.shared.borrow();
            c.list.clone_from(&s.c.list);
            c.open.clone_from(&s.c.open);
        }
        self.warm.fields.reset();
        self.down = None;
        self.controls(v, notice(v.data));
        self.warm.fields.reopen(v);
        self.seen = crate::seen::chat(&self.shared.borrow().names, v.data);
    }
    fn update(&mut self, v: &mut View<'_>) {
        self.warm.sync_fields(v);
        if let Some(id) = v.nodes.id("chat.send") {
            v.enable(id, self.ready())
        }
        if let Some(id) = v.nodes.id("chat.cancel") {
            v.enable(id, self.pending.is_none())
        }
    }
    fn perform(&mut self, m: Message, v: &mut View<'_>, out: &mut Vec<Effect>) {
        if let Message::Access("chat.words", a) = m {
            if armed(&self.warm.c) && self.view.is_some() {
                self.warm.edit_access("chat.words", a, v);
            }
            return;
        }
        let (slot, act, item) = match m {
            Message::Access(k, a) if crate::open_list::is(v, k) => (k, a, None),
            Message::Virtual(k, a, Part::Choice(i)) => (k, a, Some(i)),
            m => return self.receive(m, v.data, out),
        };
        if !v.data.busy.waiting()
            && let Some((i, _)) = self.warm.fields.list_access(slot, act, item, v)
        {
            self.pick(slot, i, v.data, out)
        }
    }
    fn receive(&mut self, m: Message, d: &Data, out: &mut Vec<Effect>) {
        self.handle(m, d, out)
    }
    fn input(
        &mut self,
        e: &Event,
        k: Option<Key>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) -> bool {
        if matches!(e, Event::Woken) {
            return self.warm.field_input(e, k, v, out);
        }
        let layer = self.warm.fields.layer.clone();
        let id = layer
            .open()
            .or(self.down)
            .or_else(|| k.and_then(|k| v.nodes.id(k)))
            .or_else(|| {
                (!matches!(e, Event::Pointer(_)))
                    .then_some(v.nodes.focused)
                    .flatten()
            });
        if let Some(id) = id
            && v.tree.get::<dropdown::Field>(id).is_some()
            && let Some(slot) = v.nodes.key(id)
        {
            let i = input::translate(e);
            if matches!(i, Some(Input::Up(_) | Input::Lost)) {
                self.down = None;
                out.push(Effect::Capture(false))
            }
            if v.data.busy.waiting() {
                return false;
            }
            if matches!(i, Some(Input::Down(_))) {
                self.down = Some(id);
                out.push(Effect::Capture(true));
                out.push(Effect::Focus(slot))
            }
            let (used, pick) = layer.feed(v.tree, id, v.room, v.clock, e, i);
            self.warm.fields.note_list(v, slot, id);
            if let Some(i) = pick {
                self.pick(slot, i, v.data, out)
            }
            return used;
        }
        self.warm.field_input(e, k, v, out)
    }
    fn render(
        &mut self,
        frame: Frame<'_>,
        v: &mut View<'_>,
        answers: &Answers,
        notes: &mut Vec<String>,
    ) {
        // Clear every live child even if the job is incomplete. Never use this
        // window's target, cached reply, draft or names in a picture.
        let mut slot = v.tree.pixels(v.host);
        if v.room.flow == car_ui::layout::Flow::RightToLeft {
            slot.x = v.room.width - slot.x - slot.w
        }
        let mut children = vec![];
        v.tree.walk(|s| {
            if v.tree.holder(s.id) == Some(v.host) {
                children.push(s.id)
            }
        });
        for id in children {
            v.tree.remove(id)
        }
        *v.nodes = Default::default();
        let Some(mut chat) = Self::recorded(frame, v.locale, answers) else {
            notes.push("No recorded chat".into());
            return;
        };
        chat.controls(v, "page");
        chat.update(v);
        if v.host == v.tree.root() {
            v.tree.arrange(v.room, v.measure)
        } else {
            v.tree.arrange_slots(v.room, v.measure, &[(v.host, slot)])
        }
    }
}

#[test]
fn chat_job_only_uses_the_target_and_reply_in_the_job() {
    use car_ui::render_job::Misses;
    let src = r#"[
        {"command":"advanced-words","argument":{"locale":"en"},"reply":{"ok":true,"result":{"done":true,"words":{"page.chat.you":"You"}}}},
        {"command":"advanced-list","argument":{},"reply":{"ok":true,"result":{"done":true,"capabilities":[{"id":"codex_chat","state":"armed"}]}}},
        {"command":"advanced-chat-read","argument":{"thread_id":"00000000-0000-0000-0000-000000000001"},"reply":{"ok":true,"result":{"done":true,"turns":[{"messages":[{"from":"you","words":"Example"}]}]}}}
    ]"#;
    let misses = Misses::default();
    let answers = Answers::read(&src.parse().unwrap(), &misses);
    let recorded =
        |frame: &str| Chat::recorded(Frame(&frame.parse().unwrap()), "en", &answers).unwrap();
    let chat = recorded(r#"{"chat":"00000000-0000-0000-0000-000000000001"}"#);
    assert_eq!(
        chat.warm.c.transcript(chat.view.as_ref().unwrap())[0].0,
        "You: Example"
    );
    assert!(chat.shared.borrow().names.is_empty());
    assert!(chat.warm.fields.value("chat.words").is_empty());
    for frame in ["{}", r#"{"chat":"invalid"}"#] {
        let empty = recorded(frame);
        assert!(empty.thread.is_none() && empty.view.is_none());
    }
    assert!(misses.all().is_empty());
}
