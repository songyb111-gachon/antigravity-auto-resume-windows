//! Shared page lifecycle. A Page lives across visits, a View borrows one mounted tree.
use crate::{
    bridge::{Answer, Call},
    data::{Data, Read},
    faults::guard,
    header::Shell,
    pages::PageSpec,
    plug::WindowPlug,
};
use car_platform::ui::{
    Drawn,
    desktop::{Native, Picked},
    text::Typesetter,
    window::Event,
};
pub use car_ui::{callout::Callout, skeleton::Wait, tip::Tip, tree::Label};
use car_ui::{
    chrome::Spoken,
    clock::Clock,
    controls::{
        Ability, Control,
        button::{Button, Weight},
    },
    dialog::{Dialog, Outcome},
    layout::{Measuring, Style},
    paint::Skin,
    theme::{TextSize, Theme},
    tree::{NodeId, Room, Tree},
};
use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};
mod edit_menu;
mod edition;
mod fact;
mod install;
pub use fact::Fact;
pub(crate) use install::LastRun;
pub use install::{Ended, Setup};
pub(crate) fn choice(part: car_ui::list::providers::Part) -> Option<usize> {
    if let car_ui::list::providers::Part::Choice(i) = part {
        Some(i)
    } else {
        None
    }
}
pub type Key = &'static str;
pub type Factory = Box<dyn FnOnce(&Typesetter, Measuring<'_>, Room, &Skin) -> Drawn<Dialog>>;
pub enum Ask {
    Dialog(Factory),
    Windows(Native),
}
pub enum ResultOf {
    Dialog(Outcome, Option<bool>),
    Windows(Picked),
    Setup(Ended),
    Unavailable,
    /// The install was held back: it closes this window, and something in it is not saved.
    Unsaved(String),
    /// Not an answer: the dialog is open still, and calls its page (`Session::call`).
    Called,
}
pub enum Message {
    Press(Key),
    Input(Event, Option<Key>),
    Access(Key, car_ui::access::Act),
    Virtual(Key, car_ui::access::Act, car_ui::list::providers::Part),
    Reply(Key, Answer),
    Answered(Key, ResultOf),
    Tool(Key, car_machine::json::Value),
    Tick,
    Shown,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Work {
    Action,
    /// An action whose control SetBusy leaves alone: it is sent beside the one in flight, and counts as one.
    Beside,
    Card,
    Read,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Installation {
    #[default]
    Idle,
    Finished,
    Running,
}
pub enum VersionFact {
    Installing,
    Restore,
    Installed(String),
}
pub enum Effect {
    Version(VersionFact),
    Demo(Box<crate::data::Demo>),
    DemoTick,
    /// The new version's Dashboard is open, or on its way: this one closes.
    Close,
    /// Run in the setup window, over this one. `Answered` says how it ended.
    Setup(Key, Setup),
    Tool(Key, car_machine::json::Value),
    Ask(Key, Ask),
    /// Asked over the dialog this page has open, which stays under it as it is and takes the focus back; as `Ask`, where
    /// that dialog has gone meanwhile.
    Over(Key, Ask),
    Call(Key, Call, Work),
    Show(Key),
    Refresh,
    Supplements,
    AfterChange,
    /// A row of the edition's own was opened in this list: its part of the page looks at once, not at the next tick.
    Opened,
    Enabled(bool),
    /// Re-read just the status, or the settings after saving or restoring.
    Status,
    DescriptionFailed,
    Settings(Vec<car_machine::json::Value>),
    /// An edit has moved mouse handling to the page, until release or Uncaptured.
    Capture(bool),
    Starting,
    Started(Option<Key>),
    Section(Key),
    Period(Option<u32>),
    Preview(String),
    Focus(Key),
    Rebuild,
}
pub struct DialogAction {
    pub id: NodeId,
    pub act: car_ui::access::Act,
    pub part: Option<car_ui::list::providers::Part>,
}
pub trait Page {
    fn version(&mut self, _fact: VersionFact, _data: &Data) {}
    fn installation(&self) -> Installation {
        Installation::Idle
    }
    fn hidden(&mut self) {}
    fn dialog_access(
        &mut self,
        _key: Key,
        _s: &car_ui::dialog::Session,
        _request: &DialogAction,
    ) -> bool {
        false
    }
    /// Resolve virtual children while their owning tree and its layout are current.
    fn perform(&mut self, m: Message, v: &mut View<'_>, out: &mut Vec<Effect>) {
        self.receive(m, v.data, out)
    }
    fn build(&mut self, view: &mut View<'_>);
    /// A list extension can request selection, but only the owning table
    /// can update its selection, actions and details together.
    fn take_selection(&mut self, _view: &View<'_>) -> Option<Message> {
        None
    }
    fn update(&mut self, _view: &mut View<'_>) {}
    fn draft_write(&self, _tag: Key) -> bool {
        false
    }
    fn settle(&mut self, _key: Key, _composing: bool) -> Option<bool> {
        None
    }
    fn prepare_dialog(&mut self, _key: Key, _plug: &dyn WindowPlug) {}
    fn receive(&mut self, _message: Message, _data: &Data, _out: &mut Vec<Effect>) {}
    fn input(
        &mut self,
        _event: &Event,
        _target: Option<Key>,
        _view: &mut View<'_>,
        _out: &mut Vec<Effect>,
    ) -> bool {
        false
    }
    fn dialog(
        &mut self,
        _key: Key,
        _session: &car_ui::dialog::Session,
        _event: Option<&Event>,
        _data: &Data,
        _out: &mut Vec<Effect>,
    ) {
    }
    /// Hidden pages with an outstanding worker still receive Tick.
    fn working(&self) -> bool {
        false
    }
    fn dirty(&self) -> bool {
        false
    }
    /// A draft in an extension belongs to the tab that hosts it.
    fn draft_tab(&self) -> Option<(Key, String)> {
        None
    }
    fn awaiting_row(&self, _generation: u64) -> bool {
        false
    }
    fn reopen_note(&self) -> bool {
        false
    }
    fn render(
        &mut self,
        _frame: car_ui::render_job::window::Frame<'_>,
        _v: &mut View<'_>,
        _answers: &car_ui::render_job::Answers,
        _notes: &mut Vec<String>,
    ) {
    }
}
#[derive(Default)]
pub struct Empty;
impl Page for Empty {
    fn build(&mut self, _: &mut View<'_>) {}
}

mod nodes;
mod places;
pub use nodes::Nodes;
pub use places::Places;
mod view;
pub use view::View;
#[derive(Default)]
struct Saved {
    whose: Vec<String>,
    focus: Option<Key>,
    scroll: f32,
}
struct PendingCall {
    page: Key,
    tag: Key,
    work: Work,
    update: bool,
    stopping: bool,
    message: Option<String>,
}

#[derive(Default)]
pub struct Book {
    pages: HashMap<Key, Box<dyn Page>>,
    saved: HashMap<Key, Saved>,
    current: Option<Key>,
    extension: Option<(Key, NodeId)>,
    owners: HashMap<Key, Key>,
    pending: HashMap<u64, PendingCall>,
    next: u64,
    effects: VecDeque<(Key, Effect)>,
    pub dialogs: VecDeque<(Key, Key, Ask)>,
    pub over: VecDeque<(Key, Key, Ask)>,
    pub focus: Option<Key>,
    pub(crate) reopen_focus: Option<String>,
    pub rebuild: bool,
    pub(crate) look_changed: bool,
    pub(crate) composing: bool,
    pub(crate) deferred_note: bool,
    pub(crate) close: bool,
    closing: bool,
    pub(crate) retry: Option<Vec<Key>>,
    pub(crate) setup: Option<(Key, Key, Setup)>,
    /// What the setup window over this one is at, and whether it is to close its finished page.
    pub(crate) shown: Installation,
    pub(crate) dismissed: bool,
    pub capture: Option<bool>,
    drag: Option<Key>,
    worker_busy: bool,
    edition: edition::Edition,
}
impl Book {
    pub fn page(&mut self, spec: PageSpec) -> &mut dyn Page {
        self.pages
            .entry(spec.name)
            .or_insert_with(spec.create)
            .as_mut()
    }
    pub fn mount(&mut self, spec: PageSpec, v: &mut View<'_>) {
        self.drag = None;
        let newly_exposed =
            self.current == Some("overview") && spec.name == "overview" && self.extension.is_none();
        if let Some(old) = self.current.replace(spec.name)
            && old != spec.name
            && let Some(page) = self.pages.get_mut(old)
        {
            page.hidden();
        }
        self.owners.clear();
        let page = self.page(spec);
        guard(|| {
            page.build(v);
            page.update(v);
        });
        use crate::plug::ListKind;
        let extra = match spec.name {
            "overview" if self.tabs_ready() => v.plug.overview_cards(),
            "diagnostics" if self.tabs_ready() => v.plug.diagnostics_cards(),
            "pending" => v.plug.list_ext(ListKind::Pending).and_then(|e| e.parts()),
            "history" => v.plug.list_ext(ListKind::History).and_then(|e| e.parts()),
            _ => None,
        };
        self.extension = extra.zip(v.nodes.extension).map(|(e, host)| {
            let original = v.host;
            v.host = host;
            let from = v.nodes.named.len();
            let p = self.page(e);
            guard(|| p.build(v));
            guard(|| self.update_extension(e.name, v));
            if spec.name == "overview" {
                edition::place_facts(v);
            }
            for &(key, _) in &v.nodes.named[from..] {
                self.owners.insert(key, e.name);
            }
            v.host = original;
            (e.name, host)
        });
        if newly_exposed && let Some((name, _)) = self.extension {
            self.deliver(name, Message::Shown, v.data);
        }
        self.warm(v);
        self.focus = self
            .focus
            .filter(|name| v.nodes.id(name).is_some())
            .or_else(|| self.saved.get(spec.name).and_then(|s| s.focus));
    }
    pub fn remember(&mut self, s: &Shell, focus: Option<NodeId>) {
        if let Some(name) = self.current {
            self.saved.insert(
                name,
                Saved {
                    focus: focus.and_then(|id| s.nodes.key(id)),
                    whose: focus.map(|id| s.tree.whose(id)).unwrap_or_default(),
                    scroll: s
                        .nodes
                        .scroll
                        .and_then(|id| s.tree.page(id))
                        .map_or(0., |p| p.target() as f32 / s.room.scale),
                },
            );
        }
    }
    pub(crate) fn take_focus(&mut self, s: &Shell) -> Option<NodeId> {
        let key = self.focus.take()?;
        if let Some(saved) = self.current.and_then(|name| self.saved.get_mut(name))
            && saved.focus == Some(key)
            && !saved.whose.is_empty()
        {
            // Restore only once. A later press has its own target.
            let whose = std::mem::take(&mut saved.whose);
            return s
                .nodes
                .named
                .iter()
                .find_map(|&(k, id)| (key == k && s.tree.whose(id) == whose).then_some(id));
        }
        s.nodes.id(key)
    }
    pub fn restore(&self, s: &mut Shell) {
        if let Some(id) = s.nodes.scroll
            && let Some(saved) = self.current.and_then(|k| self.saved.get(k))
        {
            s.tree
                .scroll(id, |p| p.jump((saved.scroll * s.room.scale).round() as i32));
        }
    }
    pub(crate) fn opening(&self, d: &Data) -> bool {
        self.asks()
            || (d.page == "pending"
                && (d.queued_row.is_some()
                    || d.row_request.is_some()
                        && self
                            .pages
                            .get("pending")
                            .is_none_or(|p| p.awaiting_row(d.row_generation))))
    }
    pub fn current(&self) -> Option<Key> {
        self.current
    }
    pub(crate) fn stopping(&self) -> bool {
        self.pending.values().any(|p| p.stopping)
    }
    pub(crate) fn saving(&self) -> bool {
        self.pending
            .values()
            .any(|p| p.page == "settings" && matches!(p.tag, "save" | "startup.read" | "startup"))
    }
    /// The window that is up says it best; around it, the page that asked for it does.
    pub(crate) fn installation(&self) -> Installation {
        if self.shown != Installation::Idle {
            return self.shown;
        }
        self.pages
            .values()
            .map(|p| p.installation())
            .max()
            .unwrap_or_default()
    }
    pub(crate) fn dismiss_finish(&mut self) {
        self.dismissed = self.shown == Installation::Finished
    }
    pub fn note(&self) -> bool {
        self.deferred_note || self.pages.values().any(|p| p.reopen_note())
    }
    fn update_extension(&mut self, key: Key, v: &mut View<'_>) {
        if let Some(selection) = self.pages.get_mut(key).unwrap().take_selection(v) {
            self.perform(selection, v);
            self.pages.get_mut(self.current.unwrap()).unwrap().update(v);
        }
        self.pages.get_mut(key).unwrap().update(v);
    }
    pub fn update(&mut self, v: &mut View<'_>) {
        if let Some(p) = self.current.and_then(|name| self.pages.get_mut(name)) {
            guard(|| p.update(v));
        }
        if let Some((key, host)) = self.extension {
            let original = v.host;
            v.host = host;
            guard(|| self.update_extension(key, v));
            v.host = original;
        }
    }
    pub fn render(
        &mut self,
        frame: car_ui::render_job::window::Frame<'_>,
        v: &mut View<'_>,
        answers: &car_ui::render_job::Answers,
        notes: &mut Vec<String>,
    ) {
        if let Some(p) = self.current.and_then(|k| self.pages.get_mut(k)) {
            p.render(frame, v, answers, notes)
        }
        if let Some((key, host)) = self.extension {
            let old = v.host;
            v.host = host;
            self.pages
                .get_mut(key)
                .unwrap()
                .render(frame, v, answers, notes);
            v.host = old;
        }
    }
    /// A reply may belong to a page that is no longer mounted.
    pub(crate) fn next_dialog(&mut self, plug: &dyn WindowPlug) -> Option<(Key, Key, Ask)> {
        let next = self.over.pop_front().or_else(|| self.dialogs.pop_front())?;
        Some(self.prepared(next, plug))
    }
    /// What `page` asks over the dialog of its that is open.
    pub(crate) fn next_over(
        &mut self,
        page: Key,
        plug: &dyn WindowPlug,
    ) -> Option<(Key, Key, Ask)> {
        let next = self.over.iter().position(|(owner, ..)| *owner == page)?;
        let next = self.over.remove(next)?;
        Some(self.prepared(next, plug))
    }
    fn prepared(&mut self, next: (Key, Key, Ask), plug: &dyn WindowPlug) -> (Key, Key, Ask) {
        if let Some(page) = self.pages.get_mut(next.0) {
            page.prepare_dialog(next.1, plug);
        }
        next
    }
    pub(crate) fn asks(&self) -> bool {
        !self.dialogs.is_empty() || !self.over.is_empty()
    }
    pub fn dialog(
        &mut self,
        page: Key,
        key: Key,
        session: &car_ui::dialog::Session,
        event: Option<&Event>,
        d: &Data,
    ) {
        if let Some(e) = event {
            self.note_input(e);
        }
        let mut effects = vec![];
        if let Some(p) = self.pages.get_mut(page) {
            guard(|| p.dialog(key, session, event, d, &mut effects));
        }
        self.effects.extend(effects.into_iter().map(|e| (page, e)));
    }
    pub fn input(&mut self, event: &Event, key: Option<Key>, v: &mut View<'_>) -> bool {
        self.note_input(event);
        let drag = match event {
            Event::Pointer(_) | Event::Uncaptured | Event::Focus(false) => self.drag,
            _ => None,
        };
        let Some(k) = drag
            .or_else(|| key.and_then(|key| self.owners.get(key).copied()))
            .or(self.current)
        else {
            return false;
        };
        let mut effects = vec![];
        let host = v.host;
        if let Some((ext, id)) = self.extension
            && ext == k
        {
            v.host = id;
        }
        let used = self
            .pages
            .get_mut(k)
            .unwrap()
            .input(event, key, v, &mut effects);
        v.host = host;
        // One pump may contain both the initial press and a move outside the card.
        // And the press and a key after it, which is for what was pressed.
        let pressed = matches!(
            event,
            Event::Pointer(car_platform::ui::window::Pointer::Down { .. })
        );
        for e in effects {
            if let Effect::Capture(on) = e {
                self.set_capture(k, on);
            } else if let Effect::Focus(name) = e
                && pressed
            {
                self.focus = Some(name)
            } else {
                self.effects.push_back((k, e));
            }
        }
        if matches!(event, Event::Uncaptured | Event::Focus(false)) && self.drag.is_some() {
            self.set_capture(k, false);
        }
        used
    }
    pub fn perform(&mut self, m: Message, v: &mut View<'_>) {
        let (Message::Access(key, _) | Message::Virtual(key, ..)) = &m else {
            return;
        };
        let Some(owner) = self.owners.get(key).copied().or(self.current) else {
            return;
        };
        let Some(page) = self.pages.get_mut(owner) else {
            return;
        };
        let host = v.host;
        if let Some((ext, id)) = self.extension
            && ext == owner
        {
            v.host = id
        }
        let mut out = vec![];
        self.retry = None;
        page.perform(m, v, &mut out);
        v.host = host;
        self.effects.extend(out.into_iter().map(|e| (owner, e)));
    }
    pub fn send(&mut self, m: Message, d: &Data) {
        if matches!(m, Message::Tick) {
            if d.demo.is_some() {
                self.effects.push_back(("diagnostics", Effect::DemoTick));
            }
            let mut hidden: Vec<_> = self
                .pages
                .iter()
                .filter_map(|(&k, p)| {
                    (Some(k) != self.current
                        && self.extension.is_none_or(|(e, _)| e != k)
                        && (p.working() || self.edition.tick(k)))
                    .then_some(k)
                })
                .collect();
            hidden.sort_unstable();
            for k in hidden {
                self.deliver(k, Message::Tick, d)
            }
        }
        if let Message::Press(key)
        | Message::Access(key, _)
        | Message::Virtual(key, ..)
        | Message::Input(_, Some(key)) = &m
            && let Some(owner) = self.owners.get(key)
        {
            self.deliver(owner, m, d);
            return;
        }
        if let Some((ext, _)) = self.extension {
            match &m {
                Message::Tick => self.deliver(ext, Message::Tick, d),
                Message::Shown => self.deliver(ext, Message::Shown, d),
                _ => {}
            }
        }
        if let Some(k) = self.current {
            self.deliver(k, m, d)
        }
    }
    pub fn deliver(&mut self, k: Key, m: Message, d: &Data) {
        self.note_message(&m);
        if let Some(p) = self.pages.get_mut(k) {
            let mut out = Vec::new();
            // What it asked for before it failed is done all the same.
            guard(|| p.receive(m, d, &mut out));
            self.effects.extend(out.into_iter().map(|e| (k, e)));
        }
    }
    fn set_capture(&mut self, owner: Key, on: bool) {
        self.drag = on.then_some(owner);
        self.capture = Some(on);
    }
    pub fn flush(&mut self, d: &mut Data, ms: u64) {
        let working = self.pages.values().any(|p| p.working());
        if working != self.worker_busy {
            self.worker_busy = working;
            d.busy.change(false, working)
        }
        while let Some((k, e)) = self.effects.pop_front() {
            let mounted =
                self.current == Some(k) || self.extension.is_some_and(|(name, _)| name == k);
            match e {
                Effect::Version(fact) => {
                    if let Some(diagnostics) = self.pages.get_mut("diagnostics") {
                        diagnostics.version(fact, d);
                    }
                }
                Effect::Tool("demo", _) => self
                    .effects
                    .push_front((k, Effect::Call("demo", Call::read("demo"), Work::Action))),
                Effect::Demo(mut demo) => {
                    d.snapshot_revision += 1;
                    demo.select = Some(d.snapshot_revision);
                    d.demo = Some(*demo);
                    self.effects.push_front((k, Effect::Show("pending")));
                }
                Effect::DemoTick => {
                    if d.demo_tick() {
                        self.effects.push_front((k, Effect::Show("history")));
                    }
                }
                Effect::Tool(key, payload) => {
                    self.pages
                        .entry("tools")
                        .or_insert_with(crate::tools::create);
                    self.deliver("tools", Message::Tool(key, payload), d);
                }
                Effect::Ask(key, q) => self.dialogs.push_back((k, key, q)),
                Effect::Over(key, q) => self.over.push_back((k, key, q)),
                Effect::Call(key, c, work) => self.submit(k, key, c, work, d),
                Effect::Status => d.ask(Read::Status),
                Effect::DescriptionFailed => d.description_failed(),
                Effect::Settings(schema) => d.reload_defaults(schema),
                Effect::Capture(on) if mounted => self.set_capture(k, on),
                Effect::Enabled(value) => d.enabled = Some(value),
                Effect::Starting => {
                    d.start_hold = true;
                    d.busy.starting = true;
                }
                Effect::Started(detail) => {
                    d.next_detail = detail;
                    d.busy.starting = false;
                    d.ask(Read::Status);
                }
                Effect::Refresh => d.f5(),
                Effect::Close => self.close = !self.dirty(),
                Effect::Setup(key, setup) => self.offer_setup(k, key, setup, d),
                Effect::Supplements => d.diagnostics(),
                Effect::AfterChange => d.after_change(),
                Effect::Opened => {
                    if let Some((part, _)) = self.extension {
                        self.deliver(part, Message::Tick, d)
                    }
                }
                Effect::Section(section) => d.select_section(section),
                Effect::Period(days) => d.period(days),
                Effect::Preview(body) => d.schedule_preview(ms, body),
                Effect::Show(name) => {
                    d.show(name, ms);
                    self.rebuild = true
                }
                Effect::Focus(name) if mounted => self.focus = Some(name),
                Effect::Rebuild if mounted => self.rebuild = true,
                _ => {}
            }
        }
        // Include commands accepted in the same pump as Close, and a pause
        // that first had to find out whether recovery was enabled.
        if self.close || self.closing {
            self.closing = self.stopping();
            self.close = !self.closing;
        }
    }
}
/// For what is laid out in `room`, on the pixels of its screen: a dialog on another screen measures with the same setter.
pub fn measure(setter: &Typesetter, room: Room) -> Measuring<'_> {
    setter.set_scale(room.scale);
    Measuring {
        measure: setter,
        text: TextSize::default(),
        scale: room.scale,
    }
}
#[cfg(test)]
mod tests;
