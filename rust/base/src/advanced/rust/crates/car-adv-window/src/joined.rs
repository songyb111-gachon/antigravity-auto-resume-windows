//! The extra Pending and History rows carry their own cells and explanation.
//! Keep their ids out of the recovery command path.
use crate::{lists::State, model::*};
use car_machine::json::{Map, Value};
use car_window::display::{Words, items, number, text, yes};
pub fn numeric(m: &Map, k: &str) -> bool {
    matches!(m.get(k), Some(Value::Int(_) | Value::Float(_)))
}
pub fn waiting(m: &Map) -> bool {
    matches!(get(m, "state"), "waiting" | "ready" | "held")
}
pub fn active(m: &Map) -> bool {
    matches!(get(m, "state"), "counting" | "ready" | "held")
}
impl Catalog {
    pub fn window(&self, n: i32) -> String {
        match n {
            300 | 10080 => self.w(&format!("resets.window.{n}")),
            _ => self.fill("resets.window.other", "n", n),
        }
    }
    pub fn ordinal(&self, n: i32) -> String {
        if n <= 1 {
            self.w("resets.ordinal.1")
        } else {
            self.fill("resets.ordinal.n", "n", n)
        }
    }
    pub fn rule_state(&self, m: &Map, w: &Words<'_>, short: bool) -> String {
        let state = get(m, "state");
        let why = get(m, "reason");
        let key = match state {
            _ if yes(m, "being_sent") => "being_sent",
            "held" if short => return self.w("pending.rule.held"),
            "held" if why == "window_gone" => "window_gone",
            "held" => "count_gap",
            "ready"
                if !short
                    && matches!(
                        why,
                        "ask_first"
                            | "count_unknown"
                            | "expiry_unknown"
                            | "bound"
                            | "no_method"
                            | "nothing_waiting"
                    ) =>
            {
                why
            }
            "ready" => "due",
            "counting" if !short || numeric(m, "counted") => {
                let mut s = if numeric(m, "counted") {
                    self.fill("resets.state.counting", "n", int(m, "counted"))
                        .replace("{of}", &self.embed(int(m, "ordinal")))
                } else {
                    self.w("resets.state.starting")
                };
                if !short && numeric(m, "next_reset") {
                    s += " · ";
                    s += &self.fill("resets.state.next", "time", w.when(number(m, "next_reset")));
                }
                return s;
            }
            _ if short => return self.w("queue.state.waiting"),
            "cancelled" if matches!(why, "conversation_off" | "turned_off") => why,
            "cancelled" => "by_person",
            _ if matches!(
                why,
                "spent"
                    | "nothing_to_reset"
                    | "no_credit"
                    | "lapsed"
                    | "delivered"
                    | "expired"
                    | "not_started"
                    | "unknown"
            ) =>
            {
                why
            }
            _ => "done",
        };
        self.w(&format!("resets.state.{key}"))
    }
    pub fn rule_what(&self, m: &Map, name: &str) -> String {
        let n = int(m, "ordinal");
        let kind = match get(m, "capability") {
            "reset_credit" if n == 0 => "now",
            "reset_credit" => "credit",
            _ => "message",
        };
        self.fill(
            &format!("resets.rule.{kind}"),
            "window",
            self.window(int(m, "minutes")),
        )
        .replace("{which}", &self.ordinal(n))
        .replace(
            "{often}",
            &self.w(if yes(m, "repeat") {
                "resets.repeat.every"
            } else {
                "resets.repeat.once"
            }),
        )
        .replace(
            "{ask}",
            &self.w(if yes(m, "ask_first") {
                "resets.ask.yes"
            } else {
                "resets.ask.no"
            }),
        )
        .replace("{conversation}", name)
    }
    fn prompt_when(&self, m: &Map, w: &Words<'_>) -> String {
        let time = w.clock_time(number(m, "due_at"));
        match get(m, "trigger") {
            "after_turn" => self.w("queue.when.after_turn"),
            "at_time" => self.fill("queue.at", "time", time),
            _ => self
                .fill("queue.series", "time", time)
                .replace(
                    "{every}",
                    &self.w(if get(m, "every") == "week" {
                        "queue.when.weekly"
                    } else {
                        "queue.when.daily"
                    }),
                )
                .replace("{sent}", &self.embed(int(m, "sent_count")))
                .replace("{n}", &self.embed(int(m, "occurrences"))),
        }
    }
    fn steer_note(&self, m: &Map, state: &str) -> String {
        let note = match state {
            "refused" => {
                let why = match get(m, "reason") {
                    s @ ("no_turn" | "not_held" | "no_pipe" | "held" | "expired"
                    | "conversation_off" | "turned_off") => s,
                    _ => "app_refused",
                };
                self.w(&format!("steer.reason.{why}"))
            }
            _ => self.w(&format!("steer.note.{state}")),
        };
        let words = get(m, "words").replace("\r\n", " ").replace('\n', " ");
        format!("{} {note}", self.w("steer.sent").replace("{words}", &words))
    }
}
fn joined(kind: &str, key: String, code: &str, m: &Map, cells: Vec<String>, said: String) -> Map {
    fields([
        ("row_kind", kind.into()),
        ("row_key", key.into()),
        ("code", code.into()),
        (
            "thread_id",
            m.get("thread_id").cloned().unwrap_or(Value::Null),
        ),
        ("row_source", m.clone().into()),
        (
            "row_cells",
            Value::Array(cells.into_iter().map(Value::from).collect()),
        ),
        ("row_said", said.into()),
    ])
}
impl State {
    pub fn rule(&self, m: &Map, w: &Words<'_>) -> Map {
        let c = &self.c;
        let code = if get(m, "state") == "held" {
            "exhausted"
        } else if yes(m, "being_sent") {
            "submitted"
        } else {
            "scheduled"
        };
        let n = int(m, "ordinal");
        let mut when = c.window(int(m, "minutes"));
        if n > 1 {
            when += &format!(" ({})", c.ordinal(n));
        }
        let name = text(m, "thread_id").map_or_else(|| c.name("reset_credit"), |s| self.name(s));
        let said = format!("{} · {}", c.rule_state(m, w, false), c.rule_what(m, &name));
        joined(
            "rule",
            format!("rule {}", int(m, "rule_id")),
            code,
            m,
            vec![
                name,
                c.rule_state(m, w, true),
                c.w("pending.kind.rule"),
                when,
                String::new(),
                String::new(),
            ],
            said,
        )
    }
    pub fn prompt(&self, m: &Map, w: &Words<'_>) -> Map {
        let c = &self.c;
        let (state, code) = if get(m, "reason") == "withdraw_refused" {
            ("refused", "exhausted")
        } else if get(m, "state") == "held" {
            ("held", "exhausted")
        } else if yes(m, "in_codex") {
            ("in_codex", "submitted")
        } else if yes(m, "being_sent") {
            ("being_sent", "submitted")
        } else {
            ("waiting", "scheduled")
        };
        let mode = c.w(
            if get(m, "trigger") == "after_turn" || get(m, "while_running") != "wait" {
                "scheduled.mode.queue"
            } else {
                "scheduled.mode.wait"
            },
        );
        let stands = c.w(&format!("queue.state.{state}"));
        let when = c.prompt_when(m, w);
        let mut said = format!("{stands} · {when} · {mode}");
        if waiting(m) && get(m, "reason_key") == "homes.state.other_home" {
            said += " · ";
            said += &w.s("homes.state.other_home");
        }
        let n = items(m, "images").len();
        if n > 0 {
            said += " · ";
            said += &c.fill("queue.images", "n", n);
        }
        let mut row = joined(
            "message",
            format!("prompt {}", int(m, "prompt_id")),
            code,
            m,
            vec![
                self.name(get(m, "thread_id")),
                stands,
                c.w("pending.kind.message"),
                when,
                String::new(),
                String::new(),
            ],
            said,
        );
        if get(m, "trigger") != "after_turn"
            && let Some(at) = m.get("due_at")
        {
            row.insert("eligible_at".into(), at.clone());
        }
        row
    }
    fn timed(&self, m: &Map, w: &Words<'_>, steer: bool) -> (f64, Map) {
        let c = &self.c;
        let at = number(m, if steer { "created_at" } else { "due_at" });
        let end = number(m, "finished_at");
        let (kind, key, code, stands, label, said) = if steer {
            let (state, code) = match get(m, "state") {
                "accepted" => ("accepted", "submitted"),
                "unconfirmed" => ("unconfirmed", "submission_unknown"),
                "refused" => ("refused", "failed_terminal"),
                _ => ("waiting", "scheduled"),
            };
            (
                "steer",
                format!("steer {}", int(m, "steer_id")),
                code,
                c.w(&format!("steer.state.{state}")),
                c.w("pending.kind.steer"),
                c.steer_note(m, state),
            )
        } else {
            let outcome = c.w(if get(m, "reason") == "handed_over" {
                "scheduled.state.handed_over"
            } else {
                "scheduled.state.delivered"
            });
            (
                "message_done",
                format!("done {}", int(m, "prompt_id")),
                "recovered",
                outcome.clone(),
                c.w("pending.kind.message"),
                outcome,
            )
        };
        let mut row = joined(
            kind,
            key,
            code,
            m,
            vec![
                self.name(get(m, "thread_id")),
                stands,
                label,
                c.embed(w.when(at)),
                if end > 0. || !steer {
                    c.embed(w.when(end))
                } else {
                    String::new()
                },
            ],
            said,
        );
        row.insert("detected_at".into(), Value::Float(at));
        row.insert(
            "outcome_at".into(),
            if end > 0. {
                Value::Float(end)
            } else {
                Value::Null
            },
        );
        (if steer { at } else { end }, row)
    }
    pub fn rebuild(&mut self, d: &car_window::data::Data) {
        let w = Words {
            locale: &self.c.locale,
            data: d,
        };
        let mut pending: Vec<_> = maps(&self.resets, "rules")
            .filter(|m| active(m))
            .map(|m| self.rule(m, &w))
            .collect();
        pending.extend(
            maps(&self.prompts, "prompts")
                .filter(|m| waiting(m))
                .map(|m| self.prompt(m, &w)),
        );
        let mut history: Vec<_> = maps(&self.prompts, "prompts")
            .filter(|m| yes(m, "completed"))
            .map(|m| self.timed(m, &w, false))
            .chain(maps(&self.prompts, "steers").map(|m| self.timed(m, &w, true)))
            .collect();
        history.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.history = history.into_iter().map(|(_, m)| m).collect();
        self.pending = pending;
    }
}

#[test]
fn another_home_is_named_only_on_the_affected_waiting_message() {
    let state = State::default();
    let data = car_window::data::Data::new();
    let w = Words {
        locale: "en",
        data: &data,
    };
    let mut row = fields([("state", "waiting".into()), ("prompt_id", 1.into())]);
    let ordinary = state.prompt(&row, &w);
    let reason = w.s("homes.state.other_home");
    assert!(!reason.is_empty());
    assert!(!get(&ordinary, "row_said").contains(&reason));
    for field in ["gate_reason", "reason"] {
        row.insert(field.into(), "other_home".into());
    }
    row.insert("reason_key".into(), "homes.state.other_home".into());
    let held = state.prompt(&row, &w);
    assert!(get(&held, "row_said").contains(&reason));
}
