use crate::{arm::Arm, frame::*, model::*, page::Features};
use car_machine::json::{Map, Value};
use car_surface::wire::Part;
use car_ui::{controls::button::Weight, theme::Token, tree::NodeId};
use car_window::{
    data::Data,
    display::{Words, conversation, object, text, yes},
    page::{Effect, Key, View},
    prompts,
};

pub fn waiting(d: &Data) -> impl Iterator<Item = &Map> {
    d.snapshot
        .iter()
        .filter_map(|s| match &s.pending {
            Part::Got(rows) => Some(rows),
            _ => None,
        })
        .flatten()
        .map(|row| row.record().to_row())
        .filter(|r| {
            text(r, "interruption_id").is_some()
                && matches!(
                    get(r, "code"),
                    "waiting_reset"
                        | "waiting_usage"
                        | "waiting_thread"
                        | "scheduled"
                        | "failed_retryable"
                )
        })
}
pub fn affirm(s: &str) -> &str {
    s.trim_end_matches(['.', '…', ' ', '。'])
}
/// What only shows or asks: no action in flight takes these away.
pub fn free(k: Key) -> bool {
    matches!(k, "feature.logs" | "examples" | "reset.find") || k.starts_with("project.")
}
pub fn button(v: &mut View<'_>, p: NodeId, key: Key, title: &str, enabled: bool) {
    row_button(v, p, key, title, enabled, "")
}
pub fn row_button(
    v: &mut View<'_>,
    p: NodeId,
    key: Key,
    title: &str,
    enabled: bool,
    context: &str,
) {
    let style = wrap().pad(car_ui::layout::Edges {
        top: 2.,
        bottom: 8.,
        ..Default::default()
    });
    let r = if context.is_empty() {
        group(v, p, style)
    } else {
        put(
            v,
            p,
            style,
            car_ui::list::providers::ButtonContext(context.into()),
        )
    };
    let id = v.button(r, key, title, Weight::Plain);
    v.enable(id, enabled);
    if !enabled {
        v.nodes.stops.retain(|&n| n != id)
    }
}
impl Catalog {
    fn again(&self, m: &Map) -> bool {
        kept(m) && !yes(m, "send_again") && yes(m, "send_again_offered")
    }
    fn again_allowed(&self) -> bool {
        self.admits("shadow")
            && object(&self.list, "policy").is_none_or(|p| {
                !matches!(p.get("allowed"), Some(Value::Array(_)))
                    || ids(p, "allowed")
                        .iter()
                        .any(|s| s == "once_more_when_unsure")
            })
    }
    fn keep_args(&self, again: bool) -> Map {
        let mut a = self.capability();
        a.insert("keep_on".into(), again.into());
        a.insert("send_again".into(), again.into());
        if again {
            a.insert("generation".into(), self.generation());
            a.insert(
                "confirmed".into(),
                vec!["keep_on".into(), "send_again".into()].into(),
            );
        }
        a
    }
    pub fn keep(&self, v: &mut View<'_>, p: NodeId, m: &Map) {
        caption(v, p, self.w("keep_on"));
        line(
            v,
            p,
            self.w(if !kept(m) {
                "keep_on.off"
            } else if yes(m, "send_again") {
                "keep_on.again"
            } else {
                "keep_on.on"
            }),
            Token::Ink,
        );
        if !kept(m) {
            button(
                v,
                p,
                "keep",
                &self.w("keep_on.turn_on"),
                self.statement().is_some() && self.admits("armed"),
            );
        } else {
            if self.again(m) {
                button(
                    v,
                    p,
                    "again",
                    &self.w("keep_on.send_again"),
                    self.again_allowed(),
                );
            }
            button(v, p, "let.go", &self.w("keep_on.turn_off"), true);
        }
        let notice = get(m, "notice");
        if !matches!(get(m, "stored"), "" | "off")
            && (yes(m, "keep_on") || notice == "engine_changed")
        {
            prose(
                v,
                p,
                self.w(&format!("kept.{notice}")),
                Token::Accent,
                8.,
                0.,
            );
        }
    }
    pub fn waiting(&self, v: &mut View<'_>, p: NodeId, m: &Map) {
        if self.open != "send_now" || get(m, "state") != "armed" {
            return;
        }
        let panel = card(v, p, self.w("send_now.title"));
        if waiting(v.data).next().is_none() {
            line(v, panel, self.w("send_now.none"), Token::Secondary);
        }
        let words = Words {
            locale: v.locale,
            data: v.data,
        };
        let ids = waiting(v.data).map(|r| get(r, "interruption_id").to_owned());
        let seats = self.seats("send.now.", ids);
        for (r, i) in waiting(v.data).zip(seats) {
            let slot = self.bind(slot("send.now.", i), get(r, "interruption_id"));
            line(
                v,
                panel,
                format!("{} · {}", conversation(r), words.code_label(r)),
                Token::Ink,
            );
            row_button(
                v,
                panel,
                slot,
                &self.w("send_now.button"),
                true,
                &conversation(r),
            )
        }
    }
}
impl Features {
    pub fn ask(
        &mut self,
        cmd: Key,
        args: Map,
        question: String,
        accept: String,
        out: &mut Vec<Effect>,
    ) {
        if self.question.is_some() {
            return;
        }
        self.question = Some((cmd, args));
        out.push(prompts::careful(
            &self.c.locale,
            "advanced.confirm",
            question,
            affirm(&accept),
        ));
    }
    pub fn kept_action(&mut self, k: Key, d: &Data, out: &mut Vec<Effect>) {
        let c = &self.c;
        let Some(m) = c.row() else { return };
        match k {
            "keep" if !kept(m) && c.admits("armed") && c.statement().is_some() => {
                self.arm(Arm::new(c, "armed", true), d, out)
            }
            "again" if c.again(m) && c.again_allowed() => self.ask(
                "advanced-keep-on",
                c.keep_args(true),
                c.fill("confirm.send_again", "name", c.name(&c.open)),
                c.w("keep_on.send_again"),
                out,
            ),
            "let.go" if kept(m) => self.act("advanced-keep-on", c.keep_args(false), out),
            "feature.logs" => {
                if let Some(q) = c.log_query() {
                    out.push(Effect::Tool("logs", q.into()));
                }
            }
            _ if c.open == "send_now" && get(m, "state") == "armed" => {
                if let Some(id) = c.target(k).filter(|_| k.starts_with("send.now.")) {
                    let Some(row) = waiting(d).find(|r| get(r, "interruption_id") == id) else {
                        return self.tell(c.w("refused.other"), out);
                    };
                    self.ask(
                        "advanced-send-now",
                        fields([("interruption_id", id.into())]),
                        c.fill("confirm.send_now", "name", conversation(row)),
                        c.w("send_now.button"),
                        out,
                    );
                }
            }
            _ => {}
        }
    }
}
#[test]
fn policy_must_admit_both_and_releasing_needs_no_generation() {
    let mut c = Catalog::default();
    c.adopt(crate::tests::map(r#"{"done":true,"capabilities":[{"id":"example","state":"armed","keep_on":true,"send_again_offered":true}],"policy":{"allowed":["example"]}}"#));
    assert!(c.again(c.row().unwrap()));
    assert!(!c.again_allowed());
    assert_eq!(c.keep_args(false).len(), 3);
    assert_eq!(
        ids(&c.keep_args(true), "confirmed"),
        ["keep_on", "send_again"]
    );
}
