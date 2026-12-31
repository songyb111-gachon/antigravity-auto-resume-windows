//! Options are read from the selected capability. Key slots are for focus only.
use crate::switch::Toggle;
use crate::{dropdown, frame::*, input, model::*, page::Features};
use car_machine::json::{Map, Value};
use car_platform::ui::window::Event;
use car_ui::{
    access::Act,
    chrome::Spoken,
    controls::{
        self, By, Control, Input,
        number::{Bounds, Number},
    },
    edit::{Editor, Field, Kind as Edit, TextField},
    layout::{Edges, Kind, Place, Style},
    theme::{Role, Token},
    tree::{Change, NodeId as Id},
};
use car_window::{
    display::{items, text},
    page::{Effect, Key, Label, View},
};
use std::collections::HashMap;
#[derive(Default)]
pub struct Fields {
    pub layer: dropdown::Layer,
    pub edits: HashMap<Key, Editor>,
    revisions: HashMap<Key, u64>,
    submitted: HashMap<Key, (u64, String)>,
    pub focus: Option<Id>,
    down: Option<Id>,
    pub hourly: Option<(i32, f64)>,
    pub open: crate::open_list::Open,
    /// The control the keyboard was on, to know it when it went with its row.
    at: Option<Key>,
}
pub fn named(v: &mut View<'_>, k: Key, id: Id) {
    v.nodes.name(k, id);
    v.nodes.stops.push(id)
}
pub fn row(v: &mut View<'_>, p: Id, label: &str) -> Id {
    let r = group(
        v,
        p,
        Style::of(Kind::Row {
            gap: 12.,
            place: Place::Centre,
        })
        .pad(Edges::of(6., 0.)),
    );
    put(
        v,
        r,
        Style::default().grow(1),
        Label::new(label, Role::Body, Token::Ink),
    );
    // NewRow leaves two units below the editor and centres the label
    // against that full height, just like the standard settings rows.
    group(
        v,
        r,
        column(0.)
            .pad(Edges {
                bottom: 2.,
                ..Default::default()
            })
            .place(Place::Start),
    )
}
pub fn edit(v: &mut View<'_>, p: Id, key: Key, e: Editor, width: f32) {
    let id = put(v, p, Style::default().least(width, 0.).widest(width), e);
    named(v, key, id)
}
impl Fields {
    pub fn field(&self, key: Key, title: &str, kind: Edit, limit: usize, initial: &str) -> Editor {
        let old = self.edits.get(key);
        if let Some(e) = old
            && e.field().limit == limit
            && e.field().kind == kind
        {
            return e.clone();
        }
        let mut f = Field::new(kind, title);
        f.limit = limit;
        let mut e = Editor::new(f);
        e.load(old.map_or(initial, TextField::value));
        if let Some(old) = old {
            let selection = old.selection();
            e.select(selection.anchor, selection.caret);
        }
        e
    }
    pub fn changed(&mut self, key: Key, e: Editor) {
        *self.revisions.entry(key).or_default() += 1;
        self.edits.insert(key, e);
    }
    pub fn submitting(&mut self, cmd: Key, args: &Map) {
        self.submitted = self
            .edits
            .iter()
            .filter(|&(&k, _)| match cmd {
                "advanced-chat-send" => k == "chat.words",
                "advanced-wording" => k == get(args, "key"),
                "advanced-fleet-save" => matches!(k, "fleet.folder" | "fleet.alias"),
                "advanced-reset-add" => k == "message.words" && args.contains_key("words"),
                "advanced-rule-add" => k.starts_with("rule."),
                _ => false,
            })
            .map(|(&k, e)| {
                (
                    k,
                    (
                        self.revisions.get(k).copied().unwrap_or_default(),
                        e.value().to_owned(),
                    ),
                )
            })
            .collect();
    }
    pub fn clear_submitted(&mut self, key: &str) {
        if let Some((version, words)) = self.submitted.remove(key)
            && self.revisions.get(key).copied().unwrap_or_default() == version
            && self.edits.get(key).is_some_and(|e| e.value() == words)
        {
            self.edits.remove(key);
        }
    }
    pub fn value(&self, key: Key) -> &str {
        self.edits.get(key).map_or("", TextField::value)
    }
    /// The page is left, or shows another feature: nothing of it is open or has the keyboard.
    pub fn leave(&mut self) {
        self.close_list();
        self.at = None
    }
    pub fn reset(&mut self) {
        self.layer.clear();
        self.focus = None;
        self.down = None;
    }
}
pub fn numeric(v: &Value) -> Option<i32> {
    match v {
        Value::Int(i) => i.as_i64().and_then(|n| i32::try_from(n).ok()),
        Value::Float(f) => Some(*f as i32),
        _ => None,
    }
}
fn toggle(k: &str) -> bool {
    matches!(
        k,
        "wrap_reset_time"
            | "wrap_after_reset"
            | "open_start_codex"
            | "anchor_after_reset"
            | "full_email"
    ) || k.starts_with("window_")
}
fn on(o: &Map) -> bool {
    int(o, "value") == 1
        || get(o, "key") == "anchor_after_reset"
            && matches!(o.get("value"), None | Some(Value::Null))
}
impl Catalog {
    pub fn choices(&self) -> impl Iterator<Item = (Key, &Map)> {
        self.row()
            .into_iter()
            .flat_map(|m| maps(m, "options"))
            .filter(|m| {
                !matches!(
                    get(m, "key"),
                    "" | "push_events" | "ntfy" | "webhook" | "telegram" | "email" | "full_email"
                )
            })
            .enumerate()
            .map(|(i, o)| (slot("choice.", i), o))
            .chain(self.full_email().map(|o| ("full.email", o)))
    }
    pub fn label(&self, k: &str) -> String {
        text(&self.words, &format!("page.option.{k}"))
            .unwrap_or(k)
            .into()
    }
    pub fn option_text(&self, key: &str, n: i32) -> String {
        match key {
            "ceiling_hours" => self.fill("option.hours", "n", n),
            "poll_minutes" | "open_idle_minutes" | "feed_minutes" => {
                self.fill("option.minutes", "n", n)
            }
            "wrap_style" => self.w(&format!("option.style.{n}")),
            _ if key.starts_with("anchor_at_") => {
                if (2..=1441).contains(&n) {
                    format!("{:02}:{:02}", (n - 2) / 60, (n - 2) % 60)
                } else {
                    self.w("option.off")
                }
            }
            _ if ["warn_", "wrap_", "pause_", "stop_words_"]
                .iter()
                .any(|p| key.starts_with(p)) =>
            {
                self.fill("option.percent", "n", n)
            }
            _ => n.to_string(),
        }
    }
    pub fn option(&self, key: &str, n: i32) -> Map {
        fields([
            (
                "capability",
                if key == "full_email" {
                    crate::account::AUTO.into()
                } else {
                    self.open.clone().into()
                },
            ),
            ("key", key.into()),
            ("value", n.into()),
            ("generation", self.generation()),
        ])
    }
    pub fn max_hourly(&self) -> i32 {
        int(&self.list, "global_hourly_default").max(1)
    }
}
fn values(o: &Map) -> Vec<i32> {
    let mut values: Vec<_> = items(o, "choices").iter().filter_map(numeric).collect();
    let n = int(o, "value");
    if items(o, "custom").len() == 2 && n > 0 && !values.contains(&n) {
        values.push(n)
    }
    values
}
impl Features {
    pub fn limits(&self, v: &mut View<'_>, p: Id) {
        let c = &self.c;
        let most = c.max_hourly();
        let n = self
            .fields
            .hourly
            .map_or_else(|| int(&c.list, "global_hourly"), |a| a.0)
            .clamp(1, most);
        let title = c.w("hourly");
        let r = row(v, p, &title);
        let id = put(
            v,
            r,
            Style::default(),
            Number::new(
                title,
                n.into(),
                Bounds {
                    least: 1,
                    most: most.into(),
                    step: 1,
                },
            ),
        );
        named(v, "hourly", id);
        line(v, p, c.fill("hourly_note", "n", most), Token::Secondary);
    }
    pub fn options(&self, v: &mut View<'_>, p: Id) {
        let c = &self.c;
        if c.choices().next().is_none() {
            return;
        }
        let card = card(v, p, c.w("options"));
        v.nodes.name("choices", card);
        for (slot, o) in c.choices() {
            c.bind(slot, get(o, "key"));
            let k = get(o, "key");
            let title = c.label(k);
            let id = if toggle(k) {
                let pair = row(v, card, &title);
                put(v, pair, Style::default(), Toggle::new(title, on(o)))
            } else {
                let r = row(v, card, &title);
                let mut options: Vec<_> = values(o)
                    .into_iter()
                    .map(|n| (n.to_string(), c.option_text(k, n)))
                    .collect();
                if items(o, "custom").len() == 2 {
                    options.push(("custom".into(), c.w("option.custom")));
                }
                dropdown::add(
                    v.tree,
                    r,
                    v.measure,
                    v.locale,
                    dropdown::Pick {
                        title,
                        options,
                        selected: &int(o, "value").to_string(),
                        live: true,
                        width: Some(160.),
                    },
                )
                .0
            };
            named(v, slot, id)
        }
        self.wording(v, card);
        if c.full_email().is_some() {
            line(v, card, c.w("option.full_email_note"), Token::Secondary);
        }
    }
    pub fn choose(&mut self, slot: Key, choice: Option<&str>, out: &mut Vec<Effect>) {
        let c = &self.c;
        let Some(id) = c
            .target(slot)
            .filter(|_| slot.starts_with("choice.") || slot == "full.email")
        else {
            return;
        };
        let Some((_, o)) = c.choices().find(|(_, o)| get(o, "key") == id) else {
            return self.tell(c.w("refused.choice"), out);
        };
        let key = get(o, "key");
        let n = if toggle(key) {
            if on(o) { 2 } else { 1 }
        } else if let Some(n) = choice
            .and_then(|s| s.parse().ok())
            .filter(|n| values(o).contains(n))
        {
            n
        } else {
            if choice == Some("custom")
                && let Some(custom) = crate::usage::Custom::new(c, o)
            {
                out.push(custom.ask(c));
                self.custom = Some(custom);
            }
            return;
        };
        self.act("advanced-option", c.option(key, n), out)
    }
    pub fn picked_from(&mut self, slot: Key, index: usize, value: &str, out: &mut Vec<Effect>) {
        if slot == "api.host" {
            self.remote_pick(value)
        }
        if slot == "courier.port" {
            self.courier.port587 = index == 1;
        }
        self.draft.pick(slot, index);
        self.pick_rule(slot, index, value);
        self.choose(slot, Some(value), out);
        out.push(Effect::Rebuild);
    }
    pub fn hourly(&mut self, now: f64, out: &mut Vec<Effect>) {
        if let Some((n, at)) = self.fields.hourly
            && due(now, at, 0.7)
        {
            self.fields.hourly = None;
            if (1..=self.c.max_hourly()).contains(&n) && n != int(&self.c.list, "global_hourly") {
                self.act(
                    "advanced-ceiling",
                    fields([
                        ("global_hourly", n.into()),
                        ("generation", self.c.generation()),
                    ]),
                    out,
                );
            }
        }
    }
    pub fn edit_access(&mut self, key: Key, act: Act, v: &mut View<'_>) {
        let Some(id) = v.nodes.id(key) else { return };
        if v.data.busy.waiting() && v.tree.get::<Editor>(id).is_none() {
            return;
        }
        if let Act::Write(s) = &act
            && let Ok(n) = s.trim().parse::<f64>()
        {
            v.tree.change::<Number>(id, |number| {
                self.set_hourly(n, v.data.now);
                number.set(self.fields.hourly?.0.into())
            });
        }
        v.tree.change::<Editor>(id, |e| {
            let write = matches!(act, Act::Write(_));
            if !e.perform(act).unwrap_or(false) {
                return None;
            }
            if write {
                self.fields.changed(key, e.clone());
            }
            Some(Change::Look)
        });
    }
    fn set_hourly(&mut self, n: f64, now: f64) {
        if n.is_finite() {
            let n = (n.round() as i32).clamp(1, self.c.max_hourly());
            self.fields.hourly = Some((n, now + 0.7))
        }
    }
    pub fn access(&mut self, k: Key, act: Act, now: f64, out: &mut Vec<Effect>) {
        match act {
            Act::Set(n) if k == "hourly" => {
                self.set_hourly(n, now);
                out.push(Effect::Rebuild)
            }
            Act::Press | Act::Toggle | Act::Choose => {
                self.courier_option(k, out);
                self.choose(k, None, out);
                self.check_row(k, now, out);
            }
            _ => {}
        }
    }
    fn check_row(&mut self, slot: Key, now: f64, out: &mut Vec<Effect>) {
        let before = out.len();
        self.power_action(slot, out);
        self.profile_action(slot, now, out);
        if slot.starts_with("task.pick.") || slot.starts_with("profile.") {
            self.row_outcome(slot, before, out);
        }
    }
    pub fn sync_fields(&mut self, v: &mut View<'_>) {
        self.fields.place_list(v);
        // The row the keyboard was on is gone with its button: the feature list has it, not the page's tab.
        // While the page is being built nothing has the keyboard yet.
        if self.fields.focus.is_none()
            && v.nodes.focused.is_some()
            && let Some(at) = self.fields.at
            && v.nodes.id(at).is_none_or(|id| !v.nodes.stops.contains(&id))
            && let Some(id) = v.nodes.id(LIST)
        {
            v.nodes.focused = Some(id)
        }
        if v.nodes.focused.is_some() {
            self.fields.at = v.nodes.focused.and_then(|id| v.nodes.key(id))
        }
        if self.fields.focus == v.nodes.focused {
            return;
        }
        for (id, on) in [(self.fields.focus, false), (v.nodes.focused, true)] {
            let Some(id) = id else { continue };
            let i = if on {
                Input::Focus(By::Keyboard)
            } else {
                Input::Blur
            };
            if v.tree.get::<Toggle>(id).is_some() {
                controls::tell::<Toggle>(v.tree, id, v.clock, v.room.flow, i);
            }
            if v.tree.get::<Number>(id).is_some() {
                controls::tell::<Number>(v.tree, id, v.clock, v.room.flow, i);
            }
            v.tree.change::<Editor>(id, |e| {
                e.focus(v.clock, on);
                Some(Change::Look)
            });
            if let Some(field) = v.tree.get::<dropdown::Field>(id) {
                field.combo.borrow_mut().handle(
                    controls::Where {
                        clock: v.clock,
                        flow: v.room.flow,
                        scale: v.room.scale,
                        rect: v.tree.rect(id),
                    },
                    i,
                );
                v.tree.mark(id);
            }
        }
        self.fields.focus = v.nodes.focused;
    }
    pub fn field_input(
        &mut self,
        e: &Event,
        k: Option<Key>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) -> bool {
        let input = input::translate(e);
        // What the input method did is for the very field it was done in.
        let other = if matches!(e, Event::Woken) {
            None
        } else {
            self.fields.layer.open().or(self.fields.down)
        };
        let target = other.or_else(|| k.and_then(|k| v.nodes.id(k))).or_else(|| {
            (!matches!(e, Event::Pointer(_) | Event::Menu(Some(_))))
                .then_some(v.nodes.focused)
                .flatten()
        });
        let Some(id) = target else { return false };
        let Some(slot) = v.nodes.key(id) else {
            return false;
        };
        if v.tree.get::<Spoken<controls::check::Check>>(id).is_some()
            && let Some(i) = input
        {
            if v.data.busy.waiting() {
                return false;
            }
            if matches!(i, Input::Down(_)) {
                self.fields.down = Some(id);
                out.push(Effect::Capture(true));
                out.push(Effect::Focus(slot))
            }
            if matches!(i, Input::Up(_) | Input::Lost) {
                self.fields.down = None;
                out.push(Effect::Capture(false))
            }
            let r = controls::tell::<Spoken<controls::check::Check>>(
                v.tree,
                id,
                v.clock,
                v.room.flow,
                i,
            );
            if r.event.is_some() {
                self.check_row(slot, v.data.now, out)
            }
            return r.taken || r.event.is_some();
        }
        let combo = v.tree.get::<dropdown::Field>(id).is_some();
        let toggle = v.tree.get::<Toggle>(id).is_some();
        let number = v.tree.get::<Number>(id).is_some();
        let edit = v.tree.get::<Editor>(id).is_some();
        if !combo && !toggle && !number && !edit {
            return false;
        }
        if matches!(input, Some(Input::Up(_) | Input::Lost)) && self.fields.down.take().is_some() {
            out.push(Effect::Capture(false))
        }
        // An action in flight takes the choices and the number away (UpdateAdvancedButtons), and never what a person writes.
        if v.data.busy.waiting() && !edit {
            return false;
        }
        if matches!(input, Some(Input::Down(_))) {
            self.fields.down = Some(id);
            out.push(Effect::Focus(slot));
            out.push(Effect::Capture(true))
        }
        if combo {
            let (used, pick) = self
                .fields
                .layer
                .feed(v.tree, id, v.room, v.clock, e, input);
            self.fields.note_list(v, slot, id);
            if let Some(index) = pick
                && let Some(value) = v
                    .tree
                    .get::<dropdown::Field>(id)
                    .and_then(|f| f.value_at(index))
            {
                self.picked_from(slot, index, value, out)
            }
            return used;
        }
        if toggle && let Some(i) = input {
            let r = controls::tell::<Toggle>(v.tree, id, v.clock, v.room.flow, i);
            if r.event.is_some() {
                self.power_action(slot, out);
                self.courier_option(slot, out);
                self.choose(slot, None, out)
            }
            return r.taken || r.event.is_some();
        }
        if !edit && !number {
            return false;
        }
        let before = v
            .tree
            .get::<Editor>(id)
            .filter(|e| !self.fields.edits.contains_key(slot) && !e.value().is_empty())
            .map(|e| e.value().to_owned());
        use car_ui::edit::Reply;
        let used = match v.edit_menu(id, e) {
            Reply::Menu => return true,
            Reply::Taken => true,
            Reply::Pass => input::editor(v.tree, id, v.clock, v.room, e, input, v.nodes.owner),
        };
        if let Some(editor) = v.tree.get::<Editor>(id) {
            if self
                .fields
                .edits
                .get(slot)
                .map(TextField::value)
                .or(before.as_deref())
                .unwrap_or_default()
                != editor.value()
            {
                self.fields.changed(slot, editor.clone());
            }
        } else if used {
            let max = self.c.max_hourly();
            v.tree.change::<Number>(id, |n| {
                let old = n.now();
                let value = n.editor().number(old, 1, max.into()) as i32;
                self.fields.hourly = Some((value, v.data.now + 0.7));
                None
            });
        }
        used
    }
}
