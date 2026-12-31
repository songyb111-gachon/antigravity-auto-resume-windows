use crate::{
    dropdown,
    frame::*,
    model::*,
    options::{edit, named, numeric, row},
    page::Features,
};
use car_machine::json::{Map, Value};
use car_ui::{
    controls::button::Weight,
    edit::{Kind, TextField},
    theme::Token,
    tree::NodeId,
};
use car_window::{
    display::yes,
    page::{Effect, Key, View},
};
const KINDS: [Key; 5] = [
    "network_transient",
    "timeout",
    "rate_limit_transient",
    "server_5xx",
    "stream_interrupted",
];

fn reason(v: &View<'_>, k: &str) -> String {
    v.data
        .lookup(v.locale, &format!("reason.{k}"))
        .unwrap_or_else(|| k.into())
}
fn choice(
    v: &mut View<'_>,
    p: NodeId,
    key: Key,
    title: String,
    options: Vec<(String, String)>,
    selected: &str,
) {
    let r = row(v, p, &title);
    let id = dropdown::add(
        v.tree,
        r,
        v.measure,
        v.locale,
        dropdown::Pick {
            title,
            options,
            selected,
            live: true,
            width: Some(200.),
        },
    )
    .0;
    if key == "rule.sampled"
        && let Some(field) = v.tree.get::<dropdown::Field>(id)
    {
        field.combo.borrow_mut().select(None);
    }
    named(v, key, id)
}
impl Features {
    pub fn rules(&self, v: &mut View<'_>, p: NodeId, m: &Map) {
        let c = &self.c;
        if yes(m, "rules_editor")
            && let Some(data) = c.cards.get("advanced-rules")
        {
            let group_id = card(v, p, c.w("rules"));
            let count = maps(data, "rules").count();
            if count == 0 {
                line(v, group_id, c.w("rules.none"), Token::Secondary);
            }
            let rules = maps(data, "rules").map(|r| int(r, "rule").to_string());
            let seats = c.seats("remove.", rules);
            for (r, i) in maps(data, "rules").zip(seats) {
                let slot = c.bind(slot("remove.", i), int(r, "rule"));
                let status = match (
                    r.get("status_from").and_then(numeric),
                    r.get("status_to").and_then(numeric),
                ) {
                    (Some(a), Some(b)) => format!("{a}–{b}"),
                    _ => c.w("rule.any_status"),
                };
                line(
                    v,
                    group_id,
                    format!(
                        "{} · {} · {} · {}: {}",
                        get(r, "tag"),
                        status,
                        reason(v, get(r, "category")),
                        c.w("rule.hits"),
                        int(r, "hits")
                    ),
                    Token::Ink,
                );
                if yes(r, "known") {
                    line(v, group_id, c.w("rule.known"), Token::Accent);
                }
                let buttons = put(
                    v,
                    group_id,
                    wrap(),
                    car_ui::list::providers::ButtonContext(get(r, "tag").into()),
                );
                v.button(buttons, slot, &c.w("rule.remove"), Weight::Plain);
            }
            if count >= int(data, "limit").max(1) as usize {
                line(v, group_id, c.w("rules.full"), Token::Secondary);
            } else {
                caption(v, group_id, c.w("rule.add"));
                let title = c.w("rule.code");
                let r = row(v, group_id, &title);
                edit(
                    v,
                    r,
                    "rule.tag",
                    self.fields.field("rule.tag", &title, Kind::Line, 64, ""),
                    200.,
                );
                let tags = ids(data, "tags");
                if !tags.is_empty() {
                    choice(
                        v,
                        group_id,
                        "rule.sampled",
                        c.w("rule.sampled"),
                        tags.into_iter().map(|s| (s.clone(), s)).collect(),
                        self.fields.value("rule.tag"),
                    )
                }
                let title = c.w("rule.status");
                let r = row(v, group_id, &title);
                for k in ["rule.from", "rule.to"] {
                    if k == "rule.to" {
                        line(v, r, "–".into(), Token::Secondary);
                    }
                    edit(
                        v,
                        r,
                        k,
                        self.fields.field(k, &title, Kind::Line, 3, ""),
                        60.,
                    );
                }
                choice(
                    v,
                    group_id,
                    "rule.kind",
                    c.w("rule.kind"),
                    KINDS
                        .iter()
                        .map(|k| (k.to_string(), reason(v, k)))
                        .collect(),
                    KINDS[self.rule_kind],
                );
                let buttons = group(v, group_id, wrap());
                v.button(buttons, "rule.add", &c.w("rule.add"), Weight::Plain);
            }
        }
        if yes(m, "samples")
            && let Some(data) = c.cards.get("advanced-samples")
        {
            let panel = card(v, p, c.w("samples"));
            if maps(data, "samples").next().is_none() {
                line(v, panel, c.w("samples.none"), Token::Secondary)
            }
            for sample in maps(data, "samples") {
                let status = sample
                    .get("status")
                    .and_then(numeric)
                    .map_or_else(|| "-".into(), |n| n.to_string());
                let tag = car_window::display::text(sample, "tag")
                    .map_or_else(|| c.w("sample.no_code"), String::from);
                line(
                    v,
                    panel,
                    format!(
                        "{}: {} · {}: {} · {}: {}",
                        c.w("sample.code"),
                        tag,
                        c.w("sample.status"),
                        status,
                        c.w("sample.count"),
                        int(sample, "count")
                    ),
                    Token::Ink,
                );
            }
        }
    }
    pub fn pick_rule(&mut self, key: Key, i: usize, tag: &str) {
        if key == "rule.kind" && i < KINDS.len() {
            self.rule_kind = i;
        }
        if key == "rule.sampled" {
            let mut e = self
                .fields
                .field("rule.tag", &self.c.w("rule.code"), Kind::Line, 64, "");
            e.load(tag);
            self.fields.edits.insert("rule.tag", e);
        }
    }
    pub fn rule_action(&mut self, k: Key, out: &mut Vec<Effect>) {
        let Some(r) = self.c.cards.get("advanced-rules") else {
            return;
        };
        if let Some(id) = self.c.target(k).filter(|_| k.starts_with("remove.")) {
            let Some(rule) = maps(r, "rules").find(|r| int(r, "rule").to_string() == id) else {
                return self.tell(self.c.w("refused.choice"), out);
            };
            let args = fields([
                ("rule", int(rule, "rule").into()),
                ("generation", self.c.generation()),
            ]);
            self.act("advanced-rule-remove", args, out)
        } else if k == "rule.add" {
            match self.rule_args() {
                Ok(args) => self.act("advanced-rule-add", args, out),
                Err(key) => self.tell(self.c.w(key), out),
            }
        }
    }
    pub fn rule_args(&self) -> Result<Map, Key> {
        let val = |k| self.fields.value(k).trim();
        let tag = val("rule.tag");
        if !(1..=64).contains(&tag.len())
            || !tag.as_bytes()[0].is_ascii_alphabetic()
            || !tag.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return Err("refused.rule_shape");
        }
        let range = !val("rule.from").is_empty() || !val("rule.to").is_empty();
        let status = |k| {
            if !range {
                Ok(Value::Null)
            } else {
                val(k)
                    .parse::<i32>()
                    .ok()
                    .filter(|_| val(k).bytes().all(|b| b.is_ascii_digit()))
                    .map(Value::from)
                    .ok_or("refused.rule_range")
            }
        };
        Ok(fields([
            ("tag", tag.into()),
            ("status_from", status("rule.from")?),
            ("status_to", status("rule.to")?),
            ("category", KINDS[self.rule_kind].into()),
            ("generation", self.c.generation()),
        ]))
    }
}
