//! The list owns its columns, measured widths, rows, selection and scrollers.
//! No lookup table in the window outlives a dismissed dialog.
use super::{form::*, *};
use car_platform::ui::{
    text::Setting,
    window::{Pointer, Press},
};
use car_ui::{
    clock::Clock,
    controls::{By, Control, Input as Signal, Key as Nav, Where},
    layout::{Edges, Style},
    list::{
        Column, List, Row,
        providers::{Part, Providers},
    },
    measure::padding,
    scroll::Wheel,
    theme::Role,
    tree::Change,
};
pub(crate) struct Table {
    pub id: Id,
    focused: bool,
    down: bool,
}

fn width(m: Measuring<'_>, s: &str) -> f32 {
    let e = m
        .measure
        .extent(s, &Setting::line(Role::Body.style(m.text)));
    let (a, b) = padding(e.line(), m.scale);
    e.width + a + b + 14.
}
pub(crate) fn place<'a>(d: &Dialog, id: Id, clock: &'a Clock) -> Where<'a> {
    Where {
        clock,
        scale: d.room.scale,
        flow: d.room.flow,
        rect: d.tree.rect(id),
    }
}
impl Table {
    pub fn add(
        d: &mut Dialog,
        m: Measuring<'_>,
        locale: &str,
        head: &str,
        cols: &[(&str, u32)],
        whole: bool,
    ) -> Self {
        let s = |k| crate::hero::word(locale, k);
        let mut columns = cols
            .iter()
            .map(|&(k, n)| {
                let title = s(k);
                // The text and its 14 dip gutter are snapped independently.
                let pixels = |d: f32| (d * m.scale).round_ties_even();
                let heading = (pixels(width(m, &title) - 14.) + pixels(14.)) / m.scale;
                Column::new(&title, n, heading, 0.)
            })
            .collect::<Vec<_>>();
        columns[0].whole = whole;
        let h = m.measure.font_height(Role::Body.style(m.text));
        let mut list = List::new(s(head), columns, h + 4., h);
        list.locale = locale.into();
        list.char_width = m
            .measure
            .extent(
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz",
                &Setting::line(Role::Body.style(m.text)),
            )
            .width
            / 52.;
        d.tree
            .set_style(d.card, column().pad(Edges::all(8.)).grow(1));
        let id = add(&mut d.tree, d.body, Style::default().grow(1), list);
        Self {
            id,
            focused: false,
            down: false,
        }
    }
    pub fn get<'a>(&self, d: &'a Dialog) -> &'a List {
        d.tree.get::<List>(self.id).unwrap()
    }

    // Take the viewport from the same W1 provider that describes the visible rows.
    pub(super) fn following(&self, d: &Dialog, c: &Clock, rows: &[Row]) -> bool {
        let list = self.get(d);
        let Some(last) = (if list.columns[0].descending == Some(true) {
            list.rows().first()
        } else {
            list.rows().last()
        }) else {
            return true;
        };
        let mut provider = Providers::default();
        let (nodes, _) = provider.read(&d.tree, c, d.name(), d.focus, d.room.flow);
        let mut top = None;
        for node in nodes {
            if let Some((id, Part::Row(key))) = provider.target(node.key)
                && id == self.id.key()
                && node.shown.h > 0
            {
                if key == &last.key && node.shown.h == node.at.h {
                    return true;
                }
                if top.is_none() {
                    top = Some(key.clone())
                }
            }
        }
        top.is_none_or(|key| !rows.iter().any(|r| r.key == key))
    }
    pub fn replace(
        &self,
        d: &mut Dialog,
        c: &Clock,
        m: Measuring<'_>,
        rows: Vec<Row>,
        refresh: bool,
        newest: bool,
    ) {
        let before = self.get(d).rows();
        if refresh
            && rows.len() == before.len()
            && rows.iter().zip(before).all(|(a, b)| a.cells == b.cells)
        {
            return;
        }
        let follow = newest && (!refresh || self.following(d, c, &rows));
        let at = place(d, self.id, c);
        d.tree.change::<List>(self.id, |l| {
            if !refresh {
                l.replace(at, vec![]);
            }
            for (index, col) in l.columns.iter_mut().enumerate() {
                col.widest = rows
                    .iter()
                    .take(200)
                    .filter_map(|r| {
                        r.cells.get(index).map(|v| {
                            width(m, v)
                                + if index == 1 && r.chip.is_some() {
                                    18.
                                } else {
                                    0.
                                }
                        })
                    })
                    .fold(0., f32::max);
            }
            let first = l.rows().is_empty();
            let n = rows.len();
            l.replace(at, rows);
            // W1 auto-selects the first record on initial fill. Neither dialog
            // has a chosen row until the user chooses one.
            if first && l.selected().is_some() {
                l.modified(at, Nav::Space, true, false);
            }
            if follow && n > 0 {
                l.show(
                    at,
                    if l.columns[0].descending == Some(true) {
                        0
                    } else {
                        n - 1
                    },
                )
            }
            Some(Change::Look)
        });
    }

    pub fn input(&mut self, t: &mut Turn<'_>) -> bool {
        let mut sort = false;
        let d = &mut t.dialog;
        let at = place(d, self.id, &t.input.clock);
        let focused = d.focus == Some(self.id);
        d.tree.change::<List>(self.id, |l| {
            if self.focused != focused {
                self.focused = focused;
                l.handle(
                    at,
                    if focused {
                        Signal::Focus(By::Keyboard)
                    } else {
                        Signal::Blur
                    },
                );
            }
            match t.event {
                Some(Event::Pointer(Pointer::Down {
                    at: p,
                    press: Press::Left,
                    ..
                })) if at.rect.contains(*p) => {
                    self.down = true;
                    l.handle(at, Signal::Down(*p));
                }
                Some(Event::Pointer(Pointer::Up {
                    at: p,
                    press: Press::Left,
                })) if self.down => {
                    self.down = false;
                    let hit = l.handle(at, Signal::Up(*p)).event;
                    sort = l.sortable && matches!(hit, Some(car_ui::list::Event::Heading(0)));
                }
                Some(Event::Pointer(Pointer::Moved(p))) => {
                    l.handle(at, Signal::Move(*p));
                }
                Some(Event::Pointer(Pointer::Left)) => {
                    l.handle(at, Signal::Leave);
                }
                Some(Event::Uncaptured | Event::Focus(false)) => {
                    self.down = false;
                    l.handle(at, Signal::Lost);
                }
                Some(Event::Pointer(Pointer::Wheel {
                    at: p,
                    notches,
                    across,
                    ..
                })) if at.rect.contains(*p) => {
                    l.wheel(at, (notches * 120.) as i32, Wheel::system(), *across);
                }
                Some(Event::Text(ch)) if focused && l.heading_focus.is_none() => {
                    l.letter(at, *ch);
                }
                Some(Event::Key(k)) if focused && k.down && !k.held.alt => {
                    if let Some((_, hit)) = l.heading_key(at, *k) {
                        sort = matches!(hit, Some(car_ui::list::Event::Heading(0)));
                        return Some(Change::Look);
                    }
                    let ctrl = k.held.control;
                    let shift = k.held.shift;
                    let key = match k.code {
                        32 => Nav::Space,
                        35 => Nav::End,
                        36 => Nav::Home,
                        37 => Nav::Left,
                        38 => Nav::Up,
                        39 => Nav::Right,
                        40 => Nav::Down,
                        33 | 34 => {
                            l.page_with(at, k.code == 34, ctrl && !shift);
                            return Some(Change::Look);
                        }
                        _ => return None,
                    };
                    l.modified(at, key, ctrl, shift);
                }
                None => {
                    l.beat(at);
                    return None;
                }
                _ => return None,
            }
            Some(Change::Look)
        });
        sort
    }
}
#[cfg(test)]
pub(crate) fn audit_list(d: &Dialog, table: &Table, c: &Clock) -> Vec<String> {
    use car_ui::audit;
    let mut provider = Providers::default();
    let (nodes, _) = provider.read(&d.tree, c, d.name(), d.focus, d.room.flow);
    let list = table.get(d);
    let mut checks = audit::Checks::new(d.room.scale, d.room.flow);
    let mut heads = vec![];
    for n in nodes {
        if let Some((_, Part::Heading(i))) = provider.target(n.key) {
            heads.push(audit::Column {
                at: n.at,
                heading: (list.columns[*i].heading * d.room.scale).round_ties_even() as i32
                    - (14. * d.room.scale).round_ties_even() as i32,
            });
        }
    }
    checks.list(d.tree.pixels(table.id), Some(d.tree.pixels(d.card)), &heads);
    checks.lines
}
