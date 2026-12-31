//! Only the displayed rows move. The catalog keeps its original order.
use super::{Features, List, Token, View, Where, get};
use car_platform::ui::popup::compare;
use car_ui::list::Row;

/// The place of the chosen feature among the rows as they stand.
pub(super) fn chosen(list: &List) -> Option<usize> {
    let key = &list.selected()?.key;
    list.rows().iter().position(|r| r.key == *key)
}
#[derive(Default)]
pub(crate) struct Bookmark {
    order: Option<(usize, bool)>,
    selected: String,
}
impl Bookmark {
    pub fn encode(&self) -> Option<String> {
        let order = match self.order {
            Some((0, false)) => "name",
            Some((0, true)) => "-name",
            Some((1, false)) => "state",
            Some((1, true)) => "-state",
            _ if self.selected.is_empty() => return None,
            _ => "usual",
        };
        Some(format!("{order}:{}", self.selected))
    }
    pub fn decode(s: &str) -> Option<Self> {
        let (key, id) = s.split_once(':')?;
        if id.len() > 64 || !id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
            return None;
        }
        let order = match key {
            "name" => Some((0, false)),
            "-name" => Some((0, true)),
            "state" => Some((1, false)),
            "-state" => Some((1, true)),
            "usual" => None,
            _ => return None,
        };
        Some(Self {
            order,
            selected: id.into(),
        })
    }
}
impl Features {
    pub(crate) fn attach_view(&mut self, v: &View<'_>) {
        let shared = crate::lists::shared(v);
        if self.shared.is_none()
            && let Some(s) = &shared
        {
            let view = &s.borrow().view;
            self.order = view.order;
            if self.c.open.is_empty() && self.c.requested.is_none() && !view.selected.is_empty() {
                self.c.requested = Some(view.selected.clone());
            }
        }
        self.shared = shared;
    }
    pub(crate) fn remember_view(&self) {
        if let Some(s) = &self.shared {
            let view = &mut s.borrow_mut().view;
            view.order = self.order;
            view.selected
                .clone_from(self.c.requested.as_ref().unwrap_or(&self.c.open));
        }
    }
    pub(super) fn feature_rows(&self) -> Vec<Row> {
        let c = &self.c;
        let mut rows: Vec<_> = c
            .rows()
            .map(|r| {
                let id = get(r, "id");
                let mut row = Row::new(id, vec![c.name(id), c.state(r)]);
                let (rank, chip) = match get(r, "state") {
                    "armed" => (0, Token::Success),
                    "shadow" => (1, Token::Waiting),
                    _ => (2, Token::Paused),
                };
                row.chip = Some(chip);
                (rank, row)
            })
            .collect();
        // Stable in both directions, even when switching from the other heading.
        if let Some((col, down)) = self.order {
            rows.sort_by(|(left, a), (right, b)| {
                let cmp = if col == 0 {
                    compare(&c.locale, &a.cells[0], &b.cells[0])
                } else {
                    left.cmp(right)
                };
                if down { cmp.reverse() } else { cmp }
            });
        }
        rows.into_iter().map(|(_, row)| row).collect()
    }
    pub(super) fn headings(&self, list: &mut List) {
        for (i, col) in list.columns.iter_mut().enumerate() {
            col.descending = self.order.filter(|&(j, _)| i == j).map(|(_, down)| down);
        }
    }
    pub(super) fn remember_top(&mut self, list: &List, scrolling: bool) {
        let first = list.first_row();
        if scrolling {
            self.list_row = None;
        }
        self.list_anchor = if self.order.is_some() && first > 0 {
            list.rows().get(first as usize).map(|r| r.key.clone())
        } else {
            None
        };
        self.list_top = Some(first);
    }

    pub(super) fn restore_top(&mut self, list: &mut List, pos: Where<'_>) {
        let row = chosen(list);
        let first = self.list_top.unwrap_or(0);
        let anchor = self
            .list_anchor
            .as_ref()
            .filter(|_| first > 0)
            .and_then(|key| list.rows().iter().position(|r| r.key == *key));
        list.set_first_row(pos, anchor.map_or(first, |i| i as i32));
        // A selection revealed by sorting follows its own moves until the person scrolls.
        if self.list_top.is_none()
            || self.order.is_some() && self.list_row.is_some() && self.list_row != row
        {
            list.reveal_selection(pos);
            self.list_row = row;
        }
        self.remember_top(list, false);
    }

    pub(super) fn heading_key(
        &mut self,
        list: &mut List,
        pos: Where<'_>,
        k: car_platform::ui::window::Key,
    ) -> bool {
        let Some(i) = list.heading_focus else {
            list.focus_heading(pos, 0);
            return true;
        };
        let last = list.columns.len() - 1;
        match k.code {
            9 if k.held.shift => {
                list.heading_focus = None;
                return false;
            }
            9 | 27 => list.heading_focus = None,
            13 | 32 => {
                if !k.again {
                    self.sort(list, pos, i);
                }
            }
            36 => list.focus_heading(pos, 0),
            35 => list.focus_heading(pos, last),
            37 | 39 => {
                let forward = (k.code == 39) != (pos.flow == car_ui::layout::Flow::RightToLeft);
                list.focus_heading(
                    pos,
                    if forward {
                        (i + 1).min(last)
                    } else {
                        i.saturating_sub(1)
                    },
                );
            }
            _ => return false,
        }
        true
    }
    pub(super) fn sort(&mut self, list: &mut List, pos: Where<'_>, i: usize) {
        self.order = match self.order {
            Some((j, down)) if i == j => (!down).then_some((i, true)),
            _ => Some((i, false)),
        };
        self.remember_view();
        self.headings(list);
        list.replace(pos, self.feature_rows());
        list.reveal_selection(pos);
        self.list_row = chosen(list);
    }
}
