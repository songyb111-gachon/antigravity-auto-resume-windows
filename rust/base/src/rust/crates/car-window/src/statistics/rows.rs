//! The two-column Dashboard grids and their named facts.
use crate::{
    header::Card,
    page::{Fact, Key, Label, View, Wait},
};
use car_platform::ui::Rect;
use car_ui::{
    layout::{Edges, Kind, Place, Style},
    theme::{Role, Token},
    tree::{Change, NodeId as Id, Widget},
};
use std::{cell::RefCell, rc::Rc};
pub(crate) type Group = Rc<RefCell<Wait>>;

pub(crate) fn waiting(v: &mut View<'_>, g: &Group, on: bool) {
    let mut wait = g.borrow_mut();
    let s = v.room.scale;
    wait.window = Some(Rect::new(
        0.,
        0.,
        v.room.width as f32 / s,
        v.room.height as f32 / s,
    ));
    wait.owner(v.clock, true);
    if wait.waiting() != on {
        if on {
            wait.begin(v.clock)
        } else {
            wait.end(v.clock);
        }
        v.tree.change_all(Change::Size)
    }
}
pub(crate) fn column(gap: f32) -> Style {
    Style::of(Kind::Column {
        gap,
        place: Place::Fill,
    })
}
pub(crate) fn group(v: &mut View<'_>, parent: Id, style: Style) -> Id {
    v.tree.add(parent, style, None).unwrap()
}
pub(crate) fn page(v: &mut View<'_>) -> Id {
    v.tree.set_style(v.host, Style::of(Kind::Page));
    v.nodes.scroll = Some(v.host);
    group(v, v.host, column(0.))
}
pub(crate) fn pair(v: &mut View<'_>, parent: Id) -> Id {
    group(
        v,
        parent,
        Style::of(Kind::Pairs {
            gap: 14.,
            comfort: 0.,
        }),
    )
}
pub(crate) fn card(v: &mut View<'_>, parent: Id, key: Key) -> Id {
    let id = v
        .tree
        .add(
            parent,
            column(0.).pad(Edges::of(16., 18.)),
            Some(Box::new(Card)),
        )
        .unwrap();
    v.nodes.name(key, id);
    v.tree
        .add(
            id,
            Style::default(),
            Some(Box::new(Label::new(v.word(key), Role::Title, Token::Ink))),
        )
        .unwrap();
    group(v, id, Style::default().least(0., 10.));
    id
}

#[derive(Clone, Copy)]
pub(crate) struct Row {
    pub row: Id,
    pub name: Id,
    pub value: Id,
}
impl Row {
    pub fn add(v: &mut View<'_>, parent: Id, key: Key, wait: &Group, width: f32) -> Self {
        let row = group(
            v,
            parent,
            Style::of(Kind::Row {
                gap: 18.,
                place: Place::Start,
            })
            .pad(Edges::of(3., 0.)),
        );
        let name = v
            .tree
            .add(
                row,
                Style::default(),
                Some(Box::new(Label::new(
                    v.word(key),
                    Role::Body,
                    Token::Secondary,
                ))),
            )
            .unwrap();
        let value = v
            .tree
            .add(
                row,
                Style::default().grow(1),
                Some(Box::new(Fact {
                    label: Label::new("-", Role::Body, Token::Ink),
                    wait: wait.clone(),
                    width,
                })),
            )
            .unwrap();
        v.nodes.name(key, value);
        Self { row, name, value }
    }
    pub fn write(self, v: &mut View<'_>, text: &str) {
        v.tree
            .change::<Fact>(self.value, |f| f.label.set_text(text))
    }
    /// A version, and the edition's quiet word after it.
    pub fn write_beside(self, v: &mut View<'_>, version: &str, edition: Option<&str>) {
        v.tree
            .change::<Fact>(self.value, |f| f.label.set_beside(version, edition))
    }
    pub fn align(v: &mut View<'_>, rows: &[Self]) {
        let scale = v.room.scale;
        let widest = rows
            .iter()
            .map(|r| {
                v.tree
                    .get::<Label>(r.name)
                    .unwrap()
                    .widths(&v.measure)
                    .ideal
            })
            .fold(0., f32::max);
        let width = (widest * scale).ceil() / scale;
        for r in rows {
            v.tree
                .set_style(r.name, Style::default().least(width, 0.).widest(width))
        }
    }
}
