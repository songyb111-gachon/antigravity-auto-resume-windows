//! One card (SoftDialog.Gather) with a search field, a line that says why nothing is listed, a flat list and the buttons.
//! Follow-through uses the same sheet without the search and action row.
use crate::{
    frame::{column, wrap},
    input,
    model::*,
    work::Choices,
};
use car_machine::json::Map;
use car_platform::ui::window::{Event, Pointer, Press};
use car_ui::{
    chrome::Spoken,
    clock::{Clock, Motion},
    controls::{
        self, Ability, By, Control, Input, Where,
        button::{Button, Weight},
    },
    dialog::{Answer, Dialog, Prompt, Session, Sizing},
    edit::{Editor, Field, Kind, TextField},
    layout::{Edges, Place, Style},
    list::{Column, List, Row},
    scroll::Wheel,
    theme::{Role, Token},
    tree::{Change, Label, NodeId},
};
use car_window::{
    display::{text, yes},
    hero::word,
    page::{Ask, Effect, Key},
};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Nodes {
    list: Option<NodeId>,
    search: Option<NodeId>,
    note: Option<NodeId>,
    down: Option<NodeId>,
    owner: isize,
}
#[derive(Default)]
pub struct Sheet {
    pub rows: Vec<Row>,
    pub note: String,
    pub title: String,
    pub columns: Vec<(String, u32)>,
    names: Choices,
    query: String,
    empty: String,
    search: String,
    chosen: Option<String>,
    nodes: Rc<RefCell<Nodes>>,
}
impl Sheet {
    pub fn find(c: &Catalog, m: &Map) -> Self {
        let mut names = vec![];
        if yes(m, "done") {
            for r in maps(m, "conversations") {
                if let (Some(id), Some(name)) = (text(r, "thread_id"), text(r, "name"))
                    && !name.is_empty()
                {
                    names.push((id.to_owned(), name.to_owned()));
                }
            }
        }
        let rows = crate::lists::State::labelled(names.clone())
            .iter()
            .map(|(id, label)| Row::new(id, vec![label.clone()]))
            .collect();
        Self {
            names,
            rows,
            note: if yes(m, "done") {
                String::new()
            } else {
                c.w("find.failed")
            },
            title: c.w("find.title"),
            search: c.w("find.search"),
            empty: c.w("find.none"),
            columns: vec![(c.w("resets.field.conversation"), 480)],
            ..Default::default()
        }
    }
    pub fn picked(self) -> Option<(String, String)> {
        let id = self.chosen?;
        self.names.into_iter().find(|p| p.0 == id)
    }
    pub fn filtered(&self, s: &str) -> Vec<Row> {
        let query = s.trim().to_lowercase();
        self.rows
            .iter()
            .zip(&self.names)
            .filter(|(_, (_, name))| name.to_lowercase().contains(&query))
            .map(|(r, _)| r.clone())
            .collect()
    }
    pub fn ask(&self, c: &Catalog, k: Key) -> Effect {
        let (title, cols, rows) = (self.title.clone(), self.columns.clone(), self.rows.clone());
        let nodes = self.nodes.clone();
        let find = !self.search.is_empty();
        let note = if find && rows.is_empty() && self.note.is_empty() {
            self.empty.clone()
        } else {
            self.note.clone()
        };
        let search = self.search.clone();
        let locale = c.locale.clone();
        let close = word(&locale, "action.close");
        let cancel = word(&locale, "action.cancel");
        let accept = c.w("find.use");
        Effect::Ask(
            k,
            Ask::Dialog(Box::new(move |setter, m, room, skin| {
                let mut d = Dialog::build(
                    Prompt {
                        title: &title,
                        close: &close,
                        body: "",
                        answer: Answer::Page {
                            width: if find { 520. } else { 600. },
                            height: if find { 428. } else { 452. },
                            sizing: Sizing::Fixed,
                            maximise: None,
                        },
                    },
                    setter,
                    m,
                    room.flow,
                    skin,
                )?;
                let mut ids = nodes.borrow_mut();
                let clock = Clock::new(Motion::Nothing);
                let px = |v: f32| (v * m.scale).round_ties_even() / m.scale;
                // The rows above and below the list are gathered into its card.
                d.tree
                    .set_style(d.card, column(0.).pad(Edges::all(px(8.))).grow(1));
                d.tree.remove(d.body);
                let head = column(0.).pad(Edges {
                    bottom: px(8.),
                    ..Default::default()
                });
                let head = d.tree.add(d.card, head, None).unwrap();
                if find {
                    let mut f = Field::new(Kind::Line, &search);
                    f.limit = 72;
                    let below = column(0.).pad(Edges {
                        bottom: px(4.),
                        ..Default::default()
                    });
                    let holder = d.tree.add(head, below, None).unwrap();
                    ids.search =
                        d.tree
                            .add(holder, Style::default(), Some(Box::new(Editor::new(f))));
                }
                ids.note = d.tree.add(
                    head,
                    Style::default().pad(Edges::of(px(3.), 0.)),
                    Some(Box::new(Label::new(&note, Role::Body, Token::Secondary))),
                );
                d.tree.show(ids.note.unwrap(), !note.is_empty());
                d.body = d.tree.add(d.card, column(0.).grow(1), None).unwrap();
                let columns = cols
                    .into_iter()
                    .map(|(s, n)| Column::new(&s, n, 48., n as f32))
                    .collect();
                let mut list = List::new(
                    &title,
                    columns,
                    List::header_height(&m),
                    m.measure.font_height(Role::Body.style(m.text)),
                )
                .unchosen();
                list.locale = locale;
                list.replace(
                    Where {
                        clock: &clock,
                        flow: room.flow,
                        scale: room.scale,
                        rect: d.tree.rect(d.body),
                    },
                    rows,
                );
                ids.list = d
                    .tree
                    .add(d.body, Style::default().grow(1), Some(Box::new(list)));
                if find {
                    let bar = d
                        .tree
                        .add(
                            d.card,
                            wrap().place(Place::End).pad(Edges {
                                top: px(12.),
                                ..Default::default()
                            }),
                            None,
                        )
                        .unwrap();
                    d.cancel = d.tree.add(
                        bar,
                        Style::default(),
                        Some(Box::new(Spoken(Button::new(cancel, Weight::Plain)))),
                    );
                    let mut b = Button::new(accept, Weight::Primary);
                    b.set_ability(&clock, Ability::Off);
                    d.accept = d.tree.add(bar, Style::default(), Some(Box::new(Spoken(b))));
                }
                d.arrange(setter, m, d.room, &title)?;
                d.focus(&clock, ids.search.or(ids.list).unwrap(), By::Keyboard);
                Ok(d)
            })),
        )
    }
    pub fn route(&mut self, s: &Session, event: Option<&Event>) {
        self.nodes.borrow_mut().owner = s.with_window(|w| w.number()).unwrap_or_default();
        if let Some(id) = s.with_dialog(|d| self.pass(d, event)).flatten() {
            s.press(id)
        }
    }
    /// The button it came to, for the session.
    fn pass(&mut self, d: &mut Dialog, event: Option<&Event>) -> Option<NodeId> {
        let clock = Clock::new(Motion::Nothing);
        let mut press = None;
        let mut twice = false;
        {
            let mut ids = self.nodes.borrow_mut();
            let list = ids.list?;
            let pos = Where {
                clock: &clock,
                flow: d.room.flow,
                scale: d.room.scale,
                rect: d.tree.rect(list),
            };
            if let Some(e) = event {
                let i = input::translate(e);
                let mut target = match e {
                    Event::Pointer(
                        Pointer::Down { at, .. }
                        | Pointer::Up { at, .. }
                        | Pointer::Moved(at)
                        | Pointer::Wheel { at, .. },
                    ) => d.tree.at(*at),
                    _ => d.focus,
                };
                if matches!(i, Some(Input::Down(_))) {
                    ids.down = target;
                    if let Some(id) = target {
                        d.focus(&clock, id, By::Pointer)
                    }
                } else if matches!(i, Some(Input::Up(_) | Input::Move(_))) {
                    target = ids.down.or(target)
                }
                if let Some(id) = target {
                    if id == list {
                        // A double click on a row uses it (AdvancedFind.cs, findList.DoubleClick).
                        d.tree.change::<List>(id, |l| {
                            if let Event::Pointer(Pointer::Wheel {
                                notches, across, ..
                            }) = e
                            {
                                l.wheel(
                                    pos,
                                    (120. * notches).round() as i32,
                                    Wheel::Lines(3),
                                    *across,
                                );
                            } else if let Some(i) = i {
                                l.handle(pos, i);
                                if let Event::Pointer(Pointer::Down {
                                    at,
                                    press: Press::Left,
                                    twice: true,
                                    ..
                                }) = e
                                {
                                    twice = l.double(pos, *at).is_some();
                                }
                            }
                            Some(Change::Look)
                        });
                    } else if Some(id) == ids.search {
                        input::editor(&mut d.tree, id, &clock, d.room, e, i, ids.owner);
                    } else if let Some(i) = i
                        && d.tree.get::<Spoken<Button>>(id).is_some()
                        && controls::tell::<Spoken<Button>>(&mut d.tree, id, &clock, d.room.flow, i)
                            .event
                            .is_some()
                    {
                        press = Some(id)
                    }
                }
                if matches!(i, Some(Input::Up(_) | Input::Lost)) {
                    ids.down = None
                }
            }
            let search = ids.search?;
            let query = d.tree.get::<Editor>(search).unwrap().value().to_owned();
            if query != self.query {
                let rows = self.filtered(&query);
                self.query = query;
                let note = if !self.note.is_empty() {
                    &self.note
                } else if rows.is_empty() {
                    &self.empty
                } else {
                    ""
                };
                let id = ids.note.unwrap();
                d.tree.change::<Label>(id, |l| l.set_text(note));
                d.tree.show(id, !note.is_empty());
                d.tree.change::<List>(list, |l| {
                    // Another search chooses none (ShowFound clears the list first).
                    l.replace(pos, vec![]);
                    l.replace(pos, rows);
                    Some(Change::Size)
                });
            }
            self.chosen = d
                .tree
                .get::<List>(list)
                .and_then(List::selected)
                .map(|r| r.key.clone());
            d.default = d.accept.filter(|_| self.chosen.is_some());
            if let Some(id) = d.accept {
                d.tree.change::<Spoken<Button>>(id, |b| {
                    b.0.set_ability(
                        &clock,
                        if self.chosen.is_some() {
                            Ability::Ready
                        } else {
                            Ability::Off
                        },
                    )
                });
            }
        }
        if twice && self.chosen.is_some() {
            press = d.accept
        }
        press
    }
}
#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
impl crate::page::Features {
    pub fn found(&mut self, r: car_window::page::ResultOf, out: &mut Vec<Effect>) {
        let Some(find) = self.draft.find.take() else {
            return;
        };
        if matches!(
            r,
            car_window::page::ResultOf::Dialog(car_ui::dialog::Outcome::Accept, _)
        ) && let Some(mut pair) = find.picked()
        {
            if let Some(shared) = &self.shared {
                shared.borrow_mut().remember(pair.clone());
                pair.1 = shared.borrow().name(&pair.0);
            }
            self.draft.select("message.conversation", pair);
            out.push(Effect::Rebuild)
        }
    }
}
