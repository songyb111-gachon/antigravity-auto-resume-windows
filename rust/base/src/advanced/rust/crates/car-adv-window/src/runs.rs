use crate::{frame::*, keep_on::row_button, model::*, page::Features};
use car_machine::json::Map;
use car_surface::wire::Part;
use car_ui::{theme::Token, tree::NodeId};
use car_window::{
    data::Data,
    display::{Words, conversation, items, number, object, text, yes},
    page::{Effect, Key, View},
};
pub const RUNS: [Key; 3] = ["headless_run", "compact_continue", "model_fallback"];
impl Catalog {
    pub fn decorate(&self, status: &Map, row: &Map, pending: bool, cells: &mut [String]) {
        let Some(id) = text(row, "interruption_id") else {
            return;
        };
        if cells.len() < 2 || self.words.is_empty() {
            return;
        }
        let listed = |k: &str| items(status, k).iter().any(|v| string(v) == Some(id));
        if let Some(kind @ ("cli" | "ide" | "agent_host")) =
            object(status, "kinds").and_then(|m| text(m, id))
        {
            cells[0] += " · ";
            cells[0] += &self.w(&format!("row.kind.{kind}"));
        }
        if pending
            && let Some(key) = ["agent_host_wait", "agent_host_held", "vscode_required"]
                .into_iter()
                .find(|k| listed(k))
        {
            cells[1] = self.w(&format!("row.{key}"));
        }
        for (flag, key, applies) in [
            ("compacting", "compact", pending),
            ("model_not_restored", "model_not_restored", true),
            ("silent", "silent", !pending),
        ] {
            if applies && listed(flag) {
                cells[1] += " · ";
                cells[1] += &self.w(&format!("row.{key}"))
            }
        }
    }
    pub fn goals(&self, d: &Data, m: &Map) -> Vec<String> {
        let mut lines = vec![];
        if yes(m, "unreadable") {
            lines.push(self.w("diagnostics.goal_tries.unreadable"))
        }
        for r in maps(m, "engines") {
            let Some(engine) = text(r, "engine") else {
                continue;
            };
            let last = get(r, "last");
            if !matches!(last, "worked" | "did_not" | "unknown") {
                continue;
            }
            let t = number(r, "last_at");
            let when = if t > 0. {
                self.embed(
                    Words {
                        locale: &self.locale,
                        data: d,
                    }
                    .clock_time(t),
                )
            } else {
                "-".into()
            };
            let mut s = self
                .fill("diagnostics.goal_tries.row", "engine", engine)
                .replace(
                    "{last}",
                    &self.embed(self.w(&format!("diagnostics.goal_tries.last.{last}"))),
                )
                .replace("{when}", &when);
            for key in ["worked", "did_not", "unknown"] {
                s = s.replace(&format!("{{{key}}}"), &self.embed(int(r, key)))
            }
            lines.push(s)
        }
        lines
    }
    pub fn runs<'a>(&'a self, d: &'a Data) -> impl Iterator<Item = &'a Map> {
        crate::status::status(d)
            .into_iter()
            .flat_map(|a| maps(a, "runs"))
            .filter(|m| get(m, "capability") == self.open && text(m, "interruption_id").is_some())
    }
    pub fn run_name(&self, d: &Data, id: &str) -> String {
        d.snapshot
            .as_ref()
            .and_then(|s| match &s.pending {
                Part::Got(rows) => rows
                    .iter()
                    .map(|r| r.record().to_row())
                    .find(|r| text(r, "interruption_id") == Some(id))
                    .map(conversation),
                _ => None,
            })
            .unwrap_or_else(|| self.w("runs.conversation"))
    }
    pub fn runs_card(&self, v: &mut View<'_>, p: NodeId, m: &Map) {
        if !RUNS.contains(&self.open.as_str()) || matches!(get(m, "stored"), "" | "off") {
            return;
        }
        let panel = card(v, p, self.w("runs.title"));
        let mut runs = self.runs(v.data).peekable();
        if runs.peek().is_none() {
            line(v, panel, self.w("runs.none"), Token::Secondary)
        }
        let ids = self
            .runs(v.data)
            .map(|r| get(r, "interruption_id").to_owned());
        let seats = self.seats("run.stop.", ids);
        for (r, index) in runs.zip(seats) {
            let id = get(r, "interruption_id");
            let name = self.run_name(v.data, id);
            let until = Words {
                locale: v.locale,
                data: v.data,
            }
            .clock_time(number(r, "ends_by"));
            line(
                v,
                panel,
                format!("{} · {}", name, self.fill("runs.until", "time", until)),
                Token::Ink,
            );
            if yes(r, "stopping") {
                line(v, panel, self.w("runs.stopping"), Token::Secondary)
            } else {
                let k = self.bind(slot("run.stop.", index), id);
                row_button(v, panel, k, &self.w("runs.stop"), true, &name)
            }
        }
    }
}
impl Features {
    pub fn stop_run(&mut self, k: Key, d: &Data, out: &mut Vec<Effect>) {
        let Some(id) = self.c.target(k).filter(|_| k.starts_with("run.stop.")) else {
            return;
        };
        let c = &self.c;
        if !RUNS.contains(&c.open.as_str())
            || c.row()
                .is_none_or(|r| matches!(get(r, "stored"), "" | "off"))
        {
            return;
        }
        let Some(r) = c
            .runs(d)
            .find(|m| get(m, "interruption_id") == id && !yes(m, "stopping"))
        else {
            return self.tell(c.w("refused.other"), out);
        };
        self.ask(
            "advanced-headless-stop",
            fields([("interruption_id", get(r, "interruption_id").into())]),
            c.w("confirm.run_stop"),
            c.w("runs.stop"),
            out,
        )
    }
}
