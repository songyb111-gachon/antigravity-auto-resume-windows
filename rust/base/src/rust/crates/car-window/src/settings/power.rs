//! Power is an immediate action, never an editor or part of Save.
use super::*;

const ACTIONS: [&str; 3] = ["sleep", "hibernate", "shut_down"];
const AFTER: [&str; 3] = ["all_recovered", "handed_over_too", "any_end"];
const REPEAT: [&str; 2] = ["once", "always"];
const GRACE: [&str; 5] = ["2", "5", "10", "15", "30"];
pub const FIELDS: [Key; 4] = [
    "power.field.action",
    "power.field.after",
    "power.field.repeat",
    "power.field.grace",
];
pub const SWITCH: Key = "power.switch";

#[derive(Default, PartialEq)]
pub struct Power {
    options: Option<Map>,
    view: Map,
    stopped: bool,
    pub selected: [String; 4],
    offered: Vec<Key>,
    unavailable: Vec<Key>,
    managed: bool,
    upgrade: bool,
    blocked: bool,
    pub held: bool,
    confirming: Option<([String; 4], String)>,
    pub pending: Option<bool>,
    pub reading: bool,
    disarming: bool,
}
fn action(s: &Map) -> Key {
    ACTIONS
        .into_iter()
        .find(|&a| Some(a) == text(s, "action"))
        .unwrap_or("sleep")
}
impl Power {
    pub fn options(&mut self, options: &Map) {
        self.options = Some(options.clone());
        self.view = object(options, "view").cloned().unwrap_or_default();
        self.managed = yes(options, "managed");
        self.upgrade = yes(options, "upgrade_pending");
        self.offer();
    }
    pub fn status(&mut self, status: &Map) -> bool {
        let before = std::mem::take(&mut self.view);
        let stopped = self.stopped;
        self.view = object(status, "power_action").cloned().unwrap_or_default();
        self.stopped = status.get("watcher_running") == Some(&Value::Bool(false));
        self.offer();
        before != self.view || self.armed() && self.stopped != stopped
    }
    fn offer(&mut self) {
        self.offered.clear();
        self.unavailable.clear();
        self.blocked = false;
        let mut privilege = false;
        let mut disabled = false;
        if let Some(options) = &self.options
            && options.contains_key("actions")
        {
            for a in ACTIONS {
                let item = items(options, "actions")
                    .iter()
                    .filter_map(map)
                    .find(|m| text(m, "value") == Some(a));
                if item.is_some_and(|m| yes(m, "available")) {
                    self.offered.push(a);
                    continue;
                }
                let reason = item.and_then(|m| text(m, "reason"));
                match reason {
                    Some("no_privilege") => privilege = true,
                    Some("no_power_action") => disabled = true,
                    _ => self.unavailable.push(
                        if reason == Some("hibernate_off")
                            || a == "hibernate" && reason != Some("no_sleep_state")
                        {
                            "power.unavailable.hibernate"
                        } else if reason == Some("no_sleep_state") || a == "sleep" {
                            "power.unavailable.sleep"
                        } else {
                            "power.unavailable.privilege"
                        },
                    ),
                }
            }
        } else {
            self.offered.extend(ACTIONS)
        }
        if disabled || privilege {
            self.blocked = true;
            self.offered.clear();
            self.unavailable = vec![if disabled {
                "power.unavailable.no_power_action"
            } else {
                "power.unavailable.privilege"
            }];
        }
        if self.selected[1].is_empty() {
            self.selected = ["", "all_recovered", "once", "5"].map(String::from)
        }
        if let Some(armed) = object(&self.view, "armed") {
            let a = action(armed);
            if !self.offered.contains(&a) {
                self.offered.push(a)
            }
            self.selected[0] = a.into();
            for (i, key, options) in [(1, "after", &AFTER[..]), (2, "repeat", &REPEAT[..])] {
                if let Some(value) = text(armed, key).filter(|v| options.contains(v)) {
                    self.selected[i] = value.into()
                }
            }
            let grace = ((number(armed, "grace_seconds") / 60.) as i64).to_string();
            if GRACE.contains(&grace.as_str()) {
                self.selected[3] = grace
            }
        }
        if !self.offered.contains(&self.selected[0].as_str()) {
            self.selected[0] = self.offered.first().copied().unwrap_or_default().into()
        }
    }
    fn armed(&self) -> bool {
        object(&self.view, "armed").is_some()
    }
    fn editable(&self) -> bool {
        !yes(&self.view, "unreadable") && self.options.is_some() && !self.managed && !self.upgrade
    }
    pub fn can_switch(&self) -> bool {
        self.editable() && (self.armed() || !self.blocked && !self.offered.is_empty())
    }
    fn choices(&self, i: usize) -> &[Key] {
        match i {
            0 => &self.offered,
            1 => &AFTER,
            2 => &REPEAT,
            _ => &GRACE,
        }
    }
    pub fn pick(&mut self, i: usize, value: &str) {
        if self.editable() && !self.blocked && !self.armed() && self.choices(i).contains(&value) {
            self.selected[i] = value.into()
        }
    }
    fn words(w: &Words<'_>, i: usize, value: &str) -> String {
        if i == 3 {
            return w.field("time.minutes", "n", value);
        }
        let prefix = ["power.action", "power.after", "power.repeat"][i];
        w.s(&format!("{prefix}.{value}"))
    }
    fn state(&self, w: &Words<'_>) -> (String, String, String) {
        let armed = object(&self.view, "armed");
        let shown = object(&self.view, "shown");
        let phase = shown.and_then(|m| text(m, "phase"));
        let state = if let Some(armed) = armed {
            let action = action(armed);
            let until = shown.map_or(0., |m| number(m, "grace_until"));
            if phase == Some("grace") && until > 0. {
                w.field(
                    &format!("power.state.grace.{action}"),
                    "time",
                    w.clock_time(until),
                )
            } else {
                let what = if yes(armed, "tasks") { "tasks" } else { "on" };
                w.s(&format!("power.state.{what}.{action}"))
            }
        } else {
            w.s(if yes(&self.view, "unreadable") {
                "pending.unavailable"
            } else {
                "power.state.off"
            })
        };
        let wait = if self.managed {
            w.s("power.managed")
        } else if self.upgrade {
            w.s("power.upgrade")
        } else if self.armed() && self.stopped {
            w.s("power.wait.watcher")
        } else if self.armed() && phase == Some("waiting") {
            shown
                .and_then(|s| text(s, "waiting_for"))
                .and_then(|key| w.data.lookup(w.locale, &format!("power.wait.{key}")))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let last = object(&self.view, "last")
            .and_then(|last| {
                let key = match text(last, "result")? {
                    "done" => format!("power.last.done.{}", action(last)),
                    k @ ("failed" | "skipped" | "not_met" | "stale" | "lapsed" | "unavailable") => {
                        format!("power.last.{k}")
                    }
                    _ => return None,
                };
                Some(w.field(&key, "time", w.clock_time(number(last, "at"))))
            })
            .unwrap_or_default();
        (state, wait, last)
    }
    pub fn build(&self, rows: &mut Rows, v: &mut View<'_>, stack: Id) {
        let p = card(v, stack, "power.title");
        let (state, wait, last) = self.state(&words(v));
        let b = group(v, p, column(0.).pad(Edges::of(3., 0.)));
        let live = self.can_switch();
        let mut switch = car_ui::controls::switch::Switch::new(
            state,
            self.pending.unwrap_or_else(|| self.armed()),
        );
        if !live {
            switch.set_ability(v.clock, Ability::Off);
        }
        let id = put(
            v,
            b,
            Style::default().place(Place::Start),
            PowerSwitch {
                title: v.word("power.title"),
                control: Spoken(switch),
            },
        );
        named(v, SWITCH, id, live);
        if !wait.is_empty() {
            line(v, p, wait, Token::Secondary);
        }
        for (i, key) in FIELDS.into_iter().enumerate() {
            let title = v.word(key);
            let r = editor_row(v, p, &title, 0.);
            let options = self
                .choices(i)
                .iter()
                .map(|&name| (name.into(), Self::words(&words(v), i, name)))
                .collect::<Vec<_>>();
            let live = self.editable() && !self.armed() && !self.blocked && !options.is_empty();
            rows.combo(
                v,
                r,
                key,
                dropdown::Pick {
                    title,
                    options,
                    selected: &self.selected[i],
                    live,
                    width: None,
                },
            );
        }
        let reasons = self
            .unavailable
            .iter()
            .map(|k| v.word(k))
            .collect::<Vec<_>>()
            .join("\r\n");
        for s in [reasons, last] {
            if !s.is_empty() {
                line(v, p, s, Token::Secondary);
            }
        }
        let b = group(v, p, column(0.).pad(pad(0., 2., 8.)));
        let logs = rows::action(
            v,
            b,
            "power.logs",
            "logs.view",
            !self.managed && !self.upgrade,
        );
        v.describe(logs, &v.word("power.title"));
        v.tree.set_style(logs, Style::default().place(Place::Start));
        help(v, p, "power.help");
    }
    /// The switch stands where the person's yes or a turning off put it, until the bridge has answered. It waits for the
    /// action in flight, as SetBusy has it; nothing else of the card does.
    pub fn follow(&self, v: &mut View<'_>, id: Id) {
        let ability = if !self.can_switch() {
            Ability::Off
        } else if v.data.busy.waiting() {
            Ability::Busy
        } else {
            Ability::Ready
        };
        let on = self.pending.unwrap_or_else(|| self.armed());
        v.tree.change::<PowerSwitch>(id, |s| {
            let moved = s.control.0.set_on(v.clock, on);
            s.control.0.set_ability(v.clock, ability).or(moved)
        })
    }
    pub fn press(&mut self, w: &Words<'_>, out: &mut Vec<Effect>) {
        if w.data.busy.waiting() || !self.can_switch() || self.confirming.is_some() {
            return;
        }
        if self.pending.is_some() && !(self.reading && self.pending == Some(true)) {
            return;
        }
        if self.pending.unwrap_or_else(|| self.armed()) {
            self.held = false;
            self.disarming = true;
            self.pending = Some(false);
            out.push(call(
                "power-disarm",
                "power-disarm",
                "{}".into(),
                Work::Action,
            ));
            return;
        }
        if self.reading || w.data.loading(Read::Power) {
            self.held = true;
            return;
        }
        if self
            .selected
            .iter()
            .enumerate()
            .any(|(i, v)| !self.choices(i).contains(&v.as_str()))
        {
            return;
        }
        let mut question = w.s("power.confirm");
        for (i, key) in ["{action}", "{after}", "{repeat}", "{grace}"]
            .into_iter()
            .enumerate()
        {
            question = question.replace(key, &Self::words(w, i, &self.selected[i]));
        }
        if self.selected[0] == "shut_down" {
            question.push_str("\n\n");
            question.push_str(&w.s("power.confirm.shut_down"))
        }
        let [action, after, repeat, grace] = self.selected.clone();
        let Ok(minutes) = grace.parse::<i64>() else {
            return;
        };
        self.confirming = Some((
            self.selected.clone(),
            encode(&body([
                ("action", action.into()),
                ("after", after.into()),
                ("repeat", repeat.into()),
                ("grace_minutes", minutes.into()),
            ])),
        ));
        let accept = w.s("power.confirm.affirm");
        let cancel = w.s("action.cancel");
        let close = w.s("action.close");
        out.push(Effect::Ask(
            "power.confirm",
            Ask::Dialog(Box::new(move |setter, m, r, skin| {
                use car_ui::dialog::{Answer, Dialog, Prompt};
                Dialog::build(
                    Prompt {
                        title: car_brand::names::NAME,
                        close: &close,
                        body: &question,
                        answer: Answer::Question {
                            accept: &accept,
                            cancel: &cancel,
                            weight: Weight::Plain,
                            start_on_cancel: true,
                        },
                    },
                    setter,
                    m,
                    r.flow,
                    skin,
                )
            })),
        ))
    }
    pub fn answer(&mut self, accepted: bool, out: &mut Vec<Effect>) {
        if let Some((confirmed, arg)) = self.confirming.take()
            && confirmed == self.selected
            && accepted
            && self.can_switch()
            && !self.armed()
        {
            self.pending = Some(true);
            out.push(call("power-arm", "power-arm", arg, Work::Action));
        }
    }
    pub fn finish(&mut self, w: &Words<'_>, a: &Answer, out: &mut Vec<Effect>) {
        self.disarming = false;
        prompts::report(w.locale, a, out);
        if let Some(result) = ok(a).and_then(|m| object(m, "result")) {
            if result.contains_key("armed") {
                self.view = result.clone();
            } else if result.contains_key("changed") {
                self.view.clear();
            }
            self.offer();
        } else {
            self.pending = None
        }
        self.reading = true;
        out.push(call(
            "power-action",
            "power-action",
            String::new(),
            Work::Card,
        ));
    }
    pub fn reread(&mut self, a: &Answer) {
        self.reading = false;
        if !self.disarming {
            self.pending = None;
        }
        if let Some(m) = ok(a).and_then(|m| object(m, "result")) {
            self.options(m)
        }
    }
}

// The action is always named for the card. Its visible state is the
// description (SettingsPower.ShowPower), including the time during grace.
pub struct PowerSwitch {
    title: String,
    pub control: Spoken<car_ui::controls::switch::Switch>,
}
impl Widget for PowerSwitch {
    fn name(&self) -> &str {
        &self.title
    }
    fn said(&self) -> car_ui::access::Said<'_> {
        let mut s = self.control.said();
        s.help = s.name;
        s.name = (&self.title).into();
        s
    }
    fn widths(&self, m: &car_ui::layout::Measuring<'_>) -> car_ui::layout::Widths {
        self.control.widths(m)
    }
    fn height(&self, m: &car_ui::layout::Measuring<'_>, w: f32) -> f32 {
        self.control.height(m, w)
    }
    fn overhang(&self) -> f32 {
        self.control.overhang()
    }
    fn paint(&self, p: &car_ui::tree::Paint<'_, '_>, r: car_platform::ui::Rect) {
        self.control.paint(p, r)
    }
}
