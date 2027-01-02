use super::Model;
use crate::{
    header::Card,
    page::{Fact, Label, View, Wait},
};
use car_platform::ui::Rect;
use car_ui::{
    chrome::Spoken,
    controls::button::{Button, Weight},
    layout::{Edges, Kind, Place, Style},
    theme::{Role, Token},
    tree::{Change, NodeId, Widget},
};
use std::{cell::RefCell, rc::Rc, time::Duration};

type Id = NodeId;
type Group = Rc<RefCell<Wait>>;
pub(super) struct Parts {
    wait: Group,
    facts: [[Id; 2]; 8],
    lines: [Id; 4],
    recent: [[Id; 3]; 4],
    empty: Id,
    toggle: Id,
    start: Id,
    usage: String,
    relay: bool,
}

fn container(v: &mut View<'_>, parent: Id, style: Style) -> Id {
    v.tree.add(parent, style, None).unwrap()
}
fn column(gap: f32) -> Style {
    Style::of(Kind::Column {
        gap,
        place: Place::Fill,
    })
}
fn row(v: &mut View<'_>, parent: Id) -> Id {
    container(
        v,
        parent,
        Style::of(Kind::Row {
            gap: 18.,
            place: Place::Start,
        })
        .pad(Edges::of(3., 0.)),
    )
}
fn add(v: &mut View<'_>, parent: Id, style: Style, label: Label) -> Id {
    v.tree.add(parent, style, Some(Box::new(label))).unwrap()
}
fn card(v: &mut View<'_>, grid: Id, key: &'static str) -> Id {
    let id = v
        .tree
        .add(
            grid,
            column(0.).pad(Edges::of(16., 18.)),
            Some(Box::new(Card)),
        )
        .unwrap();
    v.nodes.name(key, id);
    add(
        v,
        id,
        Style::default(),
        Label::new(v.word(key), Role::Title, Token::Ink),
    );
    container(v, id, Style::default().least(0., 6.));
    id
}
fn bar(v: &mut View<'_>, p: Id, g: &Group, width: f32, style: Style, role: Role) -> Id {
    v.tree
        .add(
            p,
            style,
            Some(Box::new(Fact {
                label: Label::new("-", role, Token::Ink),
                wait: g.clone(),
                width,
            })),
        )
        .unwrap()
}
fn lead(v: &mut View<'_>, p: Id) {
    container(v, p, Style::default().least(0., 12.).grow(1));
}
fn button(v: &mut View<'_>, p: Id, key: &'static str, word: &str, weight: Weight) -> Id {
    let b = v.button(p, key, &v.word(word), weight);
    v.tree.set_style(b, Style::default().place(Place::Start));
    b
}
fn value(v: &mut View<'_>, id: Id, s: &str) {
    v.tree.change::<Label>(id, |l| l.set_text(s));
    v.tree.change::<Fact>(id, |f| f.label.set_text(s))
}
fn ideal(v: &View<'_>, id: Id) -> f32 {
    let l = v
        .tree
        .get::<Label>(id)
        .unwrap_or_else(|| &v.tree.get::<Fact>(id).unwrap().label);
    v.measure.up(l.widths(&v.measure).ideal) as f32 / v.room.scale
}

