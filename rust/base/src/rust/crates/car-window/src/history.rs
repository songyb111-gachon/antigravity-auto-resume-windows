//! History combines both kinds of record before applying local filters and a stable sort.
use crate::{
    actions::{
        self, Action, Actions,
        table::{self, LIST, Record, Table},
    },
    data::Data,
    display::{Words, number, text, yes},
    page::{Effect, Key, Message, Page, ResultOf, View},
    plug::ListKind,
};
use car_platform::ui::window::{Event, Pointer, Press};
use car_ui::{
    combo::{Combo, Event as Pick},
    controls::button::Weight,
    dialog::{Outcome, Session},
    layout::{Edges, Kind, Style},
    list::{Event as Hit, List},
    render_job::{Answers, window::Frame},
    theme::{Role, Token},
    tree::{Change, Label, NodeId, Widget},
};
#[path = "history/fields.rs"]
mod fields;
#[cfg(test)]
#[path = "history/gaps.rs"]
mod gaps;
#[path = "history/model.rs"]
mod model;
#[path = "history/period.rs"]
mod period;
#[cfg(test)]
#[path = "history/tests.rs"]
mod tests;
use crate::actions::order::Order;
use fields::Fields;
use model::{Filter, Period};

pub fn create() -> Box<dyn Page> {
    Box::<History>::default()
}
const BUTTONS: [(Key, Action, Key); 4] = [
    ("history.timeline", Action::Timeline, "action.timeline"),
    ("history.reset", Action::Reset, "action.reset_budget"),
    ("history.thread", Action::Thread, "action.thread_on"),
    ("history.clear", Action::Clear, "action.clear_history"),
];
const FILTERS: [Key; 4] = [
    "history.conversation",
    "history.kind",
    "history.outcome",
    "history.date",
];
const ALL: [Key; 3] = [
    "history.filter.all_conversations",
    "history.filter.all_kinds",
    "history.filter.all_outcomes",
];

