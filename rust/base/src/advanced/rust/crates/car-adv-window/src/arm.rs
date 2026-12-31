//! Confirmation is an immutable copy of exactly what was shown, including dependencies.
use crate::model::*;
use car_machine::json::{Map, Value};
use car_ui::{
    chrome::Spoken,
    clock::Clock,
    controls::{Ability, Control, button::Weight, check::Check},
    dialog::{self, Dialog, Prompt},
};
use car_window::{
    data::Data,
    display::{Words, number, object, text},
    page::{Ask, Effect, Key},
    prompts,
};

const GAP: &str = "\r\n\r\n";

fn warnings(m: &Map) -> impl Iterator<Item = &Map> {
    object(m, "warnings")
        .into_iter()
        .flat_map(|w| maps(w, "items"))
}
pub fn failed(m: &Map) -> bool {
    warnings(m).any(|w| get(w, "warning") == "failed_here")
}
fn proof(s: &Map, state: Option<(Key, Value)>) -> Map {
    let mut m = fields([("capability", get(s, "capability").into())]);
    if let Some((state, _)) = &state {
        m.insert("state".into(), (*state).into());
    }
    m.insert("revision".into(), int(s, "revision").into());
    if let Some((_, generation)) = state {
        m.insert("generation".into(), generation);
    }
    m.insert(
        "engine_version".into(),
        text(s, "engine_version")
            .map(Value::from)
            .unwrap_or(Value::Null),
    );
    m.insert(
        "warnings".into(),
        Value::Array(
            warnings(s)
                .filter_map(|w| text(w, "warning").map(Value::from))
                .collect(),
        ),
    );
    m
}