impl Parts {
    pub fn build(v: &mut View<'_>) -> Self {
        v.tree.set_style(v.host, Style::of(Kind::Page));
        v.nodes.scroll = Some(v.host);
        let extra = v.plug.overview_cards().is_some();
        let root = if extra {
            container(v, v.host, column(14.))
        } else {
            v.host
        };
        let grid = container(
            v,
            root,
            Style::of(Kind::Pairs {
                gap: 14.,
                comfort: 24.,
            })
            .grow(1),
        );
        v.nodes.name("overview.grid", grid);
        if extra {
            v.nodes.extension = Some(container(v, root, column(14.)))
        }
        let wait = Group::default();
        let now = card(v, grid, "overview.now");
        let waiting = card(v, grid, "overview.waiting");
        let week = card(v, grid, "overview.week");
        let finished = card(v, grid, "overview.recent");
        let labels = [
            "overview.recovery",
            "diag.watcher",
            if crate::display::Words::keeps_relay() {
                "overview.relay"
            } else {
                "overview.engine"
            },
            "overview.last_check",
            "overview.detected",
            "overview.sent",
            "overview.recovered",
            "overview.success",
        ];
        let facts = std::array::from_fn(|i| {
            let r = row(v, if i < 4 { now } else { week });
            if labels[i] == "overview.engine" && car_brand::names::lacks("engine") {
                v.tree.show(r, false);
            }
            let name = add(
                v,
                r,
                Style::default(),
                Label::new(v.word(labels[i]), Role::Body, Token::Secondary),
            );
            let field = bar(
                v,
                r,
                &wait,
                if i < 4 { 112. } else { 48. },
                Style::default().grow(1),
                Role::Body,
            );
            v.nodes.name(labels[i], field);
            [name, field]
        });
        if extra {
            v.nodes.status_slot = Some(container(v, now, column(0.)));
        }
        lead(v, now);
        let toggle = button(v, now, "overview.toggle", "action.pause", Weight::Plain);
        let start = button(v, now, "start", "action.start", Weight::Primary);
        let padded = column(0.).pad(Edges::of(3., 0.));
        let [count, next, running, usage] = std::array::from_fn(|_| container(v, waiting, padded));
        let line = Style::default();
        let lines = [
            bar(v, count, &wait, 40., line, Role::Figure),
            add(v, next, line, Label::new("", Role::Body, Token::Accent)),
            add(
                v,
                running,
                line,
                Label::new("", Role::Body, Token::Secondary),
            ),
            add(
                v,
                usage,
                line,
                Label::new("", Role::Body, Token::Secondary).one_line(),
            ),
        ];
        v.nodes.name("overview.usage", lines[3]);
        lead(v, waiting);
        button(v, waiting, "nav.pending", "nav.pending", Weight::Plain);
        let recent = std::array::from_fn(|_| {
            let r = row(v, finished);
            let a = add(
                v,
                r,
                Style::default(),
                Label::new("", Role::Body, Token::Secondary).one_line(),
            );
            let b = add(
                v,
                r,
                Style::default().grow(1),
                Label::new("", Role::Body, Token::Ink).one_line(),
            );
            [r, a, b]
        });
        let placeholder = container(v, finished, padded);
        let empty = bar(v, placeholder, &wait, 176., line, Role::Body);
        v.tree.change::<Fact>(empty, |f| {
            f.label = Label::new("", Role::Body, Token::Secondary);
            Some(Change::Size)
        });
        lead(v, finished);
        button(v, finished, "nav.history", "nav.history", Weight::Plain);
        Self {
            wait,
            facts,
            relay: crate::display::Words::keeps_relay(),
            lines,
            recent,
            empty,
            toggle,
            start,
            usage: String::new(),
        }
    }
    fn columns(&self, v: &mut View<'_>, room: f32) {
        let mut widths = [0f32; 2];
        for (i, [id, _]) in self.facts.iter().enumerate() {
            widths[i / 4] = widths[i / 4].max(ideal(v, *id))
        }
        let common = widths[0].max(widths[1]);
        for (group, width) in self.facts.chunks(4).zip(widths) {
            let fits = group
                .iter()
                .all(|[_, id]| common + 18. + ideal(v, *id) <= room);
            let width = if fits { common } else { width };
            for &[name, _] in group {
                v.tree
                    .set_style(name, Style::default().least(width, 0.).widest(width))
            }
        }
    }
    pub fn tick(&self, v: &mut View<'_>) {
        let words = crate::display::Words {
            locale: v.locale,
            data: v.data,
        };
        value(v, self.lines[1], &Model::next(&words));
    }
    pub fn write(&mut self, v: &mut View<'_>, m: Model) {
        let mut wait = self.wait.borrow_mut();
        let scale = v.room.scale;
        wait.window = Some(Rect {
            x: 0.,
            y: 0.,
            w: v.room.width as f32 / scale,
            h: v.room.height as f32 / scale,
        });
        wait.owner(v.clock, true);
        if v.data.snapshot_wait {
            wait.begin(v.clock)
        } else if wait.waiting() {
            wait.end(v.clock);
            v.tree.change_all(Change::Size)
        }
        drop(wait);
        if m.relay != self.relay {
            self.relay = m.relay;
            let id = self.facts[2][0];
            let key = if m.relay {
                "overview.relay"
            } else {
                "overview.engine"
            };
            let name = v.word(key);
            v.tree.change::<Label>(id, |label| label.set_text(&name));
            v.tree.show(
                v.tree.holder(id).unwrap(),
                m.relay || !car_brand::names::lacks("engine"),
            );
        }
        for ([_, id], s) in self.facts.iter().zip(m.now.iter().chain(&m.week)) {
            value(v, *id, s)
        }
        v.tree.change::<Fact>(self.facts[1][1], |f| {
            let label = Label::new(
                &m.now[1],
                Role::Body,
                if m.stopped {
                    Token::Warning
                } else {
                    Token::Ink
                },
            );
            if f.label == label {
                return None;
            }
            f.label = label;
            Some(Change::Look)
        });
        let room = (v.room.width as f32 / scale - 33. - 14.) / 2. - 36.;
        self.columns(v, room);
        let toggle = v.word(if v.data.enabled == Some(false) {
            "action.resume"
        } else {
            "action.pause"
        });
        v.tree
            .change::<Spoken<Button>>(self.toggle, |b| b.0.set_text(&toggle));
        v.tree.show(self.toggle, !m.stopped);
        v.tree.show(self.start, m.stopped);
        v.enable(self.toggle, !m.stopped);
        v.enable(self.start, m.stopped && !v.data.busy.starting);
        let shown = if m.stopped { self.start } else { self.toggle };
        v.nodes
            .stops
            .retain(|&id| id != self.start && id != self.toggle);
        v.nodes.stops.insert(0, shown);
        for (id, s) in self.lines.into_iter().zip(&m.lines) {
            value(v, id, s)
        }
        if self.usage != m.lines[3] {
            self.usage.clone_from(&m.lines[3]);
            let id = self.lines[3];
            if self.usage.is_empty() {
                v.nodes.tips.remove(&id);
            } else {
                v.tip(id, self.usage.clone(), Duration::from_secs(5))
            }
        }
        let mut widest = 0f32;
        let mut names = 0f32;
        for (i, [r, a, b]) in self.recent.into_iter().enumerate() {
            let data = m.recent.get(i);
            v.tree.show(r, data.is_some());
            if let Some((name, outcome)) = data {
                value(v, a, name);
                value(v, b, outcome);
                widest = widest.max(ideal(v, b));
                names = names.max(ideal(v, a));
            }
        }
        // The room is reckoned in DIPs, while the layout rounds each pad and gap to whole pixels: two pixels spare,
        // or an outcome is cut by one (C# asks the card's own width, FitRecentNames).
        let width = names.min((room - widest - 18. - 2. / scale).max(80.));
        for [_, a, _] in self.recent {
            v.tree
                .set_style(a, Style::default().least(width, 0.).widest(width))
        }
        v.tree
            .show(v.tree.holder(self.empty).unwrap(), m.recent.is_empty());
        value(v, self.empty, &m.empty);
    }
}