#[derive(Default)]
struct History {
    locale: String,
    list: Table,
    actions: Actions,
    fields: Fields,
    order: Order,
    filter: Filter,
    period: Option<period::State>,
    revision: Option<u64>,
    reload: bool,
    fields_dirty: bool,
    reveal: bool,
    access: Vec<(usize, car_ui::access::Act)>,
    extension: bool,
    clear: bool,
    standard_clear: bool,
    busy: Option<bool>,
    dirty: bool,
}
fn dates(w: &Words<'_>, f: &Filter) -> Combo {
    let mut labels = [
        "stats.all",
        "history.filter.day",
        "stats.days7",
        "stats.days30",
    ]
    .map(|k| w.s(k))
    .to_vec();
    if let Some(custom) = &f.custom {
        labels.push(custom.label(w))
    }
    labels.push(w.s("history.filter.custom"));
    let mut c = Combo::new(w.s("history.col_detected"), labels, Some(f.date));
    c.pick_only_last = true;
    c.locale = w.locale.into();
    c
}
fn date_width(v: &View<'_>, c: &Combo) -> f32 {
    let w = Words {
        locale: v.locale,
        data: v.data,
    };
    let examples = [
        Period::Last {
            count: 999,
            hours: true,
        },
        Period::Last {
            count: 999,
            hours: false,
        },
        Period::Range {
            first: "2000-12-28".into(),
            last: "2000-12-29".into(),
        },
    ];
    let probe = Combo::new("", examples.iter().map(|p| p.label(&w)).collect(), None);
    fields::width(&probe, v.measure, fields::width(c, v.measure, 150.))
}
impl History {
    fn filters(&mut self, v: &mut View<'_>, root: NodeId) {
        let row = v
            .tree
            .add(
                root,
                Style::of(Kind::Wrap {
                    gap: 9.,
                    line_gap: 6.,
                })
                .pad(Edges {
                    bottom: 18.,
                    ..Default::default()
                }),
                None,
            )
            .unwrap();
        v.nodes.name("history.filters", row);
        let w = Words {
            locale: v.locale,
            data: v.data,
        };
        let mut fields = Fields::default();
        for (i, k) in FILTERS.iter().enumerate() {
            let (combo, width) = if i == 3 {
                let combo = dates(&w, &self.filter);
                let width = date_width(v, &combo);
                (combo, width)
            } else {
                let name = [
                    "pending.col_conversation",
                    "pending.col_category",
                    "history.col_outcome",
                ][i];
                let c = if self.revision.is_some() {
                    std::mem::replace(&mut *self.fields.combo(i), Combo::new("", vec![], None))
                } else {
                    Combo::new(w.s(name), vec![], None)
                };
                let mut c = c;
                c.close(v.clock, false);
                c.locale = v.locale.into();
                c.choices(&w.s(ALL[i]), self.filter.choices[i].clone());
                (c, [200., 160., 160.][i])
            };
            let id = fields.add(v.tree, row, combo, width);
            v.nodes.name(k, id);
            v.nodes.stops.push(id);
        }
        self.fields = fields;
        v.button(
            row,
            "history.filters_clear",
            &w.s("history.filter.clear"),
            Weight::Plain,
        );
    }
    fn refill(&mut self, v: &mut View<'_>) {
        let w = Words {
            locale: v.locale,
            data: v.data,
        };
        let fields_dirty = std::mem::take(&mut self.fields_dirty);
        let mut measure = fields_dirty;
        let empty = if let Some(rows) = table::records(v, false) {
            let old = std::mem::take(&mut self.filter.choices);
            self.list.rows = self.filter.keep(&w, rows, &self.order);
            for (i, k) in ALL.iter().enumerate() {
                if old[i] == self.filter.choices[i] {
                    continue;
                }
                measure = true;
                let mut c = self.fields.combo(i);

                c.choices(&w.s(k), self.filter.choices[i].clone());
                drop(c);
                v.tree.mark(self.fields.id(i));
            }
            if self.filter.applied() && self.filter.total > 0 {
                "history.filter.none"
            } else {
                "history.empty"
            }
        } else {
            self.list.rows.clear();
            self.filter.total = 0;
            self.filter.any = false;
            v.data.unreadable()
        };
        if measure {
            self.fields.measure(v.measure);
            for i in 0..4 {
                if fields_dirty {
                    v.tree.mark(self.fields.id(i))
                }
                self.fields.arrange(v.tree, v.room, i)
            }
        }
        self.list.write(
            v,
            &w.s(empty),
            Some((self.order.col, self.order.down)),
            std::mem::take(&mut self.reveal),
        );
        self.dirty = true;
        self.reload = false;
    }
    fn change_date(&mut self, w: &Words<'_>) {
        *self.fields.combo(3) = dates(w, &self.filter);
        self.fields_dirty = true;
        self.reload = true;
    }
    fn pick(&mut self, v: &mut View<'_>, i: usize, pick: Pick, out: &mut Vec<Effect>) {
        let (Pick::Changed(index) | Pick::Picked(index)) = pick else {
            return;
        };
        if i < 3 {
            self.filter.keys[i] = self.fields.combo(i).id().unwrap_or_default().into();
            self.reload = true;
        } else if index + 1 == self.fields.combo(3).items().len() {
            self.fields.combo(3).select(Some(self.filter.date));
            if matches!(pick, Pick::Picked(_)) && self.period.is_none() {
                let w = Words {
                    locale: v.locale,
                    data: v.data,
                };
                let (editor, ask) = period::ask(&w, &self.filter);
                self.period = Some(editor);
                out.push(ask)
            }
        } else {
            self.filter.date = index;
            if index < 4 && self.filter.custom.take().is_some() {
                self.change_date(&Words {
                    locale: v.locale,
                    data: v.data,
                })
            }
            self.reload = true;
        }
    }
    fn details(&self, v: &mut View<'_>) {
        let row = self.list.chosen();
        let is_demo = row.is_some_and(|r| yes(r, "demo"));
        let recovery = !row.is_some_and(actions::edition);
        let mut stops = vec![];
        let ids = BUTTONS.map(|(k, _, _)| v.nodes.id(k).unwrap());
        for (id, (_, action, _)) in ids.into_iter().zip(BUTTONS) {
            let shown = match action {
                Action::Thread => row.is_some_and(|r| actions::real(r) && !actions::on(r)),
                Action::Clear => true,
                _ => recovery,
            };
            v.tree.show(id, shown);
            v.enable(
                id,
                shown && action.offered(row, self.filter.any, v.data.now),
            );
            if shown {
                stops.push(id)
            }
        }
        v.nodes.stops.retain(|id| !ids.contains(id));
        let i = v
            .nodes
            .stops
            .iter()
            .position(|id| Some(*id) == v.nodes.id(LIST))
            .unwrap();
        v.nodes.stops.splice(i + 1..i + 1, stops);
        let note = if is_demo {
            v.word("demo.finished")
        } else if recovery
            && row.is_some_and(|r| {
                text(r, "code") == Some("exhausted")
                    && !yes(r, "cancel_requested")
                    && number(r, "budget_resets_left") <= 0.
            })
        {
            v.word("history.reset_limit")
        } else {
            String::new()
        };
        let id = v.nodes.id("history.note").unwrap();
        v.tree.show(id, !note.is_empty());
        v.tree.change::<Label>(id, |l| l.set_text(&note));
        v.free(
            v.nodes.id("history.filters_clear").unwrap(),
            self.filter.applied(),
        );
    }
}
impl Page for History {
    fn perform(&mut self, m: Message, v: &mut View<'_>, out: &mut Vec<Effect>) {
        match m {
            Message::Virtual(LIST, a, p) => {
                if let Some(Hit::Heading(i)) = self.list.perform(v, a, &p) {
                    self.order.click(i);
                    self.reload = true;
                    self.reveal = true
                }
                self.dirty = true;
            }
            Message::Virtual(k, a, p) => {
                if let Some(i) = FILTERS.iter().position(|&key| key == k) {
                    let event = self
                        .fields
                        .combo(i)
                        .perform(v.clock, a, crate::page::choice(p));
                    if let Some(event) = event {
                        self.pick(v, i, event, out)
                    }
                    v.tree.mark(self.fields.id(i))
                }
            }
            _ => self.receive(m, v.data, out),
        }
    }
    fn build(&mut self, v: &mut View<'_>) {
        self.locale = v.locale.into();
        let root = table::body(v);
        self.filters(v, root);
        self.revision = None;
        self.fields_dirty = true;
        self.list.build(v, root, false);
        let foot = v
            .tree
            .add(
                root,
                Style::of(Kind::Wrap {
                    gap: 9.,
                    line_gap: 0.,
                })
                .pad(Edges {
                    top: 12.,
                    ..Default::default()
                }),
                None,
            )
            .unwrap();
        for (k, _, label) in BUTTONS {
            v.button(foot, k, &v.word(label), Weight::Plain);
        }
        self.extension = v.plug.list_ext(ListKind::History).is_some();
        if self.extension {
            v.nodes.extension = v.tree.add(
                foot,
                Style::of(Kind::Wrap {
                    gap: 9.,
                    line_gap: 0.,
                }),
                None,
            )
        }
        let note = v
            .tree
            .add(
                foot,
                Style::default().pad(Edges {
                    start: 4.,
                    top: 8.,
                    ..Default::default()
                }),
                Some(Box::new(Label::new("", Role::Body, Token::Secondary))),
            )
            .unwrap();
        v.nodes.name("history.note", note);
        self.fields.mount(v.tree, v.host, v.room);
        crate::timeline::mount(v);
    }
    fn update(&mut self, v: &mut View<'_>) {
        self.actions.timeline.update(v);
        if std::mem::take(&mut self.clear) {
            self.standard_clear = !v
                .plug
                .list_ext(ListKind::History)
                .is_some_and(|ext| ext.clear())
        }
        if self.revision != Some(v.data.snapshot_revision) || self.reload {
            self.revision = Some(v.data.snapshot_revision);
            self.refill(v);
        }
        self.list.update(v);
        self.fields.focus(v.tree, v.room, v.clock, v.nodes.focused);
        for (i, act) in self.access.drain(..) {
            self.fields.access(v.tree, v.room, v.clock, i, act)
        }
        if self.dirty || self.busy != Some(v.data.busy.waiting()) {
            self.details(v);
            self.dirty = false;
            self.busy = Some(v.data.busy.waiting())
        }
    }
    fn receive(&mut self, m: Message, d: &Data, out: &mut Vec<Effect>) {
        let locale = self.locale.clone();
        let w = Words {
            locale: &locale,
            data: d,
        };
        match m {
            Message::Press("history.filters_clear") => {
                for i in 0..3 {
                    self.fields.combo(i).select(Some(0))
                }
                self.filter.keys = Default::default();
                self.filter.date = 0;
                self.filter.custom = None;
                self.change_date(&w)
            }
            Message::Press(key) => {
                if let Some((_, a, _)) = BUTTONS.iter().find(|(k, _, _)| *k == key) {
                    if *a == Action::Clear && self.extension {
                        // Its completed messages alone are something to clear. The core's own
                        // question, asked where the edition has none, still wants a recovery.
                        self.clear = !d.busy.waiting();
                    } else if *a != Action::Thread
                        || self.list.chosen().is_some_and(|r| !actions::on(r))
                    {
                        self.actions
                            .start(*a, self.list.chosen(), self.filter.any, &w, out)
                    }
                }
            }
            Message::Tick if self.extension => {
                self.reload = true;
                if std::mem::take(&mut self.standard_clear) {
                    self.actions
                        .start(Action::Clear, None, self.filter.any, &w, out)
                }
            }
            Message::Answered("period", answer) => {
                if let Some(editor) = self.period.take() {
                    if matches!(answer, ResultOf::Dialog(Outcome::Accept, _))
                        && let Some(p) = editor.borrow().as_ref().and_then(period::Editor::valid)
                    {
                        self.filter.custom = Some(p);
                        self.filter.date = 4;
                        self.change_date(&w)
                    }
                    out.push(Effect::Focus(FILTERS[3]))
                }
            }
            Message::Access(LIST, act) => self.list.access.push(act),
            Message::Access(k, act) => {
                if let Some(i) = FILTERS.iter().position(|&key| key == k) {
                    self.access.push((i, act))
                }
            }
            _ => self.actions.receive(m, &w, out),
        }
    }
    fn input(
        &mut self,
        e: &Event,
        _: Option<Key>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) -> bool {
        if !self.list.mouse.held {
            let capture = self.fields.capture;
            let (used, pick, focus) =
                self.fields
                    .route(v.tree, v.room, v.clock, e, v.nodes.focused);
            if self.fields.capture != capture {
                out.push(Effect::Capture(self.fields.capture))
            }
            if let Some(id) = focus
                && let Some(k) = v.nodes.key(id)
            {
                out.push(Effect::Focus(k))
            }
            if let Some((i, event)) = pick {
                self.pick(v, i, event, out)
            }
            if used {
                return true;
            }
        }
        let (used, hit) = self.list.input(v, e, false, out);
        if let Some(Hit::Heading(i)) = hit {
            self.order.click(i);
            self.reload = true;
            self.reveal = true;
        }
        self.dirty |= hit.is_some();
        // AdvancedFollow.cs HistoryButtonsBuilt: a double click on a row of the edition's own opens it.
        if let Event::Pointer(Pointer::Down {
            at,
            press: Press::Left,
            twice: true,
            ..
        }) = e
            && used
            && let Some(ext) = v.plug.list_ext(ListKind::History)
        {
            let id = v.nodes.id(LIST).unwrap();
            let place = table::at(v, id);
            let mut row = None;
            v.tree.change::<List>(id, |l| {
                row = l.double(place, *at);
                None
            });
            if row.is_some_and(|k| self.list.row(&k).is_some_and(|row| ext.open(row))) {
                out.push(Effect::Opened)
            }
        }
        used
    }
    fn dialog_access(&mut self, key: Key, s: &Session, r: &crate::page::DialogAction) -> bool {
        key == "period"
            && self
                .period
                .as_ref()
                .is_some_and(|p| p.borrow_mut().as_mut().is_some_and(|p| p.access(s, r)))
    }
    fn prepare_dialog(&mut self, key: Key, plug: &dyn crate::plug::WindowPlug) {
        if key == "timeline" {
            self.actions.timeline.prepare(plug)
        }
    }
    fn dialog(&mut self, key: Key, s: &Session, e: Option<&Event>, _: &Data, _: &mut Vec<Effect>) {
        if key == "period"
            && let Some(editor) = self.period.as_ref()
            && let Some(p) = editor.borrow_mut().as_mut()
        {
            p.route(s, e)
        }
        if key == "timeline" {
            self.actions.timeline.dialog(s, e)
        }
    }
    fn render(&mut self, f: Frame<'_>, v: &mut View<'_>, a: &Answers, notes: &mut Vec<String>) {
        crate::timeline::render(f, v, a, self.list.chosen(), notes);
    }
}
