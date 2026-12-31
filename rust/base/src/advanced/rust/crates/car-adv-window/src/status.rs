//! SnapshotApplied lines for Pending, the head of a capability and Diagnostics.
use crate::{Advanced, frame::*, model::*};
use car_machine::json::{Map, Value};
use car_surface::wire::{Dashboard, Part};
use car_ui::{theme::Token, tree::NodeId};
use car_window::{
    data::Data,
    display::{Words, number, object, text, yes},
    page::{Page, View},
    pages::PageSpec,
};

pub fn status(d: &Data) -> Option<&Map> {
    object(d.dashboard_status()?.as_map(), "advanced")
}
fn advanced(s: &Dashboard) -> Option<&Map> {
    match &s.status {
        Part::Got(s) => object(s.as_map(), "advanced"),
        _ => None,
    }
}
pub fn digits(n: i64) -> String {
    crate::figures::Numbers::user().count(n)
}
impl Advanced {
    pub fn applied(&self, data: Option<&Dashboard>) {
        if let Some(s) = data {
            self.early
                .replace(advanced(s).and_then(|a| object(a, "early_check")).cloned());
        }
    }
}
fn time(c: &Catalog, d: &Data, n: f64) -> String {
    Words {
        locale: &c.locale,
        data: d,
    }
    .clock_time(n)
}
fn numeric(m: &Map, k: &str) -> bool {
    matches!(m.get(k), Some(Value::Int(_) | Value::Float(_)))
}
impl Catalog {
    pub fn early_text(&self, m: &Map) -> String {
        if !numeric(m, "checked_at") {
            return self.w("early.none");
        }
        let d = crate::figures::today();
        let at = time(self, &d, number(m, "checked_at"));
        let key = match get(m, "read") {
            "available" if yes(m, "lifted") => "early.lifted",
            "available" => {
                let confirm = if numeric(m, "confirm_at") {
                    time(self, &d, number(m, "confirm_at"))
                } else {
                    at.clone()
                };
                return self
                    .fill("early.available_first", "time", at)
                    .replace("{confirm}", &self.embed(confirm));
            }
            "still_limited" => "early.limited",
            "unknown" => "early.unknown",
            _ => "early.not_read",
        };
        self.fill(key, "time", at)
    }
    pub fn log_query(&self) -> Option<&'static str> {
        match self.open.as_str() {
            "window_anchor" => Some("window anchor"),
            "power_after_tasks" => Some("power action"),
            "idle_update_check" => Some("weekly update check"),
            _ => None,
        }
    }
    pub fn anchor(&self, v: &mut View<'_>, p: NodeId, m: &Map) {
        for (s, token) in self.anchor_lines(v.data, m) {
            line(v, p, s, token)
        }
    }
    pub fn anchor_lines(&self, d: &Data, m: &Map) -> Vec<(String, Token)> {
        let mut lines = vec![];
        let a = status(d);
        let details = a.and_then(|a| object(a, &self.open));
        if self.open == "crash_restart"
            && details.is_some_and(|m| text(m, "unsupervised").is_some())
        {
            lines.push((self.w("crash.unsupervised"), Token::Accent));
        }
        if self.open != "window_anchor" {
            return lines;
        }
        let at = |k: &str| details.map_or(0., |a| number(a, k));
        if at("fixed_at") > d.now {
            let s = self.fill("anchor.fixed", "time", time(self, d, at("fixed_at")));
            lines.push((s, Token::Ink));
        }
        if let Some(last) = a.and_then(|a| object(a, "window_anchor_last"))
            && number(last, "at") > 0.
        {
            let result = match get(last, "result") {
                s @ ("fixed" | "unfixed" | "failed" | "timed_out") => s,
                _ => "started",
            };
            let mut s = self.fill(
                &format!("anchor.last.{result}"),
                "time",
                time(self, d, number(last, "at")),
            );
            let [input, output] = ["input_tokens", "output_tokens"].map(|k| number(last, k) as i64);
            if result != "started" && input > 0 && output > 0 {
                s.push(' ');
                s.push_str(
                    &self
                        .fill("anchor.last.tokens", "input", digits(input))
                        .replace("{output}", &self.embed(digits(output))),
                );
            }
            lines.push((s, Token::Ink));
        }
        if at("retry_until") > d.now {
            let s = self.fill("anchor.retrying", "time", time(self, d, at("retry_until")));
            lines.push((s, Token::Ink));
        } else if details.is_some_and(|m| numeric(m, "stopped_at")) {
            lines.push((self.w("anchor.stopped"), Token::Ink));
        }
        if needs_occasion(m) {
            lines.push((self.w("anchor.needs_occasion"), Token::Accent));
        }
        lines
    }
    fn proof(&self, d: &Data, m: &Map) -> Vec<String> {
        let mut lines = vec![];
        if m.get("readable") == Some(&Value::Bool(false)) {
            lines.push(self.w("diagnostics.local_proof.unreadable"));
        }
        for entry in maps(m, "capabilities") {
            let Some(id) = text(entry, "capability") else {
                continue;
            };
            let last = match get(entry, "last") {
                "verified" => "worked",
                "contradicted" => "did_not",
                "unknown" => "unknown",
                _ => {
                    lines.push(self.fill(
                        "diagnostics.local_proof.none_yet",
                        "feature",
                        self.name(id),
                    ));
                    continue;
                }
            };
            let at = number(entry, "last_at");
            let mut s = self
                .fill("diagnostics.local_proof.row", "feature", self.name(id))
                .replace(
                    "{last}",
                    &self.embed(self.w(&format!("diagnostics.goal_tries.last.{last}"))),
                )
                .replace(
                    "{when}",
                    &if at > 0. {
                        self.embed(time(self, d, at))
                    } else {
                        "-".into()
                    },
                );
            for (name, key) in [
                ("worked", "verified"),
                ("did_not", "contradicted"),
                ("unknown", "unknown"),
            ] {
                s = s.replace(&format!("{{{name}}}"), &self.embed(int(entry, key)));
            }
            lines.push(s);
        }
        lines
    }
}
fn needs_occasion(m: &Map) -> bool {
    get(m, "state") == "armed"
        && maps(m, "options").any(|o| get(o, "key").starts_with("anchor_at_"))
        && !maps(m, "options")
            .any(|o| get(o, "key").starts_with("anchor_at_") && int(o, "value") >= 2)
        && maps(m, "options").any(|o| get(o, "key") == "anchor_after_reset" && int(o, "value") == 2)
}
struct Proof;
pub const PROOF: PageSpec = PageSpec {
    name: "local.proof",
    tab: "",
    create: || Box::new(Proof),
};
impl Page for Proof {
    fn build(&mut self, v: &mut View<'_>) {
        let Some(status) = status(v.data) else {
            return;
        };
        let Some(words) = v.plug.catalog() else {
            return;
        };
        let c = Catalog {
            locale: v.locale.into(),
            words,
            ..Default::default()
        };
        if let Some(goals) = object(status, "goal_tries") {
            let lines = c.goals(v.data, goals);
            if !lines.is_empty() {
                let p = card(v, v.host, c.w("diagnostics.goal_tries.title"));
                for s in lines {
                    line(v, p, s, Token::Ink)
                }
            }
        }
        let Some(m) = object(status, "local_proof") else {
            return;
        };
        let lines = c.proof(v.data, m);
        if lines.is_empty() {
            return;
        }
        let p = card(v, v.host, c.w("diagnostics.local_proof.title"));
        for s in lines {
            line(v, p, s, Token::Ink);
        }
    }
}
#[test]
fn only_explicit_off_and_no_time_need_an_occasion() {
    use crate::tests::map;
    for (n, expected) in [("null", false), ("2", true), ("1", false)] {
        let m=map(&r#"{"state":"armed","options":[{"key":"anchor_at_1","value":1},{"key":"anchor_after_reset","value":N}]}"#.replace("N",n));
        assert_eq!(needs_occasion(&m), expected);
    }
}
#[test]
fn proof_retains_unreadable_and_early_needs_two_readings() {
    let c = Catalog {
        words: crate::tests::english(),
        locale: "en".into(),
        ..Default::default()
    };
    let lines=c.proof(&Data::default(),&crate::tests::map(r#"{"readable":false,"capabilities":[{"capability":"example"},{"capability":"test","last":"verified","verified":3}]}"#));
    assert_eq!(lines.len(), 3);
    assert!(lines[2].contains('3'));
    assert_eq!(c.early_text(&Map::new()), c.w("early.none"));
    assert_ne!(
        c.early_text(&crate::tests::map(
            r#"{"read":"available","checked_at":100}"#
        )),
        c.early_text(&crate::tests::map(
            r#"{"read":"available","checked_at":100,"lifted":true}"#
        ))
    );
}
