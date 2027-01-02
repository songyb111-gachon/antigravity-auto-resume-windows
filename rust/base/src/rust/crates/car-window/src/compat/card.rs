//! The two flat lists and notices remain mounted across bridge replies.
use super::{gates::Gates, model::Report};
use crate::{
    page::{Callout, Fact, Label, View},
    pages::statistics::rows::{self, Group, Row},
};
use car_ui::{
    controls::button::Weight,
    layout::{Edges, Flow, Kind, Measuring, Place, Style, Widths},
    theme::{Role, Token},
    tree::{Change, NodeId, Paint, Widget},
};

// TextRenderer's WordBreak permits a break between Cyrillic letters on
// this label. DirectWrite otherwise adds a line and moves both lists up.
// These opportunities are for layout only. UIA always reads the catalog.
pub(super) struct Legend {
    text: String,
    label: Label,
}
impl Legend {
    fn new() -> Self {
        Self {
            text: String::new(),
            label: Label::new("", Role::Body, Token::Secondary),
        }
    }
    fn write(&mut self, words: &str) -> Option<Change> {
        if self.text == words {
            return None;
        }
        words.clone_into(&mut self.text);
        let mut painted = String::with_capacity(words.len());
        let mut previous = false;
        for ch in words.chars() {
            let cyrillic = matches!(ch, '\u{0400}'..='\u{045f}');
            if previous && cyrillic {
                painted.push('\u{200b}')
            }
            painted.push(ch);
            previous = cyrillic;
        }
        self.label.set_text(&painted)
    }
}
impl Widget for Legend {
    fn name(&self) -> &str {
        &self.text
    }
    fn ink(&self, skin: &car_ui::paint::Skin) -> Option<car_platform::ui::Colour> {
        self.label.ink(skin)
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        self.label.widths(m)
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        self.label.height(m, width)
    }
    fn paint(&self, p: &Paint<'_, '_>, r: car_platform::ui::Rect) {
        self.label.paint(p, r)
    }
}
const FACTS: [&str; 8] = [
    "compat.overall",
    "compat.engine",
    "compat.reported",
    "compat.local",
    "compat.server",
    "compat.route",
    "compat.checked",
    "compat.data",
];
pub(super) struct Card {
    facts: Vec<Row>,
    wait: Group,
    notices: [(NodeId, NodeId); 4],
    lists: NodeId,
    gates: [NodeId; 2],
    legend: NodeId,
    button: Option<NodeId>,
    note: NodeId,
}
fn below(style: Style) -> Style {
    style.pad(Edges {
        top: 12.,
        ..Default::default()
    })
}
impl Card {
    pub fn build(v: &mut View<'_>, parent: NodeId) -> Self {
        rows::group(v, parent, Style::default().least(0., 14.));
        let card = rows::card(v, parent, "compat.title");
        let wait = Group::default();
        let mut facts = FACTS.map(|k| Row::add(v, card, k, &wait, 120.)).to_vec();
        if car_brand::names::lacks("engine") {
            for i in [1, 4, 5] {
                v.tree.show(facts[i].row, false);
            }
            Row::align(v, &[facts[0], facts[2], facts[3], facts[6], facts[7]]);
        } else {
            Row::align(v, &facts);
        }
        for row in &facts[2..4] {
            v.tree.change::<Fact>(row.value, |f| {
                f.label = Label::new("-", Role::Body, Token::Secondary);
                Some(Change::Look)
            })
        }
        if !car_brand::names::IS_CODEX || super::local_card() {
            let extra = Row::add(v, card, "compat.additional", &wait, 120.);
            v.tree.show(extra.row, false);
            facts.push(extra);
        }
        let notices = std::array::from_fn(|_| {
            let holder = rows::group(v, card, below(rows::column(0.)));
            let id = v
                .tree
                .add(holder, Style::default(), Some(Box::new(Callout::new(""))))
                .unwrap();
            (holder, id)
        });
        let lists = rows::group(
            v,
            card,
            below(Style::of(Kind::Pairs {
                gap: 24.,
                comfort: 0.,
            })),
        );
        let gates = ["compat.left", "compat.right"].map(|k| {
            let id = v
                .tree
                .add(
                    lists,
                    Style::default(),
                    Some(Box::new(Gates::new(v.word("compat.title")))),
                )
                .unwrap();
            v.nodes.name(k, id);
            id
        });
        let meanings = rows::group(v, card, below(rows::column(0.)));
        let legend = v
            .tree
            .add(meanings, Style::default(), Some(Box::new(Legend::new())))
            .unwrap();
        v.nodes.name("compat.legend", legend);
        let actions = rows::group(
            v,
            card,
            below(Style::of(Kind::Row {
                gap: 12.,
                place: Place::Centre,
            })),
        );
        let button = (!super::local_card()).then(|| {
            let button = v.button(
                actions,
                "diag.compat_refresh",
                &v.word("diag.compat_refresh"),
                Weight::Plain,
            );
            v.tree.set_style(button, Style::default().place(Place::End));
            button
        });
        v.tree.show(actions, button.is_some());
        let note = v
            .tree
            .add(
                actions,
                Style::default().grow(1),
                Some(Box::new(Label::new("", Role::Body, Token::Secondary))),
            )
            .unwrap();
        v.nodes.name("compat.note", note);
        Self {
            facts,
            wait,
            notices,
            lists,
            gates,
            legend,
            button,
            note,
        }
    }
    pub fn state(&self, v: &mut View<'_>, waiting: bool, note: &str, enabled: bool) {
        rows::waiting(v, &self.wait, waiting);
        if let Some(button) = self.button {
            v.enable(button, enabled);
        }
        v.tree.change::<Label>(self.note, |l| l.set_text(note))
    }
    pub fn write(&self, v: &mut View<'_>, r: &Report, enter: bool) {
        if !car_brand::names::IS_CODEX || super::local_card() {
            let mut visible = Vec::new();
            for (i, &row) in self.facts.iter().enumerate() {
                let shown = i < r.facts.len()
                    && (!r.labels.is_empty()
                        || !car_brand::names::lacks("engine")
                        || !matches!(i, 1 | 4 | 5));
                v.tree.show(row.row, shown);
                if shown {
                    let label = r
                        .labels
                        .get(i)
                        .cloned()
                        .unwrap_or_else(|| FACTS.get(i).map(|k| v.word(k)).unwrap_or_default());
                    v.tree.change::<Label>(row.name, |l| l.set_text(&label));
                    visible.push(row);
                }
            }
            Row::align(v, &visible);
        }
        for (&row, line) in self.facts.iter().zip(&r.facts) {
            row.write(v, line)
        }
        // SetCallouts makes them all again when one of them says something else.
        let said = self.notices.map(|(_, id)| {
            let c = v.tree.get::<Callout>(id);
            c.map_or(String::new(), |c| c.name().to_owned())
        });
        let same = said.iter().map(String::as_str).filter(|s| !s.is_empty());
        let same = same.eq(r.notices.iter().map(String::as_str));
        for (i, &(holder, id)) in self.notices.iter().enumerate() {
            v.tree.show(holder, i < r.notices.len());
            let text = r.notices.get(i).map_or("", String::as_str);
            let width = v.tree.rect(id).w;
            v.tree.change::<Callout>(id, |c| {
                if c.name() == text {
                    return None;
                }
                *c = Callout::new(text);
                c.mirrored = v.room.flow == Flow::RightToLeft;
                c.current_width = width;
                Some(Change::Size)
            });
            if enter && !same && !text.is_empty() {
                v.tree.arrive(id)
            }
        }
        let (a, b) = r.parts.split_at(r.parts.len().div_ceil(2));
        for (id, rows) in self.gates.into_iter().zip([a, b]) {
            v.tree.change::<Gates>(id, |g| g.write(rows))
        }
        v.tree.show(self.lists, !r.parts.is_empty());
        v.tree.change::<Legend>(self.legend, |l| l.write(&r.legend));
        v.tree
            .show(v.tree.holder(self.legend).unwrap(), !r.legend.is_empty());
    }
}