#[derive(Clone)]
pub struct Arm {
    pub id: String,
    pub state: Key,
    pub keep: bool,
    pub round: u8,
}
impl Arm {
    pub fn new(c: &Catalog, state: Key, keep: bool) -> Self {
        Self {
            id: c.open.clone(),
            state,
            keep,
            round: 0,
        }
    }
    pub fn needs(&self, c: &Catalog) -> Vec<String> {
        if self.state == "armed"
            && let Some(m) = c.row()
        {
            ids(m, "requires_off")
        } else {
            vec![]
        }
    }
    pub fn question(&self, c: &Catalog, d: &Data) -> Result<Confirmation, String> {
        if c.open != self.id || d.busy.waiting() {
            return Err(c.w("refused.changed"));
        }
        let s = c
            .statement()
            .filter(|_| c.row().is_some())
            .ok_or_else(|| c.w("refused.unread"))?;
        if !c.admits(self.state) {
            return Err(c.w(c.policy().unwrap()));
        }
        let name = c.name(&self.id);
        let on = self.state == "armed";
        let needs = self.needs(c);
        let mut args = proof(s, Some((self.state, c.generation())));
        let mut body = c.fill(
            if on { "confirm.on" } else { "confirm.watch" },
            "name",
            &name,
        );
        if self.round > 0 {
            body = format!("{}{GAP}{body}", c.w("confirm.changed"));
        }
        if !needs.is_empty() {
            body.push_str(GAP);
            body.push_str(&c.fill("confirm.requires", "names", c.names(&needs)));
        }
        c.append(&mut body, on, s, d);
        let mut also = vec![];
        for id in &needs {
            let other = c.statements.get(id).ok_or_else(|| c.w("refused.unread"))?;
            also.push(Value::Object(proof(other, None)));
            body.push_str(GAP);
            body.push_str(&c.fill("confirm.requirement", "name", c.name(id)));
            c.append(&mut body, on, other, d);
        }
        if !also.is_empty() {
            args.insert("also".into(), also.into());
        }
        let mut choice = None;
        if self.keep {
            body = format!("{}{GAP}{body}", c.fill("confirm.keep_on", "name", name));
        } else if on {
            let enabled = !failed(s);
            let with_line = |key: &str| {
                let mut line = c.w(key);
                if !needs.is_empty() {
                    line.push(' ');
                    line.push_str(&c.w("confirm.keep_needs"));
                }
                let mut q = body.clone();
                q.insert_str(q.find(GAP).unwrap_or(q.len()), &format!("{GAP}{line}"));
                q
            };
            let checked = with_line(if enabled {
                "confirm.keep_choice"
            } else {
                "confirm.keep_failed_here"
            });
            body = if enabled {
                with_line("confirm.keep_choice_off")
            } else {
                checked.clone()
            };
            choice = Some((enabled, checked));
        }
        let affirm = if self.keep {
            c.w("keep_on.turn_on")
                .trim_end_matches(['.', '…', ' ', '。'])
                .to_owned()
        } else if on {
            c.w("turn_on")
        } else {
            c.w("watch")
        };
        Ok(Confirmation {
            arm: self.clone(),
            body,
            choice,
            args,
            affirm,
            needs,
        })
    }
}
pub struct Confirmation {
    pub arm: Arm,
    pub body: String,
    pub choice: Option<(bool, String)>,
    pub args: Map,
    pub affirm: String,
    pub needs: Vec<String>,
}
impl Confirmation {
    pub fn ask(&self, c: &Catalog) -> Effect {
        let Some((enabled, checked)) = self.choice.clone() else {
            return prompts::careful(&c.locale, "arm", self.body.clone(), &self.affirm);
        };
        let (body, affirm, label) = (self.body.clone(), self.affirm.clone(), c.w("keep_on"));
        let close = car_window::hero::word(&c.locale, "action.close");
        let cancel = car_window::hero::word(&c.locale, "action.cancel");
        Effect::Ask(
            "arm",
            Ask::Dialog(Box::new(move |setter, m, room, skin| {
                let mut dialog = Dialog::with_choice(
                    Prompt {
                        title: car_brand::names::NAME,
                        close: &close,
                        body: &body,
                        answer: dialog::Answer::Question {
                            accept: &affirm,
                            cancel: &cancel,
                            weight: Weight::Plain,
                            start_on_cancel: false,
                        },
                    },
                    Some(dialog::Choice {
                        label: &label,
                        checked: enabled,
                        when_checked: &checked,
                    }),
                    setter,
                    m,
                    room.flow,
                    skin,
                )?;
                if !enabled && let Some(id) = dialog.choice.take() {
                    dialog.tree.change::<Spoken<Check>>(id, |b| {
                        b.0.set_ability(&Clock::at_moment(Default::default()), Ability::Off)
                    });
                }
                Ok(dialog)
            })),
        )
    }
    pub fn accepted(&self, tick: Option<bool>) -> Map {
        let mut args = self.args.clone();
        if self.arm.keep || (matches!(self.choice, Some((true, _))) && tick == Some(true)) {
            args.insert("keep_on".into(), true.into());
        }
        args
    }
}
impl Catalog {
    pub fn check(&self, s: &Map) -> String {
        let Some(m) = object(s, "check") else {
            return String::new();
        };
        let grade = get(m, "grade");
        if grade == "auto_checked" {
            return text(m, "version").map_or_else(
                || self.w("check.auto_checked_whole"),
                |v| self.fill("check.auto_checked", "version", v),
            );
        }
        self.w(&format!("check.{grade}"))
    }
    pub fn tried(&self, s: &Map, d: &Data) -> String {
        let Some(t) = object(s, "tried") else {
            return String::new();
        };
        let Some(engine) = text(t, "engine") else {
            return String::new();
        };
        let keys = ["worked", "did_not", "unknown"];
        if keys.iter().all(|k| int(t, k) == 0) {
            return self.fill("tried.none", "engine", engine);
        }
        let mut line = self.fill("tried.counts", "engine", engine);
        for k in keys {
            line = line.replace(&format!("{{{k}}}"), &self.embed(int(t, k)));
        }
        let at = number(t, "last_at");
        let when = if at > 0. {
            Words {
                locale: &self.locale,
                data: d,
            }
            .when(at)
        } else {
            String::new()
        };
        let last = self.fill(&format!("tried.last.{}", get(t, "last")), "when", when);
        if !last.is_empty() {
            line.push(' ');
            line.push_str(&last);
        }
        line
    }
    fn append(&self, body: &mut String, on: bool, s: &Map, d: &Data) {
        let check = self.check(s);
        let tried = self.tried(s, d);
        if !check.is_empty() {
            body.push_str(GAP);
            body.push_str(&check)
        }
        if !tried.is_empty() {
            body.push_str(if check.is_empty() { GAP } else { "\r\n" });
            body.push_str(&tried)
        }
        if let Some(w) = object(s, "warnings")
            && maps(w, "items").next().is_some()
        {
            body.push_str(GAP);
            body.push_str(text(w, "title").unwrap_or("Warnings"));
            for item in warnings(s) {
                body.push_str("\r\n• ");
                body.push_str(text(item, "text").unwrap_or_else(|| get(item, "warning")));
            }
            if let Some(note) = text(w, "note").filter(|s| !s.is_empty()) {
                body.push_str("\r\n");
                body.push_str(note);
            }
        }
        if on && let Some(version) = text(s, "engine_version") {
            body.push_str(GAP);
            body.push_str(&self.fill("confirm.version", "version", version));
        }
        for field in maps(s, "fields").filter(|f| !get(f, "text").is_empty()) {
            body.push_str(GAP);
            body.push_str(get(field, "title"));
            body.push_str("\r\n");
            body.push_str(get(field, "text"));
        }
    }
}
