//! The W1 list owns its switches and scroll bars. Save identities across a new host.
use super::*;
use crate::{
    header::Card,
    page::{Label, View},
};
use car_platform::ui::{
    Colour, Rect,
    text::Setting,
    window::{Event, Pointer, Press},
};
use car_surface::wire::PendingRow;
use car_ui::{
    access::Act,
    controls::{By, Control, Input, Key as ButtonKey, Where, chip::Chip},
    layout::{Edges, Kind, Measuring, Place, Style},
    list::{
        Column, Context, Event as Hit, List, Row,
        providers::{Part as Target, Providers},
    },
    paint::Skin,
    scroll::Wheel,
    theme::{Role, Token},
    tree::{Change, NodeId, Tree, Widget},
};
use std::time::Duration;
pub(crate) const LIST: Key = "records";
const EMPTY: Key = "records.empty";
pub(crate) fn column() -> Style {
    Style::of(Kind::Column {
        gap: 0.,
        place: Place::Fill,
    })
}
pub(crate) struct Ground;
impl Widget for Ground {
    fn ground(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(Token::Canvas))
    }
}
pub(crate) fn body(v: &mut View<'_>) -> NodeId {
    v.tree.set_style(v.host, column());
    v.tree
        .add(v.host, column().grow(1), Some(Box::new(Ground)))
        .unwrap()
}
pub(crate) fn key(m: &Map) -> Option<&str> {
    text(m, "interruption_id").or_else(|| text(m, "row_key"))
}
pub(crate) fn category(w: &Words<'_>, m: &Map) -> String {
    let k = text(m, "category").unwrap_or_default();
    w.data
        .lookup(w.locale, &format!("reason.{k}"))
        .or_else(|| w.data.lookup(w.locale, &format!("field.recover_{k}")))
        .unwrap_or_else(|| k.replace('_', " "))
}
fn tone(r: &Map) -> Token {
    if overlay(r, "paused") || overlay(r, "thread_disabled") {
        return Token::Paused;
    }
    match text(r, "code").unwrap_or_default() {
        "recovered" | "delivered_legacy" => Token::Success,
        "waiting_reset" | "waiting_usage" | "waiting_thread" | "scheduled" => Token::Waiting,
        "submission_claimed" | "submitted" | "turn_running" | "turn_finishing" => Token::Accent,
        "failed_retryable" | "no_progress" | "exhausted" | "handed_over" | "outcome_unverified"
        | "submission_unknown" | "withdrawing" => Token::Warning,
        "failed_terminal" | "recovery_failed" => Token::Danger,
        _ => Token::Paused,
    }
}
pub(crate) fn countdown(w: &Words<'_>, r: &Map) -> String {
    let at = number(r, "eligible_at");
    if at <= 0. {
        String::new()
    } else if at <= w.data.now {
        w.s("pending.due")
    } else {
        w.countdown(at - w.data.now)
    }
}
fn numeric(m: &Map, k: &str) -> bool {
    matches!(m.get(k), Some(Value::Int(_) | Value::Float(_)))
}
pub(crate) type Record = (PendingRow, Row);
pub(crate) fn records(v: &View<'_>, pending: bool) -> Option<Vec<Record>> {
    let snapshot = v.data.snapshot.as_ref()?;
    let demo = v.data.demo.as_ref().and_then(|d| d.row(pending));
    let source = match if pending {
        &snapshot.pending
    } else {
        &snapshot.history
    } {
        Part::Got(source) => source.as_slice(),
        _ if demo.is_some() => &[],
        _ => return None,
    };
    let mut rows: Vec<_> = source
        .iter()
        .filter_map(|r| PendingRow::read(Value::Object(r.record().to_row().clone())))
        .collect();
    let ext = v.plug.list_ext(if pending {
        crate::plug::ListKind::Pending
    } else {
        crate::plug::ListKind::History
    });
    if let Some(ext) = ext {
        ext.join(&mut rows)
    }
    if let Some(row) = demo.and_then(|r| PendingRow::read(Value::Object(r.clone()))) {
        if pending {
            rows.push(row)
        } else {
            rows.insert(0, row)
        }
    }
    let w = Words {
        locale: v.locale,
        data: v.data,
    };
    // Keep ordinary keys stable. Disambiguate repeated ids by conversation
    // and occurrence, in a namespace disjoint from even malformed wire keys.
    let mut seen = std::collections::HashSet::new();
    let mut repeated = std::collections::HashSet::new();
    for row in &rows {
        if let Some(id) = key(row.record().to_row())
            && !seen.insert(id.to_owned())
        {
            repeated.insert(id.to_owned());
        }
    }
    let mut occurrences = std::collections::HashMap::new();
    Some(
        rows.into_iter()
            .enumerate()
            .map(|(i, row)| {
                let m = row.record().to_row();
                let mut name = conversation(m);
                if let Some(home) = text(m, "home").filter(|s| !s.is_empty()) {
                    name.push_str(" · ");
                    name.push_str(home)
                }
                let mut kind = category(&w, m);
                if numeric(m, "context_tokens") {
                    let n = (number(m, "context_tokens") as i64).to_string();
                    let grouped = n
                        .as_bytes()
                        .rchunks(3)
                        .rev()
                        .filter_map(|p| std::str::from_utf8(p).ok())
                        .collect::<Vec<_>>()
                        .join(",");
                    kind.push_str(" · ");
                    kind.push_str(&w.field("pending.tokens", "n", grouped));
                }
                let mut cells = vec![name, w.code_label(m), kind];
                if pending {
                    let mut attempts = (number(m, "recovery_attempts") as i32).to_string();
                    if numeric(m, "attempt_limit") {
                        attempts.push_str(&format!("/{}", number(m, "attempt_limit") as i32))
                    }
                    cells.extend([countdown(&w, m), attempts, String::new()]);
                } else {
                    cells.extend(
                        ["detected_at", "outcome_at"]
                            .map(|field| w.embed(w.when(number(m, field)))),
                    );
                }
                if let Some(ext) = ext {
                    ext.cells(&row, &mut cells)
                }
                cells.resize(if pending { 6 } else { 5 }, String::new());
                let mut line = Row::new(
                    match key(m) {
                        Some(id) if repeated.contains(id) || id.starts_with('\0') => {
                            let thread = text(m, "thread_id").unwrap_or_default();
                            let n = occurrences
                                .entry((id.to_owned(), thread.to_owned()))
                                .or_insert(0usize);
                            *n += 1;
                            format!("\0{}:{id}:{thread}:{n}", id.len())
                        }
                        Some(id) => id.to_owned(),
                        None => format!("\0#{i}"),
                    },
                    cells,
                );
                line.chip = Some(tone(m));
                line.switch = (pending && !edition(m) && !yes(m, "demo")).then(|| on(m));
                (row, line)
            })
            .collect(),
    )
}
pub(crate) fn list(name: String, locale: &str, spec: &[(&str, u32)], m: Measuring<'_>) -> List {
    let cols = spec
        .iter()
        .map(|&(s, n)| {
            let padded = padded(width(s, m), m);
            let mut col = Column::new(s, n, padded.max(48.), 0.);
            col.switch = spec.len() == 6 && n == 100;
            col
        })
        .collect();
    let style = Role::Body.style(m.text);
    let font = m.measure.font_height(style);
    let mut l = List::new(name, cols, List::header_height(&m), font);
    l.locale = locale.into();
    l.char_width = m
        .measure
        .extent("abcdefghijklmnopqrstuvwxyz", &Setting::line(style))
        .width
        / 26.;
    l
}
fn padded(words: f32, m: Measuring<'_>) -> f32 {
    (m.up(words) as f32 + (14. * m.scale).round_ties_even()) / m.scale
}
fn width(s: &str, m: Measuring<'_>) -> f32 {
    Label::new(s, Role::Body, Token::Ink)
        .one_line()
        .widths(&m)
        .ideal
}
pub(crate) fn sample(l: &mut List, rows: &[Row], m: Measuring<'_>) {
    for (j, col) in l.columns.iter_mut().enumerate() {
        col.widest = rows
            .iter()
            .take(200)
            .map(|r| {
                let val = &r.cells[j];
                let words = if j == 1 && r.chip.is_some() {
                    Chip::new(val, Token::Ink).widths(&m).ideal
                } else {
                    width(val, m)
                };
                padded(words, m)
            })
            .fold(0., f32::max);
    }
}
pub(crate) fn at<'a>(v: &View<'a>, id: NodeId) -> Where<'a> {
    Where {
        clock: v.clock,
        flow: v.room.flow,
        scale: v.room.scale,
        rect: v.tree.rect(id),
    }
}
pub(crate) fn sync_focus(tree: &mut Tree, id: NodeId, at: Where<'_>, focus: bool) {
    use car_ui::controls::Focus;
    tree.change::<List>(id, |l| {
        if (l.touch().press().focus() != Focus::Away) == focus {
            return None;
        }
        l.handle(
            at,
            if focus {
                Input::Focus(By::Keyboard)
            } else {
                Input::Blur
            },
        )
        .change
    })
}
#[derive(Default)]
pub(crate) struct Table {
    pub rows: Vec<Record>,
    pub selected: Option<String>,
    demo_selected: Option<u64>,
    focused: Option<String>,
    top: Option<String>,
    filled: bool,
    restore: bool,
    pub mouse: Mouse,
    pub access: Vec<Act>,
}
impl Table {
    pub fn row(&self, id: &str) -> Option<&PendingRow> {
        self.rows.iter().find(|(_, r)| r.key == id).map(|(r, _)| r)
    }
    pub fn chosen(&self) -> Option<&Map> {
        Some(self.row(self.selected.as_deref()?)?.record().to_row())
    }
    pub fn build(&mut self, v: &mut View<'_>, root: NodeId, pending: bool) -> NodeId {
        self.restore = self.filled;
        self.mouse = Mouse::default();
        let keys: &[(&str, u32)] = if pending {
            &[
                ("pending.col_conversation", 140),
                ("pending.col_status", 190),
                ("pending.col_category", 110),
                ("pending.col_next", 84),
                ("pending.col_attempts", 70),
                ("pending.col_resume", 100),
            ]
        } else {
            &[
                ("pending.col_conversation", 220),
                ("history.col_outcome", 200),
                ("pending.col_category", 130),
                ("history.col_detected", 130),
                ("history.col_finished", 130),
            ]
        };
        let titles: Vec<_> = keys.iter().map(|&(k, n)| (v.word(k), n)).collect();
        let mut l = list(
            v.word(if pending {
                "nav.pending"
            } else {
                "nav.history"
            }),
            v.locale,
            &titles
                .iter()
                .map(|(s, n)| (s.as_str(), *n))
                .collect::<Vec<_>>(),
            v.measure,
        );
        let window = Rect::new(
            0.,
            0.,
            v.room.width as f32 / v.room.scale,
            v.room.height as f32 / v.room.scale,
        );
        l.sortable = true;
        l.wait.window = Some(window);
        l.wait.owner(v.clock, true);
        if v.data.snapshot_wait {
            l.wait.begin(v.clock)
        }
        let empty = v
            .tree
            .add(
                root,
                Style::default(),
                Some(Box::new(l.empty("", &v.word("status.loading")).unwrap())),
            )
            .unwrap();
        v.nodes.name(EMPTY, empty);
        let split = v
            .tree
            .add(
                root,
                Style::of(Kind::Row {
                    gap: 14.,
                    place: Place::Fill,
                })
                .grow(1),
                None,
            )
            .unwrap();
        let card = v
            .tree
            .add(
                split,
                column().pad(Edges::all(8.)).grow(1),
                Some(Box::new(Card)),
            )
            .unwrap();
        v.nodes.name("records.card", card);
        let id = v
            .tree
            .add(card, Style::default().grow(1), Some(Box::new(l)))
            .unwrap();
        v.nodes.name(LIST, id);
        v.nodes.stops.push(id);
        split
    }
    pub fn write(
        &mut self,
        v: &mut View<'_>,
        empty: &str,
        sort: Option<(usize, bool)>,
        reveal: bool,
    ) {
        let id = v.nodes.id(LIST).unwrap();
        let place = at(v, id);
        let loading = v.word("status.loading");
        let mut next = None;
        let demo = v.data.demo.as_ref().and_then(|d| d.select);
        let select_demo = demo.is_some() && demo != self.demo_selected;
        self.demo_selected = demo;
        let mut moved = false;
        v.tree.change::<List>(id, |l| {
            let ended = l.wait.waiting() && !v.data.snapshot_wait;
            if ended {
                l.wait.end(v.clock)
            }
            let same = l.rows().len() == self.rows.len()
                && l.rows().iter().zip(&self.rows).all(|(a, (_, b))| {
                    a.key == b.key && a.cells == b.cells && a.chip == b.chip && a.switch == b.switch
                });
            moved = !same || reveal;
            let mut changed = ended || moved;
            for (j, col) in l.columns.iter_mut().enumerate() {
                let arrow = sort.filter(|&(k, _)| j == k).map(|(_, down)| down);
                changed |= arrow != col.descending;
                col.descending = arrow;
            }
            if !same {
                let rows: Vec<_> = self.rows.iter().map(|(_, line)| line.clone()).collect();
                sample(l, &rows, v.measure);
                l.replace(place, rows);
                if self.restore {
                    select(l, place, self.selected.as_deref());
                    if let Some(key) = &self.focused {
                        l.perform(place, Some(&Target::Row(key.clone())), Act::Focus);
                    }
                    if let Some(i) = l
                        .rows()
                        .iter()
                        .position(|r| Some(&r.key) == self.top.as_ref())
                    {
                        l.perform(place, None, Act::ScrollTo(0.));
                        l.wheel(place, -120, Wheel::Lines(i as _), false);
                    }
                }
            }
            if select_demo
                && let Some((_, line)) = self
                    .rows
                    .iter()
                    .find(|(r, _)| yes(r.record().to_row(), "demo"))
            {
                select(l, place, Some(&line.key));
                l.reveal_selection(place);
                changed = true;
            }
            if reveal {
                if l.selected().is_some() {
                    l.reveal_selection(place)
                } else {
                    l.show(place, 0)
                }
            }
            next = l.empty(empty, &loading);
            changed.then_some(Change::Look)
        });
        let e = v.nodes.id(EMPTY).unwrap();
        v.tree.show(e, next.is_some());
        if let Some(new) = next {
            v.tree.change::<car_ui::list::Empty>(e, |old| {
                if old.name() == new.name() {
                    None
                } else {
                    *old = new;
                    Some(Change::Size)
                }
            })
        }
        self.filled |= !self.rows.is_empty();
        self.restore = self.filled && self.rows.is_empty();
        if moved || self.rows.is_empty() {
            self.remember(v)
        }
    }
    pub fn remember(&mut self, v: &View<'_>) {
        let id = v.nodes.id(LIST).unwrap();
        let l = v.tree.get::<List>(id).unwrap();
        self.selected = l.selected().map(|r| r.key.clone());
        self.focused = l.focused().map(|r| r.key.clone());
        if v.tree.rect(id).h <= 0. {
            return;
        }
        let mut p = Providers::default();
        let (nodes, _) = p.read(v.tree, v.clock, "", None, v.room.flow);
        self.top = nodes.iter().find_map(|n| {
            if n.shown.h <= 0 {
                return None;
            }
            match p.target(n.key) {
                Some((owner, Target::Row(key))) if owner == id.key() => Some(key.clone()),
                _ => None,
            }
        });
    }
    pub fn perform(&mut self, v: &mut View<'_>, a: Act, p: &Target) -> Option<Hit> {
        let id = v.nodes.id(LIST)?;
        let place = at(v, id);
        let mut hit = None;
        v.tree.change::<List>(id, |l| {
            hit = l.perform(place, Some(p), a);
            Some(Change::Look)
        });
        self.remember(v);
        hit
    }
    pub fn update(&mut self, v: &mut View<'_>) {
        let id = v.nodes.id(LIST).unwrap();
        let place = at(v, id);
        sync_focus(v.tree, id, place, v.nodes.focused == Some(id));
        if self.mouse.due(v.clock) {
            v.tree.change::<List>(id, |l| {
                self.mouse.route(l, place, &Event::Beat, false, false);
                Some(Change::Look)
            });
            self.remember(v);
        }
        if !self.access.is_empty() {
            v.tree.change::<List>(id, |l| {
                for act in self.access.drain(..) {
                    l.perform(place, None, act);
                }
                Some(Change::Look)
            });
            self.remember(v)
        }
    }
}
pub(crate) fn select(l: &mut List, at: Where<'_>, id: Option<&str>) {
    if let Some(id) = id.filter(|id| l.rows().iter().any(|r| r.key == *id)) {
        l.perform(at, Some(&Target::Row(id.into())), Act::Choose);
    } else if let Some(key) = l.selected().map(|r| r.key.clone()) {
        l.perform(at, Some(&Target::Row(key)), Act::Focus);
        l.modified(at, ButtonKey::Space, true, false);
    }
}
pub(crate) fn key_code(code: u16) -> Option<ButtonKey> {
    use ButtonKey::*;
    Some(match code {
        13 => Enter,
        27 => Escape,
        32 => Space,
        35 => End,
        36 => Home,
        37 => Left,
        38 => Up,
        39 => Right,
        40 => Down,
        _ => return None,
    })
}
#[derive(Default)]
pub(crate) struct Mouse {
    pub held: bool,
    inside: bool,
    repeat: Duration,
}
impl Mouse {
    pub fn due(&self, clock: &car_ui::clock::Clock) -> bool {
        self.held && clock.now() >= self.repeat
    }
    pub fn route(
        &mut self,
        l: &mut List,
        at: Where<'_>,
        event: &Event,
        focus: bool,
        pending: bool,
    ) -> (bool, Option<Hit>) {
        let input = match *event {
            Event::Pointer(Pointer::Down {
                at: p,
                press: Press::Right,
                ..
            }) if at.rect.contains(p) => return (true, l.secondary_down(at, p)),
            Event::Menu(p) if pending && p.map_or(focus, |p| at.rect.contains(p)) => {
                return (true, l.context(at, p.map_or(Context::Menu, Context::Right)));
            }
            Event::Pointer(Pointer::Down {
                at: p,
                press: Press::Left,
                twice,
                ..
            }) if at.rect.contains(p) => {
                if twice
                    && pending
                    && let Some(hit) = l.context(at, Context::Double(p))
                {
                    return (true, Some(hit));
                }
                self.held = true;
                self.repeat = at.clock.now()
                    + car_ui::scroll::held_after(car_platform::ui::popup::keyboard_delay());
                Input::Down(p)
            }
            Event::Pointer(Pointer::Up {
                at: p,
                press: Press::Left,
            }) if self.held => {
                self.held = false;
                Input::Up(p)
            }
            Event::Pointer(Pointer::Moved(p)) if self.held || at.rect.contains(p) => {
                self.inside = true;
                Input::Move(p)
            }
            Event::Pointer(Pointer::Left | Pointer::Moved(_)) if self.inside => {
                self.inside = false;
                l.handle(at, Input::Leave);
                return (false, None);
            }
            Event::Pointer(Pointer::Wheel {
                at: p,
                notches,
                across,
                ..
            }) if at.rect.contains(p) => {
                return (
                    l.wheel(at, (notches * 120.).round() as i32, Wheel::system(), across),
                    None,
                );
            }
            Event::Uncaptured | Event::Focus(false) => {
                self.held = false;
                l.handle(at, Input::Lost);
                return (false, None);
            }
            Event::Beat if self.due(at.clock) => {
                self.repeat = at.clock.now() + car_ui::scroll::HELD_EVERY;
                Input::Held
            }
            Event::Text(_) if focus && l.heading_focus.is_some() => return (true, None),
            Event::Text(c) if focus && !c.is_whitespace() => return (true, l.letter(at, c)),
            Event::Key(k) if focus => {
                if let Some(hit) = l.heading_key(at, k) {
                    return hit;
                }
                if k.down && pending && (k.code == 93 || k.code == 121 && k.held.shift) {
                    return (
                        true,
                        l.context(
                            at,
                            if k.code == 93 {
                                Context::Menu
                            } else {
                                Context::ShiftF10
                            },
                        ),
                    );
                }
                if k.down && matches!(k.code, 33 | 34) {
                    return (
                        true,
                        l.page_with(at, k.code == 34, k.held.control && !k.held.shift),
                    );
                }
                let Some(key) = key_code(k.code) else {
                    return (false, None);
                };
                if k.down && (matches!(k.code, 35..=40) || k.code == 32 && !pending) {
                    return (true, l.modified(at, key, k.held.control, k.held.shift));
                }
                if k.down {
                    Input::KeyDown(key)
                } else {
                    Input::KeyUp(key)
                }
            }
            _ => return (false, None),
        };
        let r = l.handle(at, input);
        (r.taken, r.event)
    }
}
impl Table {
    pub fn input(
        &mut self,
        v: &mut View<'_>,
        event: &Event,
        pending: bool,
        out: &mut Vec<Effect>,
    ) -> (bool, Option<Hit>) {
        let id = v.nodes.id(LIST).unwrap();
        let place = at(v, id);
        let before = self.mouse.held;
        let inside = self.mouse.inside;
        let mut result = (false, None);
        v.tree.change::<List>(id, |l| {
            result = self
                .mouse
                .route(l, place, event, v.nodes.focused == Some(id), pending);
            (result.0
                || inside != self.mouse.inside
                || before != self.mouse.held
                || matches!(event, Event::Uncaptured | Event::Focus(false)))
            .then_some(Change::Look)
        });
        if before != self.mouse.held {
            out.push(Effect::Capture(self.mouse.held))
        }
        if result.0 {
            if matches!(event, Event::Pointer(Pointer::Down { .. })) {
                out.push(Effect::Focus(LIST))
            }
            if !matches!(event, Event::Pointer(Pointer::Moved(_))) || self.mouse.held {
                self.remember(v)
            }
        }
        result
    }
}
