use super::*;
use car_platform::ui::Point;
use car_ui::list::providers::{Part, Providers};
use std::time::Duration;
#[derive(Default)]
pub(super) struct Still {
    selected: bool,
    answered: bool,
}
pub(super) fn anchor(v: &View<'_>, key: &str) -> Point {
    let id = v.nodes.id(LIST).unwrap();
    let mut providers = Providers::default();
    let (nodes, _) = providers.read(v.tree, v.clock, "", None, v.room.flow);
    for n in nodes {
        if matches!(providers.target(n.key),Some((owner,Part::Row(k))) if owner==id.key()&&k==key)
            && n.shown.h > 0
        {
            return Point::new(
                (n.at.x + n.at.w / 2) as f32 / v.room.scale,
                (n.at.y + n.at.h / 2) as f32 / v.room.scale,
            );
        }
    }
    v.tree.rect(id).centre()
}
impl Pending {
    pub(super) fn frame(
        &mut self,
        f: Frame<'_>,
        v: &mut View<'_>,
        a: &Answers,
        notes: &mut Vec<String>,
    ) {
        let index = f.map("selected")["pending"].as_u64();
        let id = v.nodes.id(LIST).unwrap();
        let place = table::at(v, id);
        if index.is_some() || self.still.selected {
            let target = index
                .and_then(|i| self.list.rows.get(i as usize))
                .map(|(_, r)| r.key.as_str());
            if self.list.selected.as_deref() != target {
                v.tree.change::<List>(id, |l| {
                    table::select(l, place, target);
                    Some(Change::Look)
                });
                self.list.remember(v);
                self.actions.selected();
                self.details(v);
            }
        }
        self.still.selected = index.is_some();
        let retry = f.text("answered") == Some("retry-now");
        if retry && !self.still.answered {
            if let Some(row) = self.list.chosen()
                && let Some(result) = crate::timeline::result(a, "retry-now", row)
            {
                self.actions.note_reply(
                    Action::Retry,
                    row,
                    &result,
                    &Words {
                        locale: v.locale,
                        data: v.data,
                    },
                );
                self.details(v);
            } else {
                notes.push("No retry-now answer for the selected record".into())
            }
        }
        self.still.answered = retry;
        let scroll = f.map("explain");
        let g = v.nodes.id("pending.gates").unwrap();
        let rect = v.tree.rect(g);
        v.tree.change::<Gates>(g, |g| {
            g.arrange(v.measure, rect, v.room.flow);
            g.scroll.borrow_mut().notched(
                scroll["notches"].as_u64().unwrap_or_default().min(10000) as u32,
                scroll["glide_ms"].as_u64().map(Duration::from_millis),
            );
            Some(Change::Look)
        });
        let index = |s: &str, prefix: &str| s.strip_prefix(prefix)?.parse::<usize>().ok();
        let hover = f.text("hover").unwrap_or_default();
        use car_ui::controls::{Control, Input};
        let mut providers = Providers::default();
        let (nodes, _) = providers.read(v.tree, v.clock, "", v.nodes.focused, v.room.flow);
        let rects = nodes
            .into_iter()
            .filter_map(|n| match providers.target(n.key) {
                Some((owner, Part::Row(key))) if owner == id.key() && n.shown.h > 0 => {
                    Some((key.clone(), n.at))
                }
                _ => None,
            })
            .collect::<std::collections::HashMap<_, _>>();
        let rect = |i: usize| {
            self.list
                .rows
                .get(i)
                .and_then(|(_, r)| rects.get(&r.key))
                .copied()
        };
        let scale = v.room.scale;
        let centre = |r: car_platform::ui::Pixels| {
            Point::new(
                (r.x + r.w / 2) as f32 / scale,
                (r.y + r.h / 2) as f32 / scale,
            )
        };
        for (i, key) in TASKS.iter().enumerate() {
            crate::timeline::target(v, key, rect(i))
        }
        let input = index(hover, "task.")
            .and_then(rect)
            .map_or(Input::Leave, |r| Input::Move(centre(r)));
        v.tree.change::<List>(id, |l| l.handle(place, input).change);
        let plan = f.map("menu");
        let mut popup = Popup::default();
        if let Some(ms) = plan["close_ms"].as_f64().filter(|ms| *ms >= 0.) {
            popup = std::mem::take(&mut *self.popup.borrow_mut());
            if !popup.closing(ms) {
                notes.push("No open row menu to close".into())
            }
        } else if let Some(at) = plan["at"].as_str() {
            if v.theme.is_contrast() {
                notes.push("The contrast menu is native".into())
            } else if let Some(i) = index(at, "task.")
                && let Some(r) = rect(i)
            {
                let row = self.list.rows[i].0.record().to_row();
                if actions::real(row) && text(row, "thread_id").is_some() {
                    popup = Popup::open(v, row, centre(r), false);
                    popup.opening(v.room.scale, plan["appear_ms"].as_f64());
                    if let Some(i) = index(hover, "menu.") {
                        popup.highlight(v, i)
                    }
                } else {
                    notes.push(format!("No menu on {at}"))
                }
            } else {
                notes.push(format!("No visible Pending row {at}"))
            }
        }
        for (i, key) in ITEMS.iter().enumerate() {
            crate::timeline::target(v, key, popup.item(i, v.room.scale))
        }
        *self.popup.borrow_mut() = popup;
        crate::timeline::render(f, v, a, self.list.chosen(), notes);
    }
}
// Keys in a frame are static, as are View keys. The dashboard job has a
// fixed viewport. It can show fewer than 32 complete Pending rows at once.
const TASKS: &[Key] = &[
    "task.0", "task.1", "task.2", "task.3", "task.4", "task.5", "task.6", "task.7", "task.8",
    "task.9", "task.10", "task.11", "task.12", "task.13", "task.14", "task.15", "task.16",
    "task.17", "task.18", "task.19", "task.20", "task.21", "task.22", "task.23", "task.24",
    "task.25", "task.26", "task.27", "task.28", "task.29", "task.30", "task.31",
];
const ITEMS: &[Key] = &[
    "menu.0", "menu.1", "menu.2", "menu.3", "menu.4", "menu.5", "menu.6", "menu.7", "menu.8",
    "menu.9",
];
