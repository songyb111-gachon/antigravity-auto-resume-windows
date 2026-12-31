//! Passwords have no initial value. A save moves just one channel into one request.
//! The outstanding action retains only the channel name and pairing flag.
use crate::{
    dropdown,
    frame::*,
    keep_on::row_button,
    model::*,
    options::{edit, named, row},
    page::Features,
};
use car_machine::json::{Map, Value};
use car_ui::{
    controls::{Ability, Control},
    edit::Kind,
    layout::Style,
    theme::Token,
    tree::NodeId,
};
use car_window::{
    display::{items, object, text, yes},
    page::{Effect, Key, View},
};
use std::collections::HashMap;

pub fn feed_status(feed: &Map) -> Option<Key> {
    if feed.get("reached") == Some(&Value::Bool(false)) {
        return Some("accounts.unread");
    }
    let values = [get(feed, "word"), get(feed, "codex_word")];
    if values.contains(&"outage") {
        Some("feed.outage")
    } else if values.contains(&"degraded") {
        Some("feed.degraded")
    } else {
        None
    }
}
const CHANNELS: [(Key, Key, Key, Key); 4] = [
    ("ntfy", "save.ntfy", "test.ntfy", "forget.ntfy"),
    ("webhook", "save.webhook", "test.webhook", "forget.webhook"),
    (
        "telegram",
        "save.telegram",
        "test.telegram",
        "forget.telegram",
    ),
    ("email", "save.email", "test.email", "forget.email"),
];
const BOXES: [(Key, Key, bool); 9] = [
    ("ntfy.url", "url", true),
    ("webhook.url", "url", true),
    ("webhook.token", "token", true),
    ("telegram.token", "bot_token", true),
    ("email.host", "host", false),
    ("email.user", "user", false),
    ("email.password", "password", true),
    ("email.from", "from", false),
    ("email.to", "to", false),
];
// The event mask is a nonnegative i32 on the wire.
const EVENT_BITS: usize = i32::BITS as usize - 1;
#[derive(Default)]
pub struct Courier {
    pub code: Option<String>,
    pub port587: bool,
    results: HashMap<String, String>,
}
fn toggle(v: &mut View<'_>, p: NodeId, k: Key, title: String, on: bool, live: bool) {
    let pair = row(v, p, &title);
    let mut toggle = crate::switch::Toggle::new(title, on);
    if !live {
        toggle.set_ability(v.clock, Ability::Off);
    }
    let id = put(v, pair, Style::default(), toggle);
    v.nodes.name(k, id);
    if live {
        v.nodes.stops.push(id)
    }
}
fn option(m: &Map, k: &str) -> Option<i32> {
    maps(m, "options")
        .find(|r| get(r, "key") == k)
        .map(|o| int(o, "value"))
}
fn mask(m: &Map, r: &Map) -> i32 {
    option(m, "push_events").unwrap_or_else(|| int(r, "events"))
}
impl Features {
    // Editors also have a page copy for rebuilds. Keep it only while
    // the same channel is actually present on a live card.
    pub fn prune_secrets(&mut self) {
        let active = !self.hidden && self.c.row().is_some_and(standing);
        let card = self
            .c
            .cards
            .get("advanced-courier")
            .filter(|_| active && self.c.open == "push_notices");
        self.fields.edits.retain(|key, _| {
            !BOXES.iter().any(|(k, _, _)| k == key)
                || card.is_some_and(|r| {
                    maps(r, "channels")
                        .any(|ch| Some(get(ch, "channel")) == key.split_once('.').map(|p| p.0))
                })
        });
        if card.is_none_or(|r| !maps(r, "channels").any(|ch| get(ch, "channel") == "telegram")) {
            self.courier.code = None;
        }
        if !active
            || self.c.open != "telegram_remote"
            || !self.c.cards.contains_key("advanced-remote-pair-state")
        {
            self.remote.code = None;
        }
    }
    fn courier_data(&self) -> Option<(&Map, &Map)> {
        let m = self.c.row()?;
        if !standing(m) || self.c.open != "push_notices" {
            return None;
        }
        Some((m, self.c.cards.get("advanced-courier")?))
    }
    pub fn courier_card(&self, v: &mut View<'_>, p: NodeId) {
        let Some((m, r)) = self.courier_data() else {
            return;
        };
        let c = &self.c;
        let panel = card(v, p, c.w("courier.title"));
        v.nodes.name("courier.card", panel);
        line(v, panel, c.w("courier.secret_note"), Token::Secondary);
        for channel in maps(r, "channels") {
            let Some(&(k, save, test, forget)) = CHANNELS
                .iter()
                .find(|keys| keys.0 == get(channel, "channel"))
            else {
                continue;
            };
            let name = c.w(&format!("courier.channel.{k}"));
            caption(v, panel, name.clone());
            let saved = yes(channel, "saved");
            line(
                v,
                panel,
                c.w(if saved {
                    "courier.saved"
                } else {
                    "courier.not_saved"
                }),
                Token::Ink,
            );
            if yes(channel, "tripped") {
                line(
                    v,
                    panel,
                    c.fill("courier.tripped", "n", int(channel, "refused_today")),
                    Token::Accent,
                );
            }
            toggle(v, panel, k, name.clone(), option(m, k) == Some(1), true);
            for (key, label, secret) in BOXES {
                if !key.starts_with(k) {
                    continue;
                }
                let title = c.w(&format!("courier.field.{label}"));
                let field = self.fields.field(
                    key,
                    &title,
                    if secret { Kind::Password } else { Kind::Line },
                    512,
                    "",
                );
                let pair = row(v, panel, &title);
                edit(v, pair, key, field, 260.);
            }
            if k == "email" {
                let title = c.w("courier.field.port");
                let pair = row(v, panel, &title);
                let options = ["465", "587"]
                    .map(|s| (s.to_owned(), s.to_owned()))
                    .to_vec();
                let (id, _) = dropdown::add(
                    v.tree,
                    pair,
                    v.measure,
                    v.locale,
                    dropdown::Pick {
                        title,
                        options,
                        selected: if self.courier.port587 { "587" } else { "465" },
                        live: true,
                        width: Some(120.),
                    },
                );
                named(v, "courier.port", id)
            }
            row_button(
                v,
                panel,
                save,
                &c.w(if saved {
                    "courier.replace"
                } else {
                    "courier.save"
                }),
                true,
                &name,
            );
            if k == "telegram" {
                let tg = object(r, "telegram");
                let note = if let Some(code) = &self.courier.code {
                    c.fill("courier.pair_code", "code", code)
                } else {
                    c.w(if tg.is_some_and(|t| yes(t, "paired")) {
                        "courier.paired"
                    } else {
                        "courier.not_paired"
                    })
                };
                line(v, panel, note, Token::Secondary);
                if tg.is_some_and(|t| yes(t, "token_saved")) {
                    row_button(v, panel, "courier.pair", &c.w("courier.pair"), true, &name);
                }
            }
            if saved {
                row_button(v, panel, test, &c.w("courier.test"), true, &name);
                row_button(v, panel, forget, &c.w("courier.forget"), true, &name);
            }
            if let Some(result) = self.courier.results.get(k) {
                line(
                    v,
                    panel,
                    c.w(&format!("courier.result.{result}")),
                    Token::Secondary,
                );
            }
        }
        let order = items(r, "event_order");
        if order.is_empty() {
            return;
        }
        let events = card(v, p, c.w("courier.events"));
        let bits = mask(m, r);
        for (i, item) in order.iter().take(EVENT_BITS).enumerate() {
            if let Some(name) = string(item) {
                let k = c.bind(slot("push.", i), name);
                let bit = 1 << i;
                let label = text(&c.words, &format!("page.push.{name}")).unwrap_or(name);
                toggle(v, events, k, label.into(), bits & bit != 0, bits != bit);
            }
        }
    }
    pub fn courier_option(&mut self, k: Key, out: &mut Vec<Effect>) {
        let Some((m, r)) = self.courier_data() else {
            return;
        };
        if let Some(i) = k
            .strip_prefix("push.")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|i| *i < EVENT_BITS)
        {
            let Some(name) = self.c.target(k) else {
                return;
            };
            if items(r, "event_order").get(i).and_then(string) != Some(&name) {
                return self.tell(self.c.w("refused.choice"), out);
            }
            let bits = mask(m, r) ^ (1 << i);
            if bits != 0 {
                self.act("advanced-option", self.c.option("push_events", bits), out)
            }
        } else if CHANNELS.iter().any(|keys| keys.0 == k) {
            let value = if option(m, k) == Some(1) { 2 } else { 1 };
            self.act("advanced-option", self.c.option(k, value), out);
        }
    }
    pub fn courier_action(&mut self, key: Key, out: &mut Vec<Effect>) {
        let Some((_, r)) = self.courier_data() else {
            return;
        };
        if key == "courier.pair" && object(r, "telegram").is_some_and(|t| yes(t, "token_saved")) {
            self.act(
                "advanced-courier-save",
                fields([("channel", "telegram".into()), ("pair", true.into())]),
                out,
            );
            return;
        }
        let Some(&(k, save, test, forget)) = CHANNELS
            .iter()
            .find(|(_, a, b, c)| [*a, *b, *c].contains(&key))
        else {
            return;
        };
        let saved = maps(r, "channels").any(|o| get(o, "channel") == k && yes(o, "saved"));
        let mut args = fields([("channel", k.into())]);
        if key == save {
            for (name, _, _) in BOXES {
                let Some((channel, field)) = name.split_once('.') else {
                    continue;
                };
                if channel != k {
                    continue;
                }
                args.insert(field.into(), self.fields.value(name).trim().into());
                self.fields.edits.remove(name);
                if field == "host" {
                    args.insert(
                        "port".into(),
                        if self.courier.port587 { 587 } else { 465 }.into(),
                    );
                }
            }
            self.act("advanced-courier-save", args, out);
            out.push(Effect::Rebuild);
        } else if key == test && saved {
            self.act("advanced-courier-test", args, out)
        } else if key == forget && saved {
            self.ask(
                "advanced-courier-forget",
                args,
                self.c.w("confirm.courier_forget"),
                self.c.w("courier.forget"),
                out,
            )
        }
    }
    pub fn courier_reply(&mut self, cmd: Key, args: &Map, r: &Map, out: &mut Vec<Effect>) {
        let k = get(args, "channel");
        if yes(r, "done") {
            match cmd {
                "advanced-courier-save" if yes(args, "pair") => {
                    self.courier.code = text(r, "code").map(String::from)
                }
                "advanced-courier-save" => self.note = self.c.w("done.courier_saved"),
                "advanced-courier-forget" => {
                    self.courier.results.remove(k);
                    self.note = self.c.w("done.courier_forgotten");
                }
                _ => {
                    self.courier.results.insert(
                        k.into(),
                        text(r, "outcome").unwrap_or("no_answer").to_owned(),
                    );
                }
            }
        } else {
            if yes(args, "pair") {
                self.courier.code = None;
            }
            self.tell(self.c.card_error(r), out)
        }
        if cmd != "advanced-courier-test" {
            self.card_read("advanced-courier", Map::new(), out)
        }
    }
}
pub fn retained(cmd: Key, args: &Map) -> Map {
    if cmd != "advanced-courier-save" {
        return args.clone();
    }
    let mut safe = fields([("channel", get(args, "channel").into())]);
    if yes(args, "pair") {
        safe.insert("pair".into(), Value::Bool(true));
    }
    safe
}
#[test]
fn the_last_event_cannot_be_switched_off_and_no_secret_is_retained() {
    use car_ui::edit::TextField;
    let mut f = Features::default();
    f.c.adopt(crate::tests::map(
        r#"{"done":true,"capabilities":[{"id":"push_notices","state":"armed"}]}"#,
    ));
    f.c.cards.insert(
        "advanced-courier",
        crate::tests::map(
            r#"{"events":1,"event_order":["first","second"],"channels":[{"channel":"email"}]}"#,
        ),
    );
    let mut out = vec![];
    crate::work_tests::draw(&mut f, &car_window::data::Data::default());
    f.courier_option("push.0", &mut out);
    assert!(out.is_empty());
    let mut e = f
        .fields
        .field("email.password", "Password", Kind::Password, 512, "");
    e.load("example");
    assert!(e.public_value().is_none());
    f.fields.edits.insert("email.password", e);
    f.courier_action("save.email", &mut out);
    assert!(f.fields.edits.is_empty());
    let Effect::Call(cmd, call, _) = &out[0] else {
        panic!()
    };
    let args = crate::tests::map(&call.argument);
    assert_eq!(int(&args, "port"), 465);
    assert_eq!(retained(cmd, &args).len(), 1);
    assert!(!retained(cmd, &args).contains_key("password"));
}
