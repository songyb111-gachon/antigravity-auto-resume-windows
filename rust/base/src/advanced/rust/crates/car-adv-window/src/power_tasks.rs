use crate::{
    frame::*,
    keep_on::button,
    model::*,
    options::{named, row},
    page::Features,
    switch::Toggle,
};
use car_machine::json::{Map, Value};
use car_ui::{chrome::Spoken, controls::check::Check, layout::Style, theme::Token, tree::NodeId};
use car_window::{
    bridge::Mode,
    data::Read,
    display::{Words, number, object, text, yes},
    page::{Effect, Key, View},
};
fn running(m: &Map) -> impl Iterator<Item = &Map> {
    maps(m, "running").filter(|r| text(r, "thread_id").is_some())
}
fn identity(row: &Map) -> String {
    format!("{}/{}", get(row, "thread_id"), get(row, "turn_id"))
}
fn action(m: &Map) -> Key {
    match get(m, "action") {
        "hibernate" => "hibernate",
        "shut_down" => "shut_down",
        _ => "sleep",
    }
}
fn last(c: &Catalog, w: &Words<'_>, m: &Map) -> String {
    let time = w.clock_time(number(m, "at"));
    let key = match get(m, "result") {
        "not_met" => return c.fill("powertasks.last.not_met", "time", time),
        "done" => format!("power.last.done.{}", action(m)),
        k @ ("failed" | "skipped" | "stale" | "lapsed" | "unavailable") => {
            format!("power.last.{k}")
        }
        _ => return String::new(),
    };
    w.field(&key, "time", time)
}
fn state(w: &Words<'_>, armed: &Map, shown: Option<&Map>) -> String {
    let a = action(armed);
    if let Some(m) = shown {
        let t = number(m, "grace_until");
        match get(m, "phase") {
            "grace" if t > 0. => {
                return w.field(&format!("power.state.grace.{a}"), "time", w.clock_time(t));
            }
            "waiting" => {
                return w
                    .data
                    .lookup(w.locale, &format!("power.wait.{}", get(m, "waiting_for")))
                    .unwrap_or_default();
            }
            _ => {}
        }
    }
    w.s(&format!("power.state.tasks.{a}"))
}
impl Features {
    fn task_name(&self, m: &Map, r: &Map) -> String {
        running(m)
            .find(|a| get(a, "thread_id") == get(r, "thread_id"))
            .and_then(|a| text(a, "name"))
            .filter(|s| !s.is_empty())
            .map_or_else(|| self.name_for(r), str::to_owned)
    }
    pub fn power_card(&self, v: &mut View<'_>, p: NodeId, r: &Map) {
        let c = &self.c;
        let Some(m) = c
            .cards
            .get("advanced-power-tasks")
            .filter(|_| c.open == "power_after_tasks" && standing(r))
        else {
            return;
        };
        let panel = card(v, p, c.w("powertasks.title"));
        let w = Words {
            locale: v.locale,
            data: v.data,
        };
        let view = v
            .data
            .dashboard_status()
            .and_then(|s| object(s.as_map(), "power_action"));
        let last = view
            .and_then(|a| object(a, "last"))
            .map(|m| last(c, &w, m))
            .unwrap_or_default();
        if let Some(armed) = object(m, "armed") {
            for task in maps(armed, "tasks") {
                let end = match get(task, "end") {
                    k @ ("running" | "completed" | "failed" | "interrupted") => k,
                    _ => "unknown",
                };
                let s = c
                    .fill("powertasks.line", "conversation", self.task_name(m, task))
                    .replace("{end}", &c.w(&format!("powertasks.end.{end}")));
                line(v, panel, s, Token::Ink)
            }
            let state = state(&w, armed, view.and_then(|a| object(a, "shown")));
            if !state.is_empty() {
                line(v, panel, state, Token::Secondary)
            }
            if !last.is_empty() {
                line(v, panel, last, Token::Secondary)
            }
            button(v, panel, "tasks.off", &c.w("powertasks.off"), true);
            return;
        }
        line(v, panel, c.w("powertasks.help"), Token::Secondary);
        if !last.is_empty() {
            line(v, panel, last, Token::Secondary)
        }
        let draft = &self.draft;
        let ids = running(m).map(|t| get(t, "thread_id").to_owned());
        let seats = c.seats("task.pick.", ids);
        for (t, i) in running(m).zip(seats) {
            let slot = c.bind(slot("task.pick.", i), identity(t));
            let check = Check::new(self.task_name(m, t), draft.ticks.contains(&identity(t)));
            let id = put(v, panel, Style::default(), Spoken(check));
            named(v, slot, id)
        }
        if running(m).next().is_none() {
            line(v, panel, c.w("powertasks.none"), Token::Secondary)
        }
        for (k, on) in [
            ("powertasks.failed", draft.failed),
            ("powertasks.interrupted", draft.interrupted),
        ] {
            let title = c.w(k);
            let pair = row(v, panel, &title);
            let id = put(v, pair, Style::default(), Toggle::new(title, on));
            named(v, k, id)
        }
        let options = v.data.results.get(&Read::Power);
        let actions = ["sleep", "hibernate", "shut_down"]
            .into_iter()
            .filter(|a| {
                options.is_none_or(|m| {
                    !m.contains_key("actions")
                        || maps(m, "actions").any(|r| get(r, "value") == *a && yes(r, "available"))
                })
            })
            .map(|a| (a.into(), v.word(&format!("power.action.{a}"))))
            .collect();
        draft.combo(
            v,
            panel,
            "powertasks.action",
            v.word("power.field.action"),
            actions,
            200.,
        );
        draft.combo(
            v,
            panel,
            "powertasks.grace",
            v.word("power.field.grace"),
            [2, 5, 10, 15, 30]
                .map(|n| (n.to_string(), w.field("time.minutes", "n", n)))
                .to_vec(),
            120.,
        );
        let enabled = running(m).any(|r| draft.ticks.contains(&identity(r)))
            && !draft.get("powertasks.action").is_empty();
        button(v, panel, "tasks.arm", &c.w("powertasks.button"), enabled)
    }
    pub fn power_action(&mut self, k: Key, out: &mut Vec<Effect>) {
        let c = &self.c;
        let Some(m) = c
            .cards
            .get("advanced-power-tasks")
            .filter(|_| c.open == "power_after_tasks")
        else {
            return;
        };
        if object(m, "armed").is_some() {
            if k == "tasks.off" {
                let mut e = call("power-disarm", Map::new(), true);
                if let Effect::Call(_, c, _) = &mut e {
                    c.mode = Mode::Normal
                }
                out.push(e);
            }
            return;
        }
        let draft = &mut self.draft;
        match k {
            "powertasks.failed" => draft.failed = !draft.failed,
            "powertasks.interrupted" => draft.interrupted = !draft.interrupted,
            "tasks.arm" => {
                let threads: Vec<Value> = running(m)
                    .filter(|r| draft.ticks.contains(&identity(r)) && !get(r, "turn_id").is_empty())
                    .map(|r| {
                        Value::Object(fields([
                            ("thread_id", get(r, "thread_id").into()),
                            ("turn_id", get(r, "turn_id").into()),
                        ]))
                    })
                    .collect();
                let action = draft.get("powertasks.action");
                let Ok(grace @ (2 | 5 | 10 | 15 | 30)) =
                    draft.get("powertasks.grace").parse::<i32>()
                else {
                    return;
                };
                if threads.is_empty()
                    || !matches!(action.as_str(), "sleep" | "hibernate" | "shut_down")
                {
                    return;
                }
                let mut q = c
                    .fill("confirm.power_after_tasks", "n", threads.len())
                    .replace("{action}", &c.embed(draft.label("powertasks.action")))
                    .replace("{grace}", &c.embed(draft.label("powertasks.grace")));
                if action == "shut_down" {
                    q += "\n\n";
                    q += &car_window::hero::word(&c.locale, "power.confirm.shut_down")
                }
                let args = fields([
                    ("threads", threads.into()),
                    ("action", action.into()),
                    ("grace_minutes", grace.into()),
                    ("failed", draft.failed.into()),
                    ("interrupted", draft.interrupted.into()),
                    ("generation", c.generation()),
                ]);
                return self.ask(
                    "advanced-power-tasks-arm",
                    args,
                    q,
                    c.w("powertasks.button"),
                    out,
                );
            }
            _ => {
                let Some(id) = c.target(k).filter(|_| k.starts_with("task.pick.")) else {
                    return;
                };
                if !running(m).any(|t| identity(t) == id) {
                    return self.tell(c.w("refused.choice"), out);
                }
                let id = id.as_str();
                if !draft.ticks.remove(id) {
                    draft.ticks.insert(id.into());
                }
            }
        }
        out.push(Effect::Rebuild)
    }
}

#[test]
fn last_offered_task_is_selectable_and_disappearing_rows_cannot_be_armed() {
    let mut f = Features::default();
    f.c.open = "power_after_tasks".into();
    let rows = (0..200)
        .map(|i| {
            Value::from(fields([
                ("thread_id", format!("task-{i}").into()),
                ("turn_id", "turn".into()),
            ]))
        })
        .collect();
    let key = "advanced-power-tasks";
    f.c.cards
        .insert(key, fields([("running", Value::Array(rows))]));
    let mut out = vec![];
    f.c.adopt(crate::tests::map(
        r#"{"done":true,"capabilities":[{"id":"power_after_tasks","state":"armed"}]}"#,
    ));
    crate::work_tests::draw(&mut f, &Default::default());
    f.power_action("task.pick.199", &mut out);
    assert!(f.draft.ticks.contains("task-199/turn"));
    f.c.cards.insert(key, Map::new());
    f.draft
        .select("powertasks.action", ("sleep".into(), "A".into()));
    f.draft.select("powertasks.grace", ("2".into(), "B".into()));
    out.clear();
    f.power_action("tasks.arm", &mut out);
    assert!(out.is_empty());
}
