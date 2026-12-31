use crate::{
    frame::*,
    joined::{active, numeric},
    keep_on::button,
    model::*,
    options::named,
    page::Features,
};
use car_machine::json::Map;
use car_ui::{
    edit::Kind,
    layout::Style,
    theme::{Role, Token},
    tree::NodeId,
};
use car_window::{
    display::{Words, number, object, text, yes},
    page::{Effect, Key, Label, View},
};
fn capital(s: String) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| {
        format!("{}{}", c.to_uppercase(), chars.as_str())
    })
}
fn bucket(f: &Map) -> &str {
    text(f, "bucket").unwrap_or("codex")
}
fn family_id(f: &Map) -> String {
    format!("{} {}", bucket(f), int(f, "minutes"))
}
fn limit(m: &Map) -> usize {
    object(m, "limits").map_or(1, |v| int(v, "words").max(1) as usize)
}
impl Catalog {
    fn reading(&self, m: &Map, w: &Words<'_>) -> String {
        let mut s = match object(m, "reading").filter(|r| numeric(r, "credits")) {
            None => self.w("resets.reading.unknown"),
            Some(r) if numeric(r, "nearest_expiry") => self
                .fill(
                    "resets.reading",
                    "time",
                    w.when(number(r, "nearest_expiry")),
                )
                .replace("{n}", &self.embed(int(r, "credits"))),
            Some(r) => self.fill("resets.reading.no_expiry", "n", int(r, "credits")),
        };
        if let Some(last) = object(m, "last_spend")
            && get(last, "outcome") == "reset"
            && numeric(last, "at")
        {
            s += " · ";
            s += &self.fill("resets.reading.last", "time", w.when(number(last, "at")))
        }
        s
    }
    fn rules_for<'a>(&'a self, m: &'a Map) -> impl Iterator<Item = &'a Map> {
        maps(m, "rules").filter(|r| active(r) && get(r, "capability") == self.open)
    }
}
impl Features {
    fn family(&self) -> Option<(String, i32, i32)> {
        let credit = self.c.open == "reset_credit";
        let value = self.draft.get(if credit {
            "credit.family"
        } else {
            "message.family"
        });
        let (bucket, n) = value.split_once(' ')?;
        let minutes = n.parse::<i32>().ok()?;
        let ordinal = self
            .draft
            .get(if credit {
                "credit.ordinal"
            } else {
                "message.ordinal"
            })
            .parse::<i32>()
            .ok()?;
        (minutes > 0 && (1..=if minutes >= 10080 { 1 } else { 9 }).contains(&ordinal))
            .then(|| (bucket.into(), minutes, ordinal))
    }
    fn valid_rule(&self) -> bool {
        self.family().is_some()
            && (self.c.open == "reset_credit"
                || (!self.draft.get("message.conversation").is_empty()
                    && !self.fields.value("message.words").trim().is_empty()))
    }
    pub fn reset_update(&self, v: &mut View<'_>) {
        let Some(m) = self.c.cards.get("advanced-resets") else {
            return;
        };
        if let Some(id) = v.nodes.id("reset.count") {
            let s = self
                .c
                .fill(
                    "resets.count",
                    "n",
                    self.fields.value("message.words").encode_utf16().count(),
                )
                .replace("{most}", &self.c.embed(limit(m)));
            v.tree.change::<Label>(id, |l| l.set_text(&s));
        }
        if let Some(id) = v.nodes.id("reset.add") {
            v.enable(id, self.valid_rule())
        }
    }
    fn rule_lines(&self, v: &mut View<'_>, p: NodeId, m: &Map, credit: bool) {
        let c = &self.c;
        let w = Words {
            locale: v.locale,
            data: v.data,
        };
        if credit {
            line(v, p, c.reading(m, &w), Token::Ink)
        }
        if c.rules_for(m).next().is_none() {
            line(
                v,
                p,
                c.w(if credit {
                    "resets.credit.none"
                } else {
                    "resets.message.none"
                }),
                Token::Secondary,
            )
        }
        let ids = c.rules_for(m).map(|r| int(r, "rule_id").to_string());
        let seats = c.seats("rule.", ids);
        for (r, i) in c.rules_for(m).zip(seats) {
            let what = c.rule_what(r, &self.name_for(r));
            let description = format!("{} · {}", what, c.rule_state(r, &w, false));
            line(v, p, description.clone(), Token::Ink);
            let words = get(r, "words");
            if !words.is_empty() {
                let mut s = words.chars().take(160).collect::<String>();
                if words.len() > s.len() {
                    s.push('…')
                }
                line(v, p, format!("“{s}”"), Token::Secondary);
            }
            let bind = |prefix| c.bind(slot(prefix, i), int(r, "rule_id"));
            if get(r, "state") == "held" {
                crate::keep_on::row_button(
                    v,
                    p,
                    bind("rule.go."),
                    &c.w("resets.go_on"),
                    true,
                    &description,
                )
            }
            if credit && get(r, "state") == "ready" && get(r, "reason") == "ask_first" {
                crate::keep_on::row_button(
                    v,
                    p,
                    bind("rule.now."),
                    &c.w("resets.now"),
                    true,
                    &description,
                )
            }
            if !yes(r, "being_sent") {
                crate::keep_on::row_button(
                    v,
                    p,
                    bind("rule.cancel."),
                    &c.w("resets.cancel"),
                    true,
                    &description,
                )
            }
        }
        if credit {
            let full: Vec<_> = maps(m, "families")
                .filter(|f| yes(f, "open_full"))
                .collect();
            if full.is_empty() {
                line(v, p, c.w("resets.now.none"), Token::Secondary)
            }
            let seats = c.seats("family.now.", full.iter().map(|f| family_id(f)));
            for (f, i) in full.into_iter().zip(seats) {
                let key = c.bind(slot("family.now.", i), family_id(f));
                line(
                    v,
                    p,
                    capital(c.fill("resets.now.note", "window", c.window(int(f, "minutes")))),
                    Token::Ink,
                );
                crate::keep_on::row_button(
                    v,
                    p,
                    key,
                    &c.w("resets.now"),
                    true,
                    &c.window(int(f, "minutes")),
                )
            }
        }
    }
    pub fn reset_card(&self, v: &mut View<'_>, p: NodeId) {
        let c = &self.c;
        let Some(m) = c.cards.get("advanced-resets") else {
            return;
        };
        let credit = c.open == "reset_credit";
        let kind = if credit { "credit" } else { "message" };
        let label = |suffix: &str| c.w(&format!("resets.{kind}.{suffix}"));
        let panel = card(v, p, label("title"));
        self.rule_lines(v, panel, m, credit);
        caption(v, panel, label("add"));
        let draft = &self.draft;
        if !credit {
            draft.combo(
                v,
                panel,
                "message.conversation",
                c.w("resets.field.conversation"),
                self.conversation_choices(),
                260.,
            );
            button(v, panel, "reset.find", &c.w("find.button"), true);
            if draft.get("message.conversation").is_empty() {
                line(v, panel, c.w("resets.no_conversation"), Token::Secondary)
            }
            let title = c.w("resets.field.words");
            caption(v, panel, title.clone());
            let e = self
                .fields
                .field("message.words", &title, Kind::Multi, limit(m), "");
            let id = put(v, panel, Style::default().least(0., 96.), e);
            named(v, "message.words", id);
            let count = put(
                v,
                panel,
                Style::default(),
                Label::new("", Role::Body, Token::Secondary),
            );
            v.nodes.name("reset.count", count);
            if let Some(more) = c.longer(limit(m)) {
                line(v, panel, more, Token::Secondary)
            }
        }
        let key = if credit {
            "credit.family"
        } else {
            "message.family"
        };
        let opts = maps(m, "families")
            .map(|f| {
                let n = int(f, "minutes");
                (format!("{} {n}", bucket(f)), capital(c.window(n)))
            })
            .collect();
        draft.combo(v, panel, key, c.w("resets.field.window"), opts, 220.);
        let max = if draft
            .get(key)
            .split_once(' ')
            .and_then(|(_, s)| s.parse::<i32>().ok())
            .is_some_and(|n| n >= 10080)
        {
            1
        } else {
            9
        };
        draft.combo(
            v,
            panel,
            if credit {
                "credit.ordinal"
            } else {
                "message.ordinal"
            },
            c.w(if credit {
                "resets.field.which_reached"
            } else {
                "resets.field.which"
            }),
            (1..=max)
                .map(|n| (n.to_string(), capital(c.ordinal(n))))
                .collect(),
            220.,
        );
        if yes(m, "count_unproven") {
            line(
                v,
                panel,
                c.w(if yes(m, "count_failed") {
                    "resets.unproven_failed"
                } else {
                    "resets.unproven"
                }),
                Token::Secondary,
            )
        }
        if credit {
            draft.combo(
                v,
                panel,
                "credit.repeat",
                c.w("resets.field.repeat"),
                vec![
                    ("once".into(), c.w("resets.repeat.once")),
                    ("every".into(), c.w("resets.repeat.every")),
                ],
                220.,
            );
            draft.combo(
                v,
                panel,
                "credit.ask",
                c.w("resets.field.ask"),
                vec![
                    ("own".into(), c.w("resets.ask.no")),
                    ("ask".into(), c.w("resets.ask.yes")),
                ],
                220.,
            );
            line(
                v,
                panel,
                c.w(if yes(m, "credit_failed") {
                    "resets.ask.note_failed"
                } else {
                    "resets.ask.note"
                }),
                Token::Secondary,
            )
        }
        button(v, panel, "reset.add", &label("button"), true);
        line(v, panel, label("note"), Token::Secondary)
    }
    fn add_reset(&mut self, out: &mut Vec<Effect>) {
        let Some((bucket, n, ordinal)) = self.family().filter(|_| self.valid_rule()) else {
            return;
        };
        let c = &self.c;
        let credit = c.open == "reset_credit";
        let kind = if credit { "credit" } else { "message" };
        let mut args = fields([
            ("kind", kind.into()),
            ("bucket", bucket.into()),
            ("minutes", n.into()),
            ("ordinal", ordinal.into()),
        ]);
        let mut q = c
            .fill(&format!("confirm.reset_{kind}"), "window", c.window(n))
            .replace("{which}", &c.ordinal(ordinal));
        if credit {
            args.insert(
                "repeat".into(),
                (self.draft.get("credit.repeat") == "every").into(),
            );
            args.insert(
                "ask_first".into(),
                (self.draft.get("credit.ask") == "ask").into(),
            );
            q = q
                .replace("{often}", &self.draft.label("credit.repeat"))
                .replace("{ask}", &self.draft.label("credit.ask"));
        } else {
            args.insert(
                "thread_id".into(),
                self.draft.get("message.conversation").into(),
            );
            args.insert("words".into(), self.fields.value("message.words").into());
            q = q.replace(
                "{conversation}",
                &c.embed(self.draft.label("message.conversation")),
            )
        }
        args.insert("generation".into(), c.generation());
        self.ask(
            "advanced-reset-add",
            args,
            q,
            c.w(&format!("resets.{kind}.button")),
            out,
        )
    }
    pub fn reset_action(&mut self, k: Key, out: &mut Vec<Effect>) {
        let c = &self.c;
        let Some(m) = c.cards.get("advanced-resets") else {
            return;
        };
        if k == "reset.add" {
            return self.add_reset(out);
        }
        if k == "reset.find" {
            return self.find_conversation(out);
        }
        let Some(target) = c.target(k) else { return };
        let (mut args, n) = if k.starts_with("family.now.") && c.open == "reset_credit" {
            let Some(f) =
                maps(m, "families").find(|f| yes(f, "open_full") && family_id(f) == target)
            else {
                return self.tell(c.w("refused.occasion_invalid"), out);
            };
            let n = int(f, "minutes");
            (
                fields([("bucket", bucket(f).into()), ("minutes", n.into())]),
                n,
            )
        } else {
            if !["rule.cancel.", "rule.go.", "rule.now."]
                .iter()
                .any(|p| k.starts_with(p))
            {
                return;
            }
            let Some(r) = c
                .rules_for(m)
                .find(|r| int(r, "rule_id").to_string() == target)
            else {
                return self.tell(c.w("refused.choice"), out);
            };
            let id = int(r, "rule_id");
            if !k.starts_with("rule.now.") {
                let cmd = if k.starts_with("rule.go.") && get(r, "state") == "held" {
                    "advanced-reset-go-on"
                } else if k.starts_with("rule.cancel.") && !yes(r, "being_sent") {
                    "advanced-reset-cancel"
                } else {
                    return;
                };
                return self.act(
                    cmd,
                    fields([("rule", id.into()), ("generation", c.generation())]),
                    out,
                );
            }
            if c.open != "reset_credit"
                || get(r, "state") != "ready"
                || get(r, "reason") != "ask_first"
            {
                return;
            }
            (fields([("rule", id.into())]), int(r, "minutes"))
        };
        args.insert("generation".into(), c.generation());
        self.ask(
            "advanced-credit-now",
            args,
            c.fill("confirm.credit_now", "window", c.window(n)),
            c.w("resets.now"),
            out,
        )
    }
}
