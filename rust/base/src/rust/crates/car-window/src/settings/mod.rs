//! Dashboard Settings. The window keeps one model across visits, but only
//! the selected section owns live controls. No editor owns a bridge or timer.
use crate::{
    bridge::{Answer, Call},
    data::{Data, Read},
    display::{Words, items, number, object, text, yes},
    page::{Ask, Effect, Key, Label, Message, Page, ResultOf, View, Work},
    prompts,
    reopen::SECTIONS,
};
use car_machine::json::{Map, Value};
use car_platform::ui::window::{Event, Pointer, Press};
use car_surface::wire::Reply;
use car_ui::{
    access::Act,
    chrome::Spoken,
    clock::Clock,
    controls::{Ability, Control, Input, button::Weight},
    dialog::Outcome,
    edit::{Editor, TextField},
    layout::{Edges, Kind, Place, Style},
    theme::{Role, Token},
    tree::{Change, NodeId as Id, Widget},
};
mod advanced;
mod appearance;
#[cfg(test)]
mod audit;
mod continuation;
mod dialogs;
mod dropdown;
mod general;
#[cfg(test)]
mod held_tests;
mod homes;
#[cfg(test)]
mod homes_tests;
#[cfg(test)]
mod hunt;
mod input;
#[cfg(test)]
mod interaction;
mod model;
mod own;
#[cfg(test)]
mod own_tests;
mod power;
#[cfg(test)]
mod power_tests;
mod recovery;
mod render;
mod rows;
mod save;
#[cfg(test)]
mod tests;
use continuation::{Continuation, GLOBAL, LOCAL};
#[doc(hidden)]
pub use dropdown::row_boxes;
use input::blocked;
use model::*;
pub(crate) use power::PowerSwitch;
use rows::*;

