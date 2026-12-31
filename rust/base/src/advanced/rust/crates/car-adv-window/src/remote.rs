//! Copy results are transient. Never put a token on the ordinary clipboard.
use crate::{dropdown, frame::*, keep_on::button, model::*, options::named, page::Features};
use car_machine::json::{Map, Value};
use car_ui::{theme::Token, tree::NodeId};
use car_window::{
    display::{text, yes},
    page::{Effect, Key, View},
};

pub const COPY: Key = "api.private";
#[derive(Default)]
pub struct Remote {
    pub host: Option<String>,
    pub code: Option<String>,
    // Set only by a host that can suppress history, monitoring and cloud upload.
    pub private_copy: Option<fn(&str) -> bool>,
}
fn hosts(m: &Map) -> Vec<String> {
    if !yes(m, "lan") {
        return vec![];
    }
    ids(m, "lan_urls")
        .into_iter()
        .filter_map(|s| {
            let (scheme, rest) = s.split_once("://")?;
            if !matches!(scheme, "http" | "https") {
                return None;
            }
            let addr = rest.split('/').next()?;
            let host = if addr.starts_with('[') {
                addr.split_once(']')?.0.to_owned() + "]"
            } else {
                addr.split(':').next()?.to_owned()
            };
            (!host.is_empty() && !host.contains('@') && !host.contains(char::is_whitespace))
                .then_some(host)
        })
        .collect()
}
impl Features {
    pub fn remote_card(&self, v: &mut View<'_>, p: NodeId, m: &Map) {
        if !standing(m) {
            return;
        }
        let c = &self.c;
        let api = c.open == "local_api";
        let (kind, key) = if api {
            ("api", "advanced-api")
        } else if c.open == "telegram_remote" {
            ("remote", "advanced-remote-pair-state")
        } else {
            return;
        };
        let Some(r) = c.cards.get(key) else { return };
        let panel = card(v, p, c.w(&format!("{kind}.card")));
        let state = get(r, "state");
        line(
            v,
            panel,
            c.w(&format!("{kind}.state.{state}")),
            if state == "running" {
                Token::Ink
            } else {
                Token::Accent
            },
        );
        let kept = yes(r, "token_saved");
        if api {
            line(
                v,
                panel,
                c.fill("api.address", "url", get(r, "url")),
                Token::Secondary,
            );
            line(
                v,
                panel,
                c.w(if kept {
                    "api.token_kept"
                } else {
                    "api.no_token"
                }),
                Token::Secondary,
            );
            let up = kept && state == "running";
            c.bind("api.host", "127.0.0.1");
            if yes(r, "lan") {
                line(v, panel, c.w("api.lan"), Token::Accent);
                for url in ids(r, "lan_urls") {
                    line(
                        v,
                        panel,
                        c.fill("api.lan_address", "url", url),
                        Token::Secondary,
                    );
                }
                let mut options = hosts(r);
                if up && !options.is_empty() {
                    options.push("127.0.0.1".into());
                    let selected = self
                        .remote
                        .host
                        .as_ref()
                        .filter(|h| options.contains(h))
                        .unwrap_or(&options[0])
                        .clone();
                    c.bind("api.host", &selected);
                    let title = c.w("api.copy_which");
                    caption(v, panel, title.clone());
                    let id = dropdown::add(
                        v.tree,
                        panel,
                        v.measure,
                        v.locale,
                        dropdown::Pick {
                            title,
                            options: options.into_iter().map(|h| (h.clone(), h)).collect(),
                            selected: &selected,
                            live: true,
                            width: Some(260.),
                        },
                    )
                    .0;
                    named(v, "api.host", id)
                }
            }
            if up {
                for k in ["api.copy", "api.copy_token"] {
                    button(v, panel, k, &c.w(k), self.remote.private_copy.is_some());
                }
            }
            button(v, panel, "api.new_token", &c.w("api.new_token"), true);
        } else {
            let note = if let Some(code) = &self.remote.code {
                c.fill("courier.pair_code", "code", code)
            } else if yes(r, "paired") {
                if get(r, "chat").is_empty() {
                    c.w("remote.paired")
                } else {
                    c.fill("remote.paired_chat", "chat", get(r, "chat"))
                }
            } else {
                c.w(if kept {
                    "remote.not_paired_token"
                } else {
                    "remote.not_paired"
                })
            };
            line(v, panel, note, Token::Secondary);
            let label = c.w(if kept {
                "courier.pair"
            } else {
                "remote.open_notices"
            });
            button(v, panel, "remote.pair", &label, true);
            caption(v, panel, c.w("remote.commands"));
            for k in [
                "status",
                "list",
                "cancel",
                "pause",
                "continue",
                "lift_pause",
            ] {
                if !matches!(k, "continue" | "lift_pause") || yes(r, "continue") {
                    line(
                        v,
                        panel,
                        c.w(&format!("remote.command.{k}")),
                        Token::Secondary,
                    );
                }
            }
        }
    }
    pub fn remote_pick(&mut self, host: &str) {
        self.c.bind("api.host", host);
        self.remote.host = Some(host.to_owned());
    }
    pub fn remote_action(&mut self, k: Key, out: &mut Vec<Effect>) {
        let c = &self.c;
        if !c.row().is_some_and(standing) {
            return;
        }
        if c.open == "telegram_remote"
            && k == "remote.pair"
            && let Some(m) = c.cards.get("advanced-remote-pair-state")
        {
            if yes(m, "token_saved") {
                self.act("advanced-remote-pair-start", Map::new(), out)
            } else if c.rows().any(|m| get(m, "id") == "push_notices") {
                self.open("push_notices".into(), out);
                self.landing = crate::page::Landing::Asked;
            }
            return;
        }
        if c.open != "local_api" {
            return;
        }
        let Some(m) = c.cards.get("advanced-api") else {
            return;
        };
        let kept = yes(m, "token_saved");
        match k {
            "api.new_token" if kept => self.ask(
                "advanced-api-token-new",
                fields([("replace", true.into())]),
                c.w("confirm.api_token"),
                c.w("api.new_token_yes"),
                out,
            ),
            "api.new_token" => self.act(
                "advanced-api-token-new",
                fields([("replace", false.into())]),
                out,
            ),
            "api.copy" | "api.copy_token"
                if kept && get(m, "state") == "running" && self.remote.private_copy.is_some() =>
            {
                let mut args = fields([(
                    if k == "api.copy" {
                        "copy"
                    } else {
                        "copy_token"
                    },
                    true.into(),
                )]);
                if k == "api.copy" {
                    let Some(host) = c.target("api.host") else {
                        return;
                    };
                    if host != "127.0.0.1" {
                        if !hosts(m).contains(&host) {
                            return self.tell(c.w("refused.choice"), out);
                        }
                        args.insert("host".into(), Value::from(host));
                    }
                }
                self.act("advanced-api", args, out)
            }
            _ => {}
        }
    }
    pub fn remote_reply(&mut self, cmd: Key, args: &Map, r: &Map, out: &mut Vec<Effect>) {
        let done = yes(r, "done");
        let token = yes(args, "copy_token");
        let copied = done
            && matches!(cmd, COPY | "advanced-api-token-new")
            && self.remote.private_copy.is_some_and(|copy| {
                text(r, if token { "copy_token" } else { "copy_url" })
                    .filter(|s| !s.is_empty())
                    .is_some_and(copy)
            });
        if cmd == COPY {
            if copied {
                self.note = self.c.w(if token {
                    "done.api_token_copied"
                } else {
                    "done.api_copied"
                });
            } else {
                self.tell(
                    self.c.w(if token {
                        "refused.api_token_not_copied"
                    } else {
                        "refused.api_not_copied"
                    }),
                    out,
                )
            }
            return;
        }
        if cmd == "advanced-remote-pair-start" {
            self.remote.code = text(r, "code").filter(|_| done).map(String::from);
            self.card_read("advanced-remote-pair-state", Map::new(), out)
        } else {
            if done {
                self.note = self.c.w(if copied {
                    "done.api_token"
                } else {
                    "done.api_token_kept"
                });
            }
            self.card_read("advanced-api", Map::new(), out)
        }
        if !done {
            self.tell(self.c.card_error(r), out)
        }
    }
}
impl Catalog {
    pub fn card_error(&self, r: &Map) -> String {
        let reason = get(r, "refusal");
        let s = self.w(&format!("refused.{reason}"));
        if s.is_empty() { self.refusal(r) } else { s }
    }
}
#[test]
fn no_private_clipboard_never_requests_a_copy() {
    let mut f = crate::tests::loaded();
    f.c.adopt(crate::tests::map(
        r#"{"done":true,"capabilities":[{"id":"local_api","state":"armed"}]}"#,
    ));
    f.c.cards.insert(
        "advanced-api",
        crate::tests::map(r#"{"token_saved":true,"state":"running"}"#),
    );
    let mut out = vec![];
    f.remote_action("api.copy", &mut out);
    f.remote_action("api.copy_token", &mut out);
    assert!(out.is_empty());
    f.remote_action("api.new_token", &mut out);
    assert!(matches!(out.as_slice(), [Effect::Ask(..)]));
}

#[cfg(test)]
mod copies {
    use super::*;
    use crate::tests::{english, map};
    use car_surface::wire::Reply;
    use car_window::{
        data::Data,
        page::{Message, Page, Work},
    };
    use std::cell::RefCell;
    thread_local! {static COPIES:RefCell<Vec<String>>=const{RefCell::new(Vec::new())};}
    fn record(s: &str) -> bool {
        COPIES.with_borrow_mut(|v| v.push(s.into()));
        true
    }
    fn api() -> Features {
        let mut f = Features::default();
        f.c.words = english();
        f.c.adopt(map(
            r#"{"done":true,"capabilities":[{"id":"local_api","state":"armed"}]}"#,
        ));
        f.c.cards.insert("advanced-api", map(r#"{"done":true,"state":"running","token_saved":true,"lan":true,"lan_urls":["http://192.0.2.1:1"]}"#));
        f.remote.private_copy = Some(record);
        crate::work_tests::draw(&mut f, &Data::default());
        f
    }
    fn send(f: &mut Features, m: Message) -> Vec<Effect> {
        let mut out = vec![];
        f.receive(m, &Data::default(), &mut out);
        out
    }
    fn receive(f: &mut Features, tag: Key, result: &str) -> Vec<Effect> {
        send(
            f,
            Message::Reply(tag, Ok(Reply::Ok(fields([("result", map(result).into())])))),
        )
    }
    fn request(f: &mut Features, key: Key, expected: &str) {
        let out = send(f, Message::Press(key));
        let [Effect::Call(COPY, call, Work::Action)] = out.as_slice() else {
            panic!("no copy request")
        };
        assert_eq!(call.command, "advanced-api");
        assert_eq!(call.argument, expected);
    }
    #[test]
    fn nothing_to_replace_requests_one_new_token_without_a_question() {
        let mut f = api();
        f.c.cards.insert(
            "advanced-api",
            map(r#"{"done":true,"state":"port_taken","token_saved":false,"lan":true}"#),
        );
        for key in ["api.copy", "api.copy_token"] {
            assert!(send(&mut f, Message::Press(key)).is_empty());
        }
        let out = send(&mut f, Message::Press("api.new_token"));
        let [Effect::Call("advanced-api-token-new", call, Work::Action)] = out.as_slice() else {
            panic!("expected one direct request");
        };
        assert_eq!(call.command, "advanced-api-token-new");
        assert_eq!(call.argument, r#"{"replace":false}"#);
        assert!(send(&mut f, Message::Press("api.new_token")).is_empty());
    }

    #[test]
    fn only_a_successful_matching_copy_reaches_the_private_writer_once() {
        let mut f = api();
        f.card_read("advanced-api", Map::new(), &mut vec![]);
        request(&mut f, "api.copy_token", r#"{"copy_token":true}"#);
        let status = r#"{"done":true,"state":"running","token_saved":true,"copy_token":"ignored","copy_url":"ignored"}"#;
        receive(&mut f, "advanced-api", status);
        let card = &f.c.cards["advanced-api"];
        assert!(!card.contains_key("copy_token") && !card.contains_key("copy_url"));
        let answer = r#"{"done":true,"copy_token":"sample","copy_url":"other"}"#;
        receive(&mut f, COPY, answer);
        receive(&mut f, COPY, answer);
        assert_eq!(f.note, f.c.w("done.api_token_copied"));
        // This read removed the LAN host. Before rebuilding the card the
        // visible button still belongs to it, so it cannot copy loopback.
        assert!(matches!(
            send(&mut f, Message::Press("api.copy")).as_slice(),
            [Effect::Ask("advanced.notice", _)]
        ));
        crate::work_tests::draw(&mut f, &Data::default());
        request(&mut f, "api.copy", r#"{"copy":true}"#);
        receive(&mut f, COPY, r#"{"done":false,"copy_url":"refused"}"#);
        COPIES.with_borrow_mut(|v| assert_eq!(std::mem::take(v), ["sample"]));
    }
    #[test]
    fn address_uses_only_a_current_host_and_reports_a_failed_writer() {
        let mut f = api();
        request(&mut f, "api.copy", r#"{"copy":true,"host":"192.0.2.1"}"#);
        receive(&mut f, COPY, r#"{"done":true,"copy_url":"address"}"#);
        assert_eq!(f.note, f.c.w("done.api_copied"));
        COPIES.with_borrow_mut(|v| assert_eq!(std::mem::take(v), ["address"]));
        f.remote_pick("127.0.0.1");
        f.remote.private_copy = Some(|_| false);
        request(&mut f, "api.copy", r#"{"copy":true}"#);
        let effects = receive(&mut f, COPY, r#"{"done":true,"copy_url":"address"}"#);
        assert!(effects.iter().any(|e| matches!(e, Effect::Ask(..))));
        f.c.cards
            .get_mut("advanced-api")
            .unwrap()
            .insert("state".into(), "stopped".into());
        assert!(send(&mut f, Message::Press("api.copy_token")).is_empty());
    }
}
