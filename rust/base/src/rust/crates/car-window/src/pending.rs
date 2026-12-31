//! PendingSteps. Only the mounted page writes countdowns and checks.
use crate::{
    actions::{
        self, Action, Actions,
        table::{self, LIST, Table, column},
    },
    data::Data,
    display::{Words, text, yes},
    page::{Effect, Key, Message, Page, View},
    plug::ListKind,
};
use car_machine::json::Map;
use car_platform::ui::{
    Rect,
    window::{Event, Pointer},
};
use car_ui::{
    chrome::Spoken,
    controls::button::{Button, Weight},
    dialog::Session,
    layout::{Edges, Kind, Style},
    list::{Event as Hit, List},
    render_job::{Answers, window::Frame},
    theme::{Role, Token},
    tree::{Change, Label, NodeId, Paint, Widget},
};
use std::{cell::RefCell, rc::Rc};
#[path = "pending/explain.rs"]
mod explain;
#[cfg(test)]
#[path = "pending/gaps.rs"]
mod gaps;
#[cfg(test)]
#[path = "pending/held_tests.rs"]
mod held_tests;
#[path = "pending/menu.rs"]
mod menu;
#[cfg(test)]
#[path = "pending/pool_tests.rs"]
mod pool_tests;
#[path = "pending/render.rs"]
mod render;
#[cfg(test)]
#[path = "pending/tests.rs"]
mod tests;
use explain::{Checks, Gates};
pub(crate) use menu::Popup;
pub(crate) fn menus(t: &car_ui::tree::Tree) -> Option<Rc<RefCell<Popup>>> {
    let mut found = None;
    t.walk(|s| {
        if let Some(layer) = t.get::<Layer>(s.id) {
            found = Some(layer.0.clone())
        }
    });
    found
}
const BUTTONS: [(Key, Action, Key); 6] = [
    ("pending.retry", Action::Retry, "action.retry_now"),
    (
        "pending.cancel_recovery",
        Action::Cancel,
        "action.cancel_recovery",
    ),
    ("pending.timeline", Action::Timeline, "action.timeline"),
    ("pending.thread", Action::Thread, "action.thread_off"),
    ("pending.cancel_all", Action::All, "action.cancel_all"),
    ("pending.rescan", Action::Rescan, "action.rescan"),
];
pub fn create() -> Box<dyn Page> {
    Box::<Pending>::default()
}
#[derive(Default)]
struct Pending {
    locale: String,
    list: Table,
    order: actions::order::Order,
    actions: Actions,
    revision: Option<u64>,
    tick: bool,
    dirty: bool,
    busy: bool,
    request: Option<String>,
    spent: Option<u64>,
    select: Option<String>,
    awaiting: Option<String>,
    popup: Rc<RefCell<Popup>>,
    scroll: Rc<RefCell<car_ui::scroll::Scroller>>,
    still: render::Still,
}
struct Layer(Rc<RefCell<Popup>>);
impl Widget for Layer {
    fn menus(&self, visit: &mut dyn FnMut(&car_ui::menu::Menu, Rect)) {
        let popup = self.0.borrow();
        if popup.target.is_some() && popup.native.is_none() {
            for (m, r) in &popup.levels {
                if m.is_open() {
                    visit(m, *r)
                }
            }
        }
    }
    fn overhang(&self) -> f32 {
        self.0.borrow().overhang()
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        self.0.borrow().paint(p, r)
    }
}
fn label(v: &mut View<'_>, parent: NodeId, key: Key, style: Style) {
    let id = v
        .tree
        .add(
            parent,
            style,
            Some(Box::new(Label::new("", Role::Body, Token::Secondary))),
        )
        .unwrap();
    v.nodes.name(key, id);
}
impl Pending {
    fn explain(&self, v: &mut View<'_>, split: NodeId) {
        let l = v.tree.get::<List>(v.nodes.id(LIST).unwrap()).unwrap();
        let need = l.columns.iter().map(|c| c.heading).sum::<f32>();
        let width = (v.room.width as f32 / v.room.scale - 33. - 14. - 16. - need).clamp(200., 256.);
        let card = v
            .tree
            .add(
                split,
                column()
                    .pad(Edges::of(16., 18.))
                    .least(width, 0.)
                    .widest(width),
                Some(Box::new(crate::header::Card)),
            )
            .unwrap();
        v.nodes.name("pending.explain", card);
        let title = v.word("explain.title");
        v.tree.add(
            card,
            Style::default(),
            Some(Box::new(Label::new(&title, Role::Title, Token::Ink))),
        );
        // MakeCard's heading and Value have separate margins. Each Pad rounds
        // independently, even when the line for the last check is empty.
        v.tree.add(card, Style::default().least(0., 10.), None);
        v.tree.add(card, Style::default().least(0., 3.), None);
        label(v, card, "pending.as_of", Style::default());
        v.tree.add(card, Style::default().least(0., 3.), None);
        let gates = v
            .tree
            .add(
                card,
                Style::default().grow(1),
                Some(Box::new(Gates {
                    scroll: self.scroll.clone(),
                    title,
                    ..Default::default()
                })),
            )
            .unwrap();
        v.nodes.name("pending.gates", gates);
    }
    fn any(&self) -> bool {
        self.list
            .rows
            .iter()
            .any(|(r, _)| actions::real(r.record().to_row()))
    }
    fn details(&mut self, v: &mut View<'_>) {
        let w = Words {
            locale: v.locale,
            data: v.data,
        };
        let row = self.list.chosen();
        let standard = !row.is_some_and(actions::edition);
        let any = self.any();
        let mut stops = vec![];
        for (k, action, _) in BUTTONS {
            let id = v.nodes.id(k).unwrap();
            let shown = standard || matches!(action, Action::All | Action::Rescan);
            v.tree.show(id, shown);
            v.enable(id, shown && action.offered(row, any, w.data.now));
            if action == Action::Thread {
                let s = w.s(if row.is_none_or(actions::on) {
                    "action.thread_off"
                } else {
                    "action.thread_on"
                });
                v.tree.change::<Spoken<Button>>(id, |b| b.0.set_text(&s))
            }
            if shown {
                stops.push(id)
            }
        }
        let buttons = BUTTONS.map(|(k, _, _)| v.nodes.id(k).unwrap());
        v.nodes.stops.retain(|id| !buttons.contains(id));
        v.nodes.stops.splice(1..1, stops);
        let checks = Checks::read(v, row);
        let id = v.nodes.id("pending.as_of").unwrap();
        v.tree.change::<Label>(id, |l| l.set_text(&checks.as_of));
        v.tree
            .change::<Gates>(v.nodes.id("pending.gates").unwrap(), |g| {
                if g.checks == checks {
                    return None;
                }
                g.checks = checks;
                Some(Change::Look)
            });
        let list = v.tree.get::<List>(v.nodes.id(LIST).unwrap()).unwrap();
        let note = if let Some(demo) = &v.data.demo
            && row.is_some_and(|m| crate::display::yes(m, "demo"))
        {
            demo.note.clone()
        } else {
            self.actions
                .note(&w, self.list.selected.as_deref(), list.rows())
        };
        let id = v.nodes.id("pending.note").unwrap();
        v.tree.show(id, !note.is_empty());
        v.tree.change::<Label>(id, |l| l.set_text(&note));
    }
    fn remember_request(&mut self, d: &Data) {
        if self.spent != Some(d.row_generation)
            && let Some(s) = &d.row_request
        {
            self.request = Some(s.clone());
            self.spent = Some(d.row_generation);
        }
    }
    fn ask_row(&mut self, w: &Words<'_>, out: &mut Vec<Effect>) {
        let d = w.data;
        if d.page != "pending" {
            return;
        }
        self.remember_request(d);
        if d.busy.waiting() || self.actions.awaiting().is_some() {
            return;
        }
        let Some(asked) = self.request.take().filter(|s| crate::reopen::row(s)) else {
            return;
        };

        let mut parts = asked.split(':');
        let a = if parts.next() == Some("once_words") {
            Action::Once
        } else {
            Action::Message
        };
        let id = parts.next().unwrap();
        let Some(car_surface::wire::Part::Got(rows)) = d.snapshot.as_ref().map(|s| &s.pending)
        else {
            return;
        };
        let Some(m) = rows
            .iter()
            .map(|r| r.record().to_row())
            .find(|r| text(r, "interruption_id") == Some(id))
        else {
            return;
        };
        if text(m, "thread_id") == parts.next() && a.offered(Some(m), false, d.now) {
            self.select = Some(id.into());
            self.actions.start(a, Some(m), false, w, out)
        }
    }
    fn menu(&mut self, v: &mut View<'_>, k: &str, e: &Event, out: &mut Vec<Effect>) {
        let Some(row) = self.list.row(k) else { return };
        let m = row.record().to_row();
        if actions::edition(m) {
            if matches!(e, Event::Pointer(Pointer::Down { twice: true, .. }))
                && let Some(ext) = v.plug.list_ext(ListKind::Pending)
                && ext.open(row)
            {
                out.push(Effect::Opened)
            }
            return;
        }
        // A contrast SoftMenu needs the native owner. Never route an invisible menu.
        if (v.theme.is_contrast() && v.nodes.origin.is_none())
            || !actions::real(m)
            || text(m, "thread_id").is_none()
        {
            return;
        }
        let point = match e {
            Event::Pointer(Pointer::Down { at, .. }) | Event::Menu(Some(at)) => Some(*at),
            _ => None,
        };
        let p = point.unwrap_or_else(|| render::anchor(v, k));
        *self.popup.borrow_mut() = Popup::open(v, m, p, point.is_none());
        v.tree.mark(v.nodes.id("pending.menu").unwrap())
    }
    fn handle_hit(
        &mut self,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
        old: Option<String>,
        hit: Option<Hit>,
        e: &Event,
    ) {
        let hit = if let Some(Hit::Open(k)) = hit {
            let id = v.nodes.id(LIST).unwrap();
            let at = table::at(v, id);
            let mut target = None;
            v.tree.change::<List>(id, |l| {
                table::select(l, at, Some(&k));
                target = l.context(at, car_ui::list::Context::Menu);
                Some(Change::Look)
            });
            self.list.remember(v);
            target
        } else {
            hit
        };
        if old != self.list.selected {
            self.actions.selected();
            self.dirty = true
        }
        match hit {
            Some(Hit::Heading(i)) => {
                self.order.click(i);
                self.revision = None;
            }
            Some(Hit::Toggle(k)) => {
                let row = self.list.row(&k).map(|r| r.record().to_row());
                self.actions.start(
                    Action::Switch,
                    row,
                    false,
                    &Words {
                        locale: v.locale,
                        data: v.data,
                    },
                    out,
                )
            }
            Some(Hit::Menu(k)) => self.menu(v, &k, e, out),
            _ => {}
        }
    }
    fn popup_input(&mut self, e: &Event, v: &mut View<'_>, out: &mut Vec<Effect>) -> bool {
        let mut pop = self.popup.borrow_mut();
        if pop.target.is_none() {
            return false;
        }
        let (used, action) = pop.route(v, e);
        let id = v.nodes.id(LIST).unwrap();
        if let Some(a) = action {
            let target = v.tree.get::<List>(id).and_then(List::menu_target);
            if let Some(r) = &pop.target
                && target
                    .and_then(|t| self.list.row(&t.key))
                    .is_some_and(|current| {
                        let m = current.record().to_row();
                        table::key(m) == table::key(r)
                            && text(m, "thread_id") == text(r, "thread_id")
                    })
            {
                self.actions.start(
                    a,
                    Some(r),
                    self.any(),
                    &Words {
                        data: v.data,
                        locale: v.locale,
                    },
                    out,
                );
            }
            pop.close(v);
        }
        if pop.target.is_none() {
            v.tree.change::<List>(id, |l| {
                l.dismiss_menu();
                None
            })
        }
        drop(pop);
        if used {
            v.tree.mark(v.nodes.id("pending.menu").unwrap())
        }
        used
    }
}
impl Page for Pending {
    fn awaiting_row(&self, generation: u64) -> bool {
        self.spent != Some(generation) || self.request.is_some()
    }
    fn perform(&mut self, m: Message, v: &mut View<'_>, out: &mut Vec<Effect>) {
        match m {
            Message::Virtual(LIST, a, p) => {
                let old = self.list.selected.clone();
                let hit = self.list.perform(v, a, &p);
                self.handle_hit(v, out, old, hit, &Event::Beat)
            }
            Message::Virtual("pending.menu", a, car_ui::list::providers::Part::Entry(level, i)) => {
                self.popup.borrow_mut().requested = Some((level, i, a));
                self.popup_input(&Event::Beat, v, out);
            }
            _ => self.receive(m, v.data, out),
        }
    }
    fn build(&mut self, v: &mut View<'_>) {
        self.locale = v.locale.into();
        self.revision = None;
        self.awaiting = None;
        self.popup = Default::default();
        self.scroll.borrow_mut().release(false);
        let root = table::body(v);
        let split = self.list.build(v, root, true);
        self.explain(v, split);
        let row = v
            .tree
            .add(
                root,
                Style::of(Kind::Wrap {
                    gap: 6.,
                    line_gap: 0.,
                })
                .pad(Edges {
                    top: 12.,
                    ..Default::default()
                }),
                None,
            )
            .unwrap();
        // The edition's rows bring their own buttons: the chosen row's kind has one slot, which the edition holds.
        let edition = v.plug.list_ext(ListKind::Pending).is_some();
        let kind = edition.then(|| {
            let line = Kind::Row {
                gap: 6.,
                place: car_ui::layout::Place::Centre,
            };
            let kind = v.tree.add(row, Style::of(line), None).unwrap();
            v.nodes.name("pending.kind", kind);
            kind
        });
        for (key, action, word) in BUTTONS {
            let bulk = matches!(action, Action::All | Action::Rescan);
            let s = if action == Action::Cancel {
                actions::cancel_word(&Words {
                    locale: v.locale,
                    data: v.data,
                })
            } else {
                v.word(word)
            };
            let id = v.button(
                kind.filter(|_| !bulk).unwrap_or(row),
                key,
                &s,
                if action == Action::Retry {
                    Weight::Primary
                } else {
                    Weight::Plain
                },
            );
            if action == Action::Thread {
                let width = ["action.thread_on", "action.thread_off"]
                    .into_iter()
                    .map(|k| {
                        Button::new(v.word(k), Weight::Plain)
                            .widths(&v.measure)
                            .ideal
                    })
                    .fold(0., f32::max);
                // In whole pixels, as the button itself is: the same with either of its words.
                let width = v.measure.up(width) as f32 / v.room.scale;
                v.tree.set_style(id, Style::default().least(width, 0.))
            }
        }
        if edition {
            v.nodes.extension = v.tree.add(
                row,
                Style::of(Kind::Wrap {
                    gap: 6.,
                    line_gap: 0.,
                }),
                None,
            )
        }
        label(
            v,
            row,
            "pending.note",
            Style::default().pad(Edges {
                start: 4.,
                top: 8.,
                ..Default::default()
            }),
        );
        let id = v
            .tree
            .add(
                v.host,
                Style::default(),
                Some(Box::new(Layer(self.popup.clone()))),
            )
            .unwrap();
        v.nodes.name("pending.menu", id);
        crate::timeline::mount(v);
    }
    fn update(&mut self, v: &mut View<'_>) {
        self.actions.timeline.update(v);
        if let Some((id, key)) = crate::tools::take_pending_note() {
            self.actions.tool_note(id, v.word(key));
            self.dirty = true;
        }
        if self.popup.borrow().due(v) {
            self.popup.borrow_mut().route(v, &Event::Beat);
            v.tree.mark(v.nodes.id("pending.menu").unwrap());
        }
        if std::mem::take(&mut self.actions.usage_asked) {
            v.plug.usage_asked()
        }
        let id = v.nodes.id(LIST).unwrap();
        let place = table::at(v, id);
        let d = v.data;
        self.remember_request(d);
        let changed = self.revision != Some(d.snapshot_revision);
        if changed || self.tick && v.plug.list_ext(ListKind::Pending).is_some() {
            self.revision = Some(d.snapshot_revision);
            let rows = table::records(v, true);
            let empty = v.word(if rows.is_some() {
                "pending.empty"
            } else {
                d.unreadable()
            });
            self.list.rows = rows.unwrap_or_default();
            let sort = self.order.pending(&mut self.list.rows, v.locale);
            self.list.write(v, &empty, sort, false);
            if self.popup.borrow().target.is_some()
                && v.tree.get::<List>(id).unwrap().menu_target().is_none()
            {
                self.popup.borrow_mut().close(v);
                v.tree.mark(v.nodes.id("pending.menu").unwrap())
            }
            self.dirty = true;
        } else if self.tick {
            self.dirty = true;
            let w = Words {
                locale: v.locale,
                data: d,
            };
            v.tree.change::<List>(id, |l| {
                let mut change = None;
                for (r, line) in &mut self.list.rows {
                    let m = r.record().to_row();
                    if actions::edition(m) {
                        continue;
                    }
                    let next = table::countdown(&w, m);
                    if next != line.cells[3] {
                        line.cells[3] = next;
                        change = l.update_row(place, line.clone())
                    }
                }
                change
            })
        }
        self.tick = false;
        if let Some(k) = self.select.take() {
            v.tree.change::<List>(id, |l| {
                table::select(l, place, Some(&k));
                Some(Change::Look)
            });
            self.list.remember(v);
            self.dirty = true
        }
        let awaiting = self.actions.awaiting();
        if self.awaiting.as_deref() != awaiting {
            v.tree.change::<List>(id, |l| {
                if let Some(was) = self.awaiting.take() {
                    l.awaiting(v.clock, &was, false);
                }
                self.awaiting = awaiting.map(str::to_owned);
                if let Some(k) = awaiting {
                    l.awaiting(v.clock, k, true);
                }
                Some(Change::Look)
            });
        }
        self.list.update(v);
        if self.dirty || self.busy != d.busy.waiting() {
            self.details(v);
            self.dirty = false;
            self.busy = d.busy.waiting()
        }
    }
    fn input(
        &mut self,
        e: &Event,
        _: Option<Key>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) -> bool {
        if self.popup_input(e, v, out) {
            return true;
        }
        let id = v.nodes.id("pending.gates").unwrap();
        let at = table::at(v, id);
        let mut used = false;
        if !self.list.mouse.held {
            v.tree.change::<Gates>(id, |g| {
                let before = g.held;
                used = g.input(at, v.measure, e);
                if before != g.held {
                    out.push(Effect::Capture(g.held))
                }
                (used || before != g.held).then_some(Change::Look)
            });
        }
        if used {
            return true;
        }
        let old = self.list.selected.clone();
        let (used, hit) = self.list.input(v, e, true, out);
        self.handle_hit(v, out, old, hit, e);
        used
    }
    fn receive(&mut self, m: Message, d: &Data, out: &mut Vec<Effect>) {
        let locale = self.locale.clone();
        let w = Words {
            locale: &locale,
            data: d,
        };
        match m {
            Message::Tick | Message::Shown => {
                self.tick = true;
                self.ask_row(&w, out)
            }
            Message::Press(key) => {
                if let Some((_, action, _)) = BUTTONS.iter().find(|(k, _, _)| *k == key) {
                    self.actions
                        .start(*action, self.list.chosen(), self.any(), &w, out);
                }
            }
            Message::Access(LIST, act) => self.list.access.push(act),
            Message::Reply(..) | Message::Answered(..) => {
                self.actions.receive(m, &w, out);
                self.dirty = true
            }
            _ => {}
        }
    }
    fn prepare_dialog(&mut self, key: Key, plug: &dyn crate::plug::WindowPlug) {
        if key == "timeline" {
            self.actions.timeline.prepare(plug)
        }
    }
    fn dialog(&mut self, key: Key, s: &Session, e: Option<&Event>, _: &Data, _: &mut Vec<Effect>) {
        if key == "timeline" {
            self.actions.timeline.dialog(s, e)
        }
    }
    fn render(&mut self, f: Frame<'_>, v: &mut View<'_>, a: &Answers, notes: &mut Vec<String>) {
        self.frame(f, v, a, notes);
    }
}