pub fn create() -> Box<dyn Page> {
    Box::<Settings>::default()
}
fn words<'a>(v: &View<'a>) -> Words<'a> {
    Words {
        locale: v.locale,
        data: v.data,
    }
}
fn ok(a: &Answer) -> Option<&Map> {
    if let Ok(Reply::Ok(m)) = a {
        Some(m)
    } else {
        None
    }
}
fn error(a: &Answer) -> String {
    if let Ok(Reply::Refused(r)) = a {
        r.error.as_str().unwrap_or_default().to_owned()
    } else {
        String::new()
    }
}
fn call(tag: Key, command: Key, argument: String, work: Work) -> Effect {
    Effect::Call(
        tag,
        Call {
            argument,
            ..Call::read(command)
        },
        work,
    )
}
#[derive(Default)]
struct Settings {
    locale: String,
    section: String,
    rows: Rows,
    model: Model,
    continuation: Option<Continuation>,
    power: power::Power,
    homes: homes::Homes,
    own: Option<own::Own>,
    /// The bridge has a value of the person's own to look at, the open dialog's or one's that was closed meanwhile.
    own_out: bool,
    routing: dialogs::Routing,
    input: input::State,
    ready: bool,
    preview_changed: bool,
    rebuild: bool,
    /// Only the section's own card, General's power action or Advanced's Codex homes, is to be drawn anew.
    card: bool,
    revision: Option<u64>,
    power_generation: Option<u64>,
    homes_generation: Option<u64>,
    saving: Option<save::Saving>,
    restoring: bool,
    confirming_restore: bool,
    reload: Option<(Option<Vec<Value>>, u64)>,
    rendered: Option<(Key, String)>,
    face: Option<(Id, bool)>,
    appearing: std::time::Duration,
}
impl Settings {
    fn sync(&mut self, d: &Data) {
        if self
            .reload
            .as_ref()
            .is_some_and(|(_, generation)| *generation == d.settings_generation)
        {
            return;
        }
        if self.reload.is_some() && !d.loading(Read::Settings) && d.settings_failed {
            // Defaults already took effect. Never edit the pre-restore model after a failed read.
            self.rebuild |= self.ready;
            self.ready = false;
            self.restoring = false;
            return;
        }
        if (!self.ready || self.reload.is_some())
            && !d.loading(Read::Settings)
            && let (Some(schema), Some(settings)) = (
                self.reload
                    .as_ref()
                    .and_then(|(schema, _)| schema.as_ref())
                    .or(d.schema.as_ref()),
                d.settings.as_ref(),
            )
        {
            self.model = Model::load(schema, settings);
            if self.reload.is_some() {
                self.model.observed = d.observed.clone();
            }
            self.continuation = Some(Continuation::new(
                &self.model,
                &Words {
                    locale: &self.locale,
                    data: d,
                },
            ));
            if !self.ready {
                self.power.status(&Map::new());
            }
            self.ready = true;
            self.restoring = false;
            self.rebuild = true;
            self.revision = None;
            self.reload = None;
        }
        if !self.ready {
            return;
        }
        if let Some(current) = &d.observed
            && self.model.observed.as_ref() != Some(current)
        {
            let before = self.model.values.clone();
            if self
                .model
                .observe(current, self.saving.as_ref().map(|s| &s.values))
            {
                self.rebuild = true;
                if let Some(c) = &mut self.continuation {
                    c.observe(&before, &self.model);
                }
            }
        }
        if self.revision != Some(d.snapshot_revision) {
            self.revision = Some(d.snapshot_revision);
            if let Some(status) = d.status.as_ref().map(|s| s.as_map()) {
                self.model.know(status);
                let power = self.power.status(status);
                let homes = self.homes.status(status);
                self.card |=
                    (power && d.section == "general") || (homes && d.section == "advanced");
            }
        }
        // Failed visits retain the cached answer. Only a fresh success can
        // supersede a newer arm/disarm reread, even if its bytes match the cache.
        if !d.loading(Read::Power)
            && self.power_generation != Some(d.power_generation)
            && let Some(options) = d.results.get(&Read::Power)
        {
            self.power_generation = Some(d.power_generation);
            self.power.options(options);
            self.card |= d.section == "general"
        }
        // The same rule: what the card has taken since is newer than an answer that was kept.
        if self.homes_generation != Some(d.homes_generation)
            && let Some(suggestion) = d.results.get(&Read::Homes)
        {
            self.homes_generation = Some(d.homes_generation);
            self.homes.suggest(suggestion);
            self.card |= d.section == "advanced"
        }
        if let Some(c) = &mut self.continuation
            && c.read.as_ref() != d.results.get(&Read::Preview(0))
        {
            c.read = d.results.get(&Read::Preview(0)).cloned();
            self.preview_changed = true
        }
    }
    fn layout(&mut self, v: &mut View<'_>) {
        let Some(page) = v.nodes.scroll else { return };
        let switched = self.section != v.data.section;
        self.section.clone_from(&v.data.section);
        let focus = self.focused(v).filter(|_| !switched);
        self.rows.clear(v);
        self.input.reset();
        if switched {
            v.tree.scroll(page, |s| s.jump(0));
            for (name, key) in SECTIONS.into_iter().zip(NAV) {
                if let Some(id) = v.nodes.id(key) {
                    v.tree
                        .change::<Spoken<car_ui::controls::tab::Tab>>(id, |tab| {
                            tab.0.set_chosen(v.clock, self.section == name)
                        });
                }
            }
        }
        self.rebuild = false;
        self.card = false;
        let stack = group(v, page, column(14.));
        self.rows.body = Some(stack);
        if !self.ready {
            if !v.data.settings_failed {
                line(v, stack, v.word("status.loading"), Token::Secondary);
            }
            return;
        }
        let m = &self.model;
        let rows = &mut self.rows;
        match self.section.as_str() {
            "recovery" => recovery::build(rows, v, stack, m),
            "continuation" => self.continuation.as_ref().unwrap().build(rows, v, stack, m),
            "appearance" => appearance::build(rows, v, stack, m),
            "advanced" => {
                advanced::build(rows, v, stack, m);
                self.homes.build(v, stack)
            }
            _ => {
                general::build(rows, v, stack, m);
                self.power.build(rows, v, stack)
            }
        }
        self.refocus(v, focus)
    }
    fn focused(&self, v: &View<'_>) -> Option<(Key, Option<String>)> {
        let id = v.nodes.focused?;
        Some((v.nodes.key(id)?, self.rows.stays.get(&id).cloned()))
    }
    fn refocus(&self, v: &mut View<'_>, was: Option<(Key, Option<String>)>) {
        let Some((key, kind)) = was else { return };
        let target = match kind {
            Some(kind) => {
                let mut stays = self.rows.stays.iter();
                stays.find_map(|(&id, k)| (*k == kind).then_some(id))
            }
            None => v.nodes.id(key),
        };
        if let Some(id) = target.filter(|id| v.nodes.stops.contains(id)) {
            v.nodes.focused = Some(id);
        }
    }
    /// The card at the section's end drawn anew, and nothing above it: a list that is open there, a number being typed and
    /// the keyboard stay with the person. A list of the card's own closes first.
    fn redraw(&mut self, v: &mut View<'_>) {
        let title = match self.section.as_str() {
            "general" => "power.title",
            "advanced" => "homes.title",
            _ => "",
        };
        let (Some(card), Some(stack)) = (v.nodes.id(title), self.rows.body) else {
            self.card = false;
            return;
        };
        let inside = |v: &View<'_>, id| {
            std::iter::successors(Some(id), |id| v.tree.holder(*id)).any(|id| id == card)
        };
        if self.rows.layer.open().is_some_and(|id| inside(v, id)) {
            return;
        }
        self.card = false;
        let focus = v.nodes.focused.is_some_and(|id| inside(v, id));
        let focus = self.focused(v).filter(|_| focus);
        v.tree.remove(card);
        Rows::sweep(v);
        self.input.sweep(v.tree);
        if self.section == "general" {
            self.power.build(&mut self.rows, v, stack)
        } else {
            self.homes.build(v, stack)
        }
        self.refocus(v, focus)
    }
    fn toggle_stay(&mut self, id: Id) {
        if let Some(kind) = self.rows.stays.get(&id)
            && self.model.allowed("notices_stay")
        {
            self.model.stay(kind);
        }
    }
    fn press(&mut self, k: Key, d: &Data, out: &mut Vec<Effect>) {
        if let Some(index) = NAV.iter().position(|key| *key == k) {
            out.push(Effect::Section(SECTIONS[index]));
            out.push(Effect::Focus(k));
            self.section.clear();
            return;
        }
        let w = Words {
            locale: &self.locale,
            data: d,
        };
        match k {
            "save" => self.save(d, out),
            "restore" => self.restore(d, out),
            power::SWITCH => self.power.press(&w, out),
            "power.logs" => out.push(Effect::Tool("logs", Value::from("power action"))),
            "setting.__startup" => self.model.startup = !self.model.startup,
            "clear.global" | "clear.reason" => {
                if let Some(c) = &mut self.continuation {
                    let key = if k == "clear.global" { GLOBAL } else { LOCAL };
                    let name = if key == GLOBAL {
                        "custom_message".into()
                    } else {
                        format!("custom_message_{}", c.reason)
                    };
                    if !self.model.allowed(&name) {
                        return;
                    }
                    if key == GLOBAL {
                        c.global.load("")
                    } else {
                        c.local.load("")
                    }
                    c.commit(&mut self.model);
                    c.schedule(&self.model, out);
                    out.push(Effect::Focus(key));
                    self.rebuild = true
                }
            }
            _ if k.starts_with("homes.") => {
                self.routing = dialogs::Routing::default();
                self.homes.press(k, &w, out);
                self.card = true
            }

            _ if self.rows.styles.iter().any(|s| s.0 == k) => {
                if let Some((_, style)) = self.rows.styles.iter().find(|s| s.0 == k)
                    && self.model.allowed("continuation_style")
                {
                    self.model.set("continuation_style", style.clone().into());
                    self.continuation
                        .as_mut()
                        .unwrap()
                        .schedule(&self.model, out);
                    self.rebuild = true;
                    out.push(Effect::Focus(k))
                }
            }
            _ => {
                if let Some(name) = self.rows.names.get(k)
                    && matches!(self.model.values.get(name.as_str()), Some(Value::Bool(_)))
                {
                    self.model.set(name, (!self.model.on(name)).into());
                    self.rebuild |= matches!(name.as_str(), "notifications" | "notify_needs_you");
                    if self.rebuild {
                        out.push(Effect::Focus(k))
                    }
                } else {
                    prompts::watcher(&self.locale, &Message::Press(k), d, out)
                }
            }
        }
    }
    fn pick(&mut self, k: Key, i: usize, d: &Data, out: &mut Vec<Effect>) {
        let Some(value) = self.rows.combos.get(k).and_then(|options| options.get(i)) else {
            return;
        };
        if let Some(i) = power::FIELDS.iter().position(|key| *key == k) {
            self.power.pick(i, value);
            return;
        }
        let Some(c) = &mut self.continuation else {
            return;
        };
        match k {
            continuation::REASON => {
                c.switch(value);
                self.rebuild = true
            }
            continuation::PREVIEW => c.preview = value.clone(),
            _ => {
                let Some(name) = self.rows.names.get(k).filter(|n| self.model.allowed(n)) else {
                    return;
                };
                if value == own::CUSTOM {
                    let w = Words {
                        locale: &self.locale,
                        data: d,
                    };
                    if self.own.is_none()
                        && let Some(own) = own::Own::new(&self.model, &w, k, name)
                    {
                        out.push(dialogs::own(&w, &own));
                        self.own = Some(own);
                        self.routing = dialogs::Routing::default()
                    }
                    return;
                }
                self.model.set(name, value.clone().into());
                if !matches!(
                    name.as_str(),
                    "interface_language" | "continuation_language" | "custom_message_mode"
                ) {
                    return;
                }
                self.rebuild = name == "custom_message_mode";
            }
        }
        // The keyboard stays where it is: on this list, or past it where Tab took the choice.
        c.schedule(&self.model, out);
    }
    fn reply(&mut self, k: Key, a: Answer, d: &Data, out: &mut Vec<Effect>) {
        let w = Words {
            locale: &self.locale,
            data: d,
        };
        match k {
            "save" | "startup.read" | "startup" => self.saved(k, &a, d, out),
            "defaults" | "restore.describe" => self.restored(k, &a, d, out),
            "power-arm" | "power-disarm" => {
                self.power.finish(&w, &a, out);
                self.card = true;
            }
            "power-action" => {
                self.power.reread(&a);
                self.card = true
            }
            "homes.write" | "homes.toggle" | "home-dismiss" | "home-suggestion" => {
                self.homes.reply(k, &a, d, out);
                self.card = true
            }
            "check-setting" => {
                self.own_out = false;
                // The answer to a dialog that was closed is nobody's.
                if let Some(mut own) = self.own.take_if(|own| own.checking) {
                    if own.apply(&a, &mut self.model) {
                        self.rebuild = true;
                        out.push(Effect::Focus(own.key));
                    } else if self.routing.live {
                        self.own = Some(own)
                    } else {
                        self.routing = dialogs::Routing::default();
                        out.push(dialogs::own(&w, &own));
                        self.own = Some(own)
                    }
                }
            }
            _ => prompts::watcher(&self.locale, &Message::Reply(k, a), d, out),
        }
    }
}
impl Page for Settings {
    fn dialog_access(
        &mut self,
        key: Key,
        s: &car_ui::dialog::Session,
        r: &crate::page::DialogAction,
    ) -> bool {
        self.access_editor(key, s, r)
    }
    fn perform(&mut self, m: Message, v: &mut View<'_>, out: &mut Vec<Effect>) {
        if self.restoring && blocked(&m) {
            return;
        }
        if matches!(
            m,
            Message::Access(STAY, Act::Press | Act::Toggle | Act::Choose)
        ) {
            if let Some(id) = v.nodes.id(STAY) {
                self.toggle_stay(id)
            }
        } else if let Message::Access(
            k @ (GLOBAL | LOCAL),
            a @ (Act::Write(_) | Act::ShowText(..) | Act::SelectText(_)),
        ) = m
        {
            self.text_access(k, a, v, out)
        } else if let Message::Virtual(k, a, part) = m {
            if let Some(id) = v.nodes.id(k)
                && v.nodes.stops.contains(&id)
                && let Some(f) = v.tree.get::<dropdown::Field>(id)
            {
                use car_ui::combo::Event::{Changed, Picked};
                let answer = f
                    .combo
                    .borrow_mut()
                    .perform(v.clock, a, crate::page::choice(part));
                if let Some(Picked(i) | Changed(i)) = answer {
                    self.pick(k, i, v.data, out)
                }
                v.tree.mark(id);
            }
        } else {
            self.receive(m, v.data, out)
        }
    }
    fn build(&mut self, v: &mut View<'_>) {
        self.locale = v.locale.into();
        self.rows = Rows::default();
        self.face = None;
        frame(v, &v.data.section);
        put(v, v.host, Style::default(), self.rows.layer.clone());
        self.rebuild = true;
    }
    fn update(&mut self, v: &mut View<'_>) {
        self.sync(v.data);
        if self.rebuild || self.section != v.data.section {
            let places = crate::page::Places::read(v.tree, v.nodes);
            self.layout(v);
            places.give(v.tree, v.nodes);
        } else if self.card {
            let places = crate::page::Places::read(v.tree, v.nodes);
            self.redraw(v);
            places.give(v.tree, v.nodes);
        }
        if self.preview_changed
            && self.section == "continuation"
            && let Some(c) = &self.continuation
        {
            continuation::refresh(v, c.read.as_ref());
            self.preview_changed = false
        }
        self.update_controls(v);
    }
    fn dirty(&self) -> bool {
        (self.ready && self.model.dirty())
            || self.homes.unfinished()
            || self.own.as_ref().is_some_and(own::Own::unfinished)
    }
    fn reopen_note(&self) -> bool {
        self.dirty() && self.model.note
    }
    fn receive(&mut self, m: Message, d: &Data, out: &mut Vec<Effect>) {
        self.sync(d);
        if self.restoring && blocked(&m) {
            return;
        }
        if let Some(c) = &mut self.continuation
            && c.pending
        {
            c.schedule(&self.model, out)
        }
        match m {
            Message::Press(k) => self.press(k, d, out),
            Message::Access(k, a) => self.access(k, a, d, out),
            Message::Reply(k, a) => self.reply(k, a, d, out),
            Message::Answered(k, r) => {
                let accept = matches!(r, ResultOf::Dialog(Outcome::Accept, _));
                match k {
                    "restore" => self.confirm_restore(accept, out),
                    "power.confirm" => self.power.answer(accept, out),
                    "homes.pick" => self.homes.picked(
                        r,
                        &Words {
                            locale: &self.locale,
                            data: d,
                        },
                        out,
                    ),
                    "homes.alias" => self.homes.answered(accept, out),
                    "own" => {
                        self.routing.live = false;
                        if accept {
                            self.check_own(true, out)
                        } else if let Some(own) = self.own.take() {
                            out.push(Effect::Focus(own.key));
                            self.rebuild = true
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if self.power.held && !d.loading(Read::Power) && !self.power.reading {
            self.power.held = false;
            self.power.press(
                &Words {
                    locale: &self.locale,
                    data: d,
                },
                out,
            );
        }
    }
    fn dialog(
        &mut self,
        k: Key,
        session: &car_ui::dialog::Session,
        e: Option<&Event>,
        data: &Data,
        out: &mut Vec<Effect>,
    ) {
        if k == "own" {
            self.routing.live = true;
            self.check_own(session.requested(), out);
            if session.checking() {
                match &self.own {
                    None => session.reviewed(true),
                    Some(o) if o.checking || o.wanted => {}
                    Some(o) if !o.refused => session.reviewed(false),
                    Some(o) => {
                        let w = Words {
                            locale: &self.locale,
                            data,
                        };
                        let refusal = w.field("own.refused", "hint", &o.hint);
                        session.with_dialog(|d| {
                            use car_ui::tree::{Change, Label, Widget};
                            let mut hint = None;
                            d.tree.walk(|n| {
                                if d.tree
                                    .get::<Label>(n.id)
                                    .is_some_and(|l| l.name() == o.hint)
                                {
                                    hint = Some(n.id)
                                }
                            });
                            if let Some(id) = hint {
                                d.tree.change::<Label>(id, |l| {
                                    *l = Label::new(
                                        refusal,
                                        car_ui::theme::Role::Body,
                                        car_ui::theme::Token::Danger,
                                    );
                                    Some(Change::Size)
                                });
                            }
                        });
                        session.reviewed(false)
                    }
                }
            }
        }
        self.route_dialog(k, session, e);
        if k == "own" && self.own.as_mut().is_some_and(own::Own::edited) {
            session.reviewed(false);
        }
    }
    fn input(
        &mut self,
        e: &Event,
        k: Option<Key>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) -> bool {
        (!self.restoring || k == Some(power::SWITCH)) && self.route(e, k, v, out)
    }
    fn render(
        &mut self,
        f: car_ui::render_job::window::Frame<'_>,
        v: &mut View<'_>,
        a: &car_ui::render_job::Answers,
        notes: &mut Vec<String>,
    ) {
        self.frame(f, v, a, notes)
    }
}
