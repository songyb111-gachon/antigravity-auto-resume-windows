//! Examples use the normal list, cell labels and translated words. Nothing
//! from a real conversation enters either pane.
use crate::{
    frame::column,
    lists::State,
    model::*,
    scenes::{Kind, Part, scenes},
};
use car_machine::json::{Map, Value};
use car_platform::ui::window::{Event, Pointer};
use car_ui::{
    clock::{Clock, Motion},
    controls::{Control, Where},
    dialog::{Answer, Dialog, Prompt, Session, Sizing},
    layout::{Edges, Measuring, Place, Style},
    list::{Column, List, Row},
    scroll::Wheel,
    theme::{Role, Token},
    tree::{Change, Label, NodeId},
};
use car_window::{
    data::Data,
    display::{Words, number},
    header::Card,
    page::{Ask, Effect},
};
use std::{cell::Cell, rc::Rc};
enum Block {
    Text(String, Role, Token),
    Table(String, Vec<(String, u32)>, Vec<Row>),
}
fn sample(c: &Catalog, w: &Words<'_>, m: &Map, kind: Kind) -> Vec<String> {
    if m.contains_key("rule_id") || m.contains_key("prompt_id") {
        let name = get(m, "thread_id");
        let s = State {
            c: Catalog {
                words: c.words.clone(),
                locale: c.locale.clone(),
                ..Default::default()
            },
            names: vec![(name.into(), name.into())],
            ..Default::default()
        };
        let r = if m.contains_key("rule_id") {
            s.rule(m, w)
        } else {
            s.prompt(m, w)
        };
        return car_window::display::items(&r, "row_cells")
            .iter()
            .take(3)
            .filter_map(string)
            .map(str::to_owned)
            .collect();
    }
    let category = get(m, "category");
    let reason = w
        .data
        .lookup(w.locale, &format!("reason.{category}"))
        .or_else(|| {
            w.data
                .lookup(w.locale, &format!("field.recover_{category}"))
        })
        .unwrap_or_else(|| category.replace('_', " "));
    let mut cells = vec![get(m, "name").into(), w.code_label(m), reason];
    let note = get(m, "example_said");
    if !note.is_empty() {
        let status = if matches!(note, "cli" | "ide") {
            fields([("kinds", fields([("sample", note.into())]).into())])
        } else {
            fields([(note, Value::Array(vec!["sample".into()]))])
        };
        c.decorate(&status, m, kind == Kind::Pending, &mut cells)
    }
    if kind != Kind::Pending {
        cells.push(w.embed(w.when(number(m, "outcome_at"))))
    }
    if kind == Kind::Report {
        cells.remove(0);
    }
    cells
}
fn pane(c: &Catalog, w: &Words<'_>, key: &str, parts: Vec<Part>) -> Vec<Block> {
    let mut blocks = vec![Block::Text(c.w(key), Role::Heading, Token::Ink)];
    for part in parts {
        match part {
            Part::Sent(text) => {
                blocks.push(Block::Text(c.w("preview.title"), Role::Heading, Token::Ink));
                blocks.push(Block::Text(text, Role::Body, Token::Ink))
            }
            Part::Line(text) => blocks.push(Block::Text(text, Role::Body, Token::Ink)),
            Part::Table(kind, rows) => {
                let pending = kind == Kind::Pending;
                if rows.is_empty() {
                    blocks.push(Block::Text(
                        w.s(if pending {
                            "pending.empty"
                        } else {
                            "history.empty"
                        }),
                        Role::Body,
                        Token::Secondary,
                    ));
                    continue;
                }
                let mut cols = if pending {
                    vec![
                        ("pending.col_conversation", 140),
                        ("pending.col_status", 190),
                        ("pending.col_category", 110),
                    ]
                } else {
                    vec![
                        ("pending.col_conversation", 220),
                        ("history.col_outcome", 200),
                        ("pending.col_category", 130),
                        ("history.col_finished", 130),
                    ]
                };
                if kind == Kind::Report {
                    cols.remove(0);
                }
                let rows = rows
                    .iter()
                    .enumerate()
                    .map(|(i, m)| Row::new(i.to_string(), sample(c, w, m, kind)))
                    .collect();
                blocks.push(Block::Table(
                    w.s(if pending {
                        "nav.pending"
                    } else {
                        "nav.history"
                    }),
                    cols.into_iter().map(|(k, n)| (w.s(k), n)).collect(),
                    rows,
                ))
            }
        }
    }
    blocks
}
fn table(
    d: &mut Dialog,
    p: NodeId,
    m: Measuring<'_>,
    locale: &str,
    name: String,
    cols: Vec<(String, u32)>,
    rows: Vec<Row>,
) {
    let cols = cols
        .into_iter()
        .map(|(s, n)| Column::new(&s, n, 42., n as f32))
        .collect();
    let line = m.measure.font_height(Role::Body.style(m.text));
    let mut list = List::new(name, cols, List::header_height(&m), line).unchosen();
    list.locale = locale.into();
    let height = List::header_height(&m) + (line + 16.).max(34.) * rows.len() as f32 + 26.;
    list.replace(
        Where {
            clock: &Clock::new(Motion::Nothing),
            flow: d.room.flow,
            scale: d.room.scale,
            rect: d.tree.rect(p),
        },
        rows,
    );
    let card = d
        .tree
        .add(p, column(0.).pad(Edges::all(8.)), Some(Box::new(Card)))
        .unwrap();
    d.tree.add(
        card,
        Style::default().least(0., height),
        Some(Box::new(list)),
    );
}
#[derive(Default)]
pub struct Examples(Rc<Cell<Option<NodeId>>>);
impl Examples {
    pub fn ask(&self, c: &Catalog, d: &Data) -> Option<Effect> {
        let w = &Words {
            locale: &c.locale,
            data: d,
        };
        let [before, after] = scenes(c, w)?;
        let panes = [
            pane(c, w, "example.before", before),
            pane(c, w, "example.after", after),
        ];
        let title = c.fill("example.title", "name", c.name(&c.open));
        let note = c.w("example.note");
        let close = w.s("action.close");
        let locale = c.locale.clone();
        let scroll = self.0.clone();
        Some(Effect::Ask(
            "examples",
            Ask::Dialog(Box::new(move |setter, m, room, skin| {
                let width = (room.width as f32 / room.scale - 32.).clamp(240., 960.);
                let beside = (width - 49.) / 2. - 8. >= 320.;
                let mut d = Dialog::build(
                    Prompt {
                        title: &title,
                        close: &close,
                        body: "",
                        answer: Answer::Page {
                            width,
                            height: 400.,
                            sizing: Sizing::Fixed,
                            maximise: None,
                        },
                    },
                    setter,
                    m,
                    room.flow,
                    skin,
                )?;
                let ground = d.tree.holder(d.card).unwrap();
                d.tree.remove(d.card);
                let mut style = *d.tree.style(ground);
                style.kind = car_ui::layout::Kind::Page;
                d.tree.set_style(ground, style);
                scroll.set(Some(ground));
                d.card = d.tree.add(ground, column(0.), None).unwrap();
                d.body = d.tree.add(d.card, column(8.), None).unwrap();
                d.tree.add(
                    d.body,
                    Style::default(),
                    Some(Box::new(Label::new(note, Role::Body, Token::Secondary))),
                );
                let style = if beside {
                    Style::of(car_ui::layout::Kind::Row {
                        gap: 16.,
                        place: Place::Start,
                    })
                } else {
                    column(8.)
                };
                let pair = d.tree.add(d.body, style, None).unwrap();
                for blocks in panes {
                    let pane = d.tree.add(pair, column(8.).grow(1), None).unwrap();
                    for block in blocks {
                        match block {
                            Block::Text(s, r, t) => {
                                d.tree.add(
                                    pane,
                                    Style::default(),
                                    Some(Box::new(Label::new(s, r, t))),
                                );
                            }
                            Block::Table(name, cols, rows) => {
                                table(&mut d, pane, m, &locale, name, cols, rows)
                            }
                        }
                    }
                }
                let mut size = d.room;
                let min = (240. * room.scale) as i32;
                size.height = d
                    .tree
                    .tall(size.width, m)
                    .clamp(min, (room.height - (48. * room.scale) as i32).max(min));
                d.arrange(setter, m, size, &title)?;
                Ok(d)
            })),
        ))
    }
    pub fn route(&self, s: &Session, e: &Event) {
        if self.0.get().is_none() {
            return;
        }
        let clock = Clock::new(Motion::Nothing);
        s.with_dialog(|d| {
            let id = match e {
                Event::Pointer(
                    Pointer::Wheel { at, .. }
                    | Pointer::Down { at, .. }
                    | Pointer::Up { at, .. }
                    | Pointer::Moved(at),
                ) => d.tree.at(*at),
                _ => d.focus,
            };
            if let Some(id) = id
                && d.tree.get::<List>(id).is_some()
            {
                let pos = Where {
                    clock: &clock,
                    flow: d.room.flow,
                    scale: d.room.scale,
                    rect: d.tree.rect(id),
                };
                d.tree.change::<List>(id, |l| {
                    if let Some(i) = crate::input::translate(e) {
                        l.handle(pos, i);
                    }
                    if let Event::Pointer(Pointer::Wheel {
                        notches,
                        across: true,
                        ..
                    }) = e
                    {
                        l.wheel(pos, (notches * 120.).round() as i32, Wheel::Lines(3), true);
                    }
                    Some(Change::Look)
                });
            }
        });
    }
}
