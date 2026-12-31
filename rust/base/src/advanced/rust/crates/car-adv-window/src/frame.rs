//! ShareAdvanced, the two independently moving surfaces and fixed command row.
use crate::{model::*, page::Features};
use car_machine::json::{Map, Value};
use car_platform::ui::window::{Event, Pointer, Press};
use car_ui::{
    access::Act,
    controls::{By, Control, Focus, Input, Key as ButtonKey, Where, button::Weight, chip::Chip},
    layout::{Edges, Kind, Place, Style},
    list::{Column, Event as Hit, List, providers::Part},
    scroll::Wheel,
    theme::{Role, Token},
    tree::{Change, NodeId as Id, Widget},
};
use car_window::{
    display::{object, text},
    header::Card,
    page::{Effect, Key, Label, View},
};
// The host lays out the measured command row and gives the rest to a
// leaf slot. Like the shell's own slots, its children get exactly that
// rectangle. Their natural heights must never push the commands off screen.
pub fn fit(
    tree: &mut car_ui::tree::Tree,
    nodes: &car_window::page::Nodes,
    room: car_ui::tree::Room,
    m: car_ui::layout::Measuring<'_>,
) {
    let Some(split) = nodes.id("advanced.split") else {
        return;
    };
    let Some(holder) = tree.holder(split) else {
        return;
    };
    let mut at = tree.pixels(holder);
    if at.h <= 0 || at.w <= 0 || tree.pixels(split) == at {
        return;
    }
    if room.flow == car_ui::layout::Flow::RightToLeft {
        at.x = room.width - at.x - at.w
    }
    tree.arrange_slots(room, m, &[(split, at)]);
}
// The native list card casts onto its own side of the split. The
// independently painted detail viewport covers the rest of that lift.
struct Rail;
impl Widget for Rail {
    fn overhang(&self) -> f32 {
        Card.overhang()
    }
    fn ground(&self, skin: &car_ui::paint::Skin) -> Option<car_platform::ui::Colour> {
        Card.ground(skin)
    }
    fn paint_lift(&self, p: &car_ui::tree::Paint<'_, '_>, at: car_platform::ui::Rect) {
        let reach = self.overhang();
        let mut side = at.grown(reach);
        side.w -= reach;
        if p.flow == car_ui::layout::Flow::RightToLeft {
            side.x = at.x;
        }
        p.painter.clipped(side, |_| Card.paint_lift(p, at));
    }
    fn paint(&self, p: &car_ui::tree::Paint<'_, '_>, at: car_platform::ui::Rect) {
        Card.paint(p, at);
    }
}
pub const LIST: Key = "advanced.list";
pub(crate) mod order;
const COMMANDS: [Key; 4] = ["turn_on", "watch", "turn_off", "all_off"];
pub fn column(gap: f32) -> Style {
    Style::of(Kind::Column {
        gap,
        place: Place::Fill,
    })
}
pub fn wrap() -> Style {
    Style::of(Kind::Wrap {
        gap: 9.,
        line_gap: 6.,
    })
}
pub fn group(v: &mut View<'_>, p: Id, s: Style) -> Id {
    v.tree.add(p, s, None).unwrap()
}
pub fn put(v: &mut View<'_>, p: Id, s: Style, w: impl Widget) -> Id {
    v.tree.add(p, s, Some(Box::new(w))).unwrap()
}
pub fn card(v: &mut View<'_>, p: Id, title: String) -> Id {
    let id = put(v, p, column(0.).pad(Edges::of(16., 18.)), Card);
    put(
        v,
        id,
        Style::default(),
        Label::new(title, Role::Title, Token::Ink),
    );
    group(v, id, Style::default().least(0., 10.));
    id
}
pub fn line(v: &mut View<'_>, p: Id, s: String, token: Token) {
    prose(v, p, s, token, 2., 8.);
}
pub fn prose(v: &mut View<'_>, p: Id, s: String, token: Token, top: f32, bottom: f32) {
    if s.is_empty() {
        return;
    }
    let b = group(
        v,
        p,
        column(0.)
            .pad(Edges {
                top,
                bottom,
                ..Edges::default()
            })
            .widest(600.),
    );
    put(v, b, Style::default(), crate::wrap::Prose::new(s, token));
}
pub fn caption(v: &mut View<'_>, p: Id, s: String) {
    section(v, p, s, 10.);
}
fn logs(v: &mut View<'_>, head: Id, of: &str) {
    let row = group(
        v,
        head,
        wrap().pad(Edges {
            top: 8.,
            bottom: 4.,
            ..Default::default()
        }),
    );
    let id = v.button(row, "feature.logs", &v.word("logs.view"), Weight::Plain);
    v.describe(id, of);
}
fn section(v: &mut View<'_>, p: Id, s: String, top: f32) {
    let b = group(
        v,
        p,
        column(0.).pad(Edges {
            top,
            bottom: 4.,
            ..Edges::default()
        }),
    );
    put(
        v,
        b,
        Style::default(),
        Label::new(s, Role::Heading, Token::Ink),
    );
}
pub fn fact(v: &mut View<'_>, p: Id, key: String, value: String) {
    let row = group(
        v,
        p,
        Style::of(Kind::Row {
            gap: 18.,
            place: Place::Centre,
        })
        .pad(Edges::of(3., 0.)),
    );
    put(
        v,
        row,
        Style::default(),
        Label::new(key, Role::Body, Token::Secondary),
    );
    put(
        v,
        row,
        Style::default().grow(1),
        Label::new(value, Role::Body, Token::Ink),
    );
}
pub(crate) fn at<'a>(v: &View<'a>, id: Id) -> Where<'a> {
    Where {
        clock: v.clock,
        flow: v.room.flow,
        scale: v.room.scale,
        rect: v.tree.rect(id),
    }
}
impl Features {
    fn list(&self, v: &mut View<'_>, p: Id) {
        let c = &self.c;
        let m = v.measure;
        let rows = self.feature_rows();
        let width = |s: &str| {
            Label::new(s, Role::Body, Token::Ink)
                .one_line()
                .widths(&m)
                .ideal
                + 14.
        };
        let mut needed = 16.;
        let cols = [("col_feature", 220), ("col_state", 120)]
            .into_iter()
            .enumerate()
            .map(|(i, (key, weight))| {
                let title = c.w(key);
                let min = width(&title).max(48.);
                let widest = rows
                    .iter()
                    .map(|row| {
                        if i == 1 {
                            Chip::new(&row.cells[i], Token::Ink).widths(&m).ideal + 14.
                        } else {
                            width(&row.cells[i])
                        }
                    })
                    .fold(0., f32::max);
                needed += min.max(widest);
                Column::new(&title, weight, min, widest)
            })
            .collect();
        // ShareAdvanced counts the full split, including the detail gutter.
        let split = v.room.width - (16. * m.scale).round_ties_even() as i32;
        let rail = needed.max((split * 3 / 8) as f32 / m.scale).min(360.);
        let mut list = List::new(
            c.w("nav"),
            cols,
            List::header_height(&m),
            m.measure.font_height(Role::Body.style(m.text)),
        );
        self.headings(&mut list);
        list.locale = v.locale.into();
        list.sortable = true;
        list.left_chips = true;
        list.reveal_on_click = false;
        let rail_box = group(
            v,
            p,
            column(0.)
                .pad(Edges {
                    top: 6.,
                    ..Default::default()
                })
                .least(rail, 0.)
                .widest(rail),
        );
        let box_id = put(v, rail_box, column(0.).pad(Edges::all(8.)).grow(1), Rail);
        let id = put(v, box_id, Style::default().grow(1), list);
        v.nodes.name(LIST, id);
        v.nodes.stops.push(id);
        let place = at(v, id);
        v.tree.change::<List>(id, |l| {
            l.replace(place, rows);
            if c.row().is_some() {
                l.perform(place, Some(&Part::Row(c.open.clone())), Act::Choose);
            }
            Some(Change::Size)
        });
    }
    pub fn build_frame(&self, v: &mut View<'_>) {
        self.c.targets.borrow_mut().clear();
        let c = &self.c;
        v.tree.set_style(v.host, column(0.));
        let viewport = group(v, v.host, Style::default().grow(1));
        let detail = group(
            v,
            viewport,
            Style::of(Kind::Row {
                gap: 0.,
                place: Place::Fill,
            }),
        );
        v.nodes.name("advanced.split", detail);
        self.list(v, detail);
        let scroll = group(
            v,
            detail,
            Style::of(Kind::Page)
                .pad(Edges {
                    start: 16.,
                    top: 6.,
                    end: 17.,
                    bottom: 17.,
                })
                .grow(1),
        );
        v.nodes.name("advanced.scroll", scroll);
        v.nodes.scroll = Some(scroll);
        let stack = group(v, scroll, column(14.));
        if let Some(m) = c.row() {
            self.cards(v, stack, m)
        } else {
            let head = card(v, stack, c.w("nav"));
            line(
                v,
                head,
                if c.words.is_empty() {
                    v.word("status.loading")
                } else if c.list.is_empty() {
                    c.w("unavailable")
                } else {
                    c.w("choose")
                },
                Token::Secondary,
            );
        }
        let bar = group(
            v,
            v.host,
            wrap().pad(Edges {
                top: 12.,
                ..Edges::default()
            }),
        );
        if !c.words.is_empty() {
            for k in COMMANDS {
                v.button(bar, k, &c.w(k), Weight::Plain);
            }
        }
        if !self.note.is_empty() {
            put(
                v,
                bar,
                Style::default(),
                Label::new(&self.note, Role::Body, Token::Secondary),
            );
        }
        put(v, v.host, Style::default(), self.fields.layer.clone());
        // Whose each control is: the capability the column is of, and the row its key was bound to.
        v.tree.belongs(scroll, &c.open);
        for &(key, id) in &v.nodes.named {
            // The address remote control listens on is what that field says, not whose it is.
            if let Some(whose) = c.target(key).filter(|_| key != "api.host") {
                v.tree.belongs(id, whose)
            }
        }
    }
    pub fn update_frame(&mut self, v: &mut View<'_>) {
        fit(v.tree, v.nodes, v.room, v.measure);
        // Commands with a live predicate are updated below. Other buttons
        // that were disabled when built stay out of the tab order.
        for i in 0..v.nodes.buttons.len() {
            let id = v.nodes.buttons[i];
            let Some(k) = v.nodes.key(id).filter(|_| v.nodes.stops.contains(&id)) else {
                continue;
            };
            if crate::keep_on::free(k) {
                v.free(id, true)
            } else if !COMMANDS.contains(&k)
                && !matches!(k, "report.send" | "fleet.save" | "accounts.read")
            {
                v.enable(id, true);
            }
        }
        if let Some(id) = v.nodes.id("report.send") {
            v.enable(id, self.send_ready())
        }
        if let Some(id) = v.nodes.id("fleet.save")
            && let Some(m) = self.c.cards.get("advanced-fleet")
        {
            v.enable(id, self.fleet_ready(m));
        }
        self.c.read_button(v);
        for k in COMMANDS {
            if let Some(id) = v.nodes.id(k) {
                v.enable(id, self.c.allowed(k));
            }
        }
        let Some(id) = v.nodes.id(LIST) else { return };
        let place = at(v, id);
        let focus = v.nodes.focused == Some(id);
        if place.rect.h > 0. && self.reveal {
            self.reveal = false;
            v.tree.change::<List>(id, |l| {
                self.restore_top(l, place);
                Some(Change::Look)
            });
            if let Some(scroll) = v.nodes.scroll {
                // Book restores before our inner viewport has its extents.
                let y = if let Some(y) = self.courier_top(v, scroll) {
                    y
                } else if self.scroll_top {
                    0
                } else {
                    (self.last_y * v.room.scale).round_ties_even() as i32
                };
                v.tree.scroll(scroll, |p| p.jump(y));
                self.scroll_top = false;
            }
        }
        if place.rect.h > 0.
            && let Some(scroller) = v.nodes.scroll.and_then(|s| v.tree.page(s))
        {
            self.last_y = scroller.target() as f32 / v.room.scale;
        }
        v.tree.change::<List>(id, |l| {
            if (l.touch().press().focus() != Focus::Away) == focus {
                return None;
            }
            l.handle(
                place,
                if focus {
                    Input::Focus(By::Keyboard)
                } else {
                    Input::Blur
                },
            )
            .change
        });
    }
    /// AdvancedCourier.cs LandOnCourier: where the column is scrolled to for the courier's card, as it stands now. With push
    /// notices off there is no card, and the column stays at its top, where Turn on is.
    fn courier_top(&mut self, v: &View<'_>, scroll: Id) -> Option<i32> {
        if self.landing != crate::page::Landing::Now {
            return None;
        }
        self.landing = Default::default();
        let card = v.nodes.id("courier.card")?;
        let stack = std::iter::successors(Some(card), |id| v.tree.holder(*id))
            .find(|id| v.tree.holder(*id) == Some(scroll))?;
        Some(v.tree.pixels(card).y - v.tree.pixels(stack).y)
    }
    fn cards(&self, v: &mut View<'_>, p: Id, m: &Map) {
        let c = &self.c;
        let id = c.open.as_str();
        let head = card(v, p, c.name(id));
        fact(v, head, c.w("col_state"), c.state(m));
        c.anchor(v, head, m);
        if matches!(get(m, "stored"), "" | "off")
            && matches!(get(m, "by"), "tripwire" | "engine_change")
        {
            let why = c.w(&format!("tripped.{}", get(m, "reason")));
            prose(
                v,
                head,
                if why.is_empty() { c.w("tripped") } else { why },
                Token::Accent,
                8.,
                0.,
            );
        }
        c.keep(v, head, m);
        if let Some(key) = c.policy() {
            prose(v, head, c.w(key), Token::Accent, 8., 0.);
        }
        if let Some(s) = c.statement() {
            let check = c.check(s);
            let tried_top = if check.is_empty() { 8. } else { 0. };
            prose(v, head, check, Token::Ink, 8., 4.);
            prose(v, head, c.tried(s, v.data), Token::Ink, tried_top, 4.);
            if let Some(w) = object(s, "warnings")
                && maps(w, "items").next().is_some()
            {
                caption(v, head, text(w, "title").unwrap_or("Warnings").into());
                for row in maps(w, "items") {
                    prose(
                        v,
                        head,
                        text(row, "text")
                            .unwrap_or_else(|| get(row, "warning"))
                            .into(),
                        Token::Ink,
                        2.,
                        4.,
                    );
                }
                line(v, head, get(w, "note").into(), Token::Secondary);
            }
            if c.log_query().is_some() {
                logs(v, head, &c.name(id));
            }
            let about = card(v, p, c.w("about"));
            for (i, f) in maps(s, "fields")
                .filter(|f| !get(f, "text").is_empty())
                .enumerate()
            {
                section(
                    v,
                    about,
                    get(f, "title").into(),
                    if i == 0 { 0. } else { 10. },
                );
                line(v, about, get(f, "text").into(), Token::Ink);
            }
            if crate::scenes::scenes(
                c,
                &car_window::display::Words {
                    locale: v.locale,
                    data: v.data,
                },
            )
            .is_some()
            {
                crate::keep_on::button(v, about, "examples", &c.w("example.button"), true);
            }
            let names = c.names(&ids(m, "requires"));
            if !names.is_empty() {
                line(
                    v,
                    about,
                    c.fill("requires", "names", names),
                    Token::Secondary,
                );
            }
        } else if c.unread.contains(id) {
            if c.log_query().is_some() {
                logs(v, head, &c.name(id));
            }
            let about = card(v, p, c.w("about"));
            line(v, about, c.w("statement_unavailable"), Token::Secondary);
        }
        self.report_card(v, p, m);
        let limits = card(v, p, c.w("limits"));
        let special = match id {
            "compat_report" => Some(c.w("action_limits")),
            "long_reset_message" => Some(c.fill("long_limits", "n", 2000)),
            "window_anchor" => Some(c.w("anchor_limits")),
            "usage_pause" => Some(c.w("pause_limits")),
            _ => None,
        };
        if let Some(s) = special {
            line(v, limits, s, Token::Secondary)
        } else if get(m, "kind") != "action" {
            for k in ["per_day", "per_conversation"] {
                let value = object(m, "ceilings")
                    .filter(|o| matches!(o.get(k), Some(Value::Int(_) | Value::Float(_))))
                    .map_or_else(|| "-".into(), |o| int(o, k).to_string());
                fact(v, limits, c.w(k), value);
            }
            if m.get("sends") == Some(&Value::Bool(false))
                && !matches!(id, "usage_wrap_up" | "keep_going" | "empty_response")
            {
                line(v, limits, c.w("nominal"), Token::Secondary);
            }
        }
        self.limits(v, limits);
        c.waiting(v, p, m);
        c.runs_card(v, p, m);
        if id == "codex_chat" && get(m, "state") == "armed" {
            let panel = card(v, p, c.w("chat.title"));
            crate::keep_on::button(v, panel, "chat.open", &c.w("chat.open"), true)
        }
        self.special_cards(v, p, m);
        self.courier_card(v, p);
        self.analytics_card(v, p);
        c.account(v, p);
        self.power_card(v, p, m);
        self.saved_accounts(v, p, m);
        self.fleet_card(v, p, m);
        self.remote_card(v, p, m);
        self.options(v, p);
        self.rules(v, p, m);
        c.watch_card(v, p, m);
    }
    pub fn list_access(
        &mut self,
        act: Act,
        part: Option<Part>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) {
        let Some(id) = v.nodes.id(LIST) else { return };
        let pos = at(v, id);
        let scrolling = matches!(act, Act::ScrollBy(_) | Act::ScrollTo(_));
        let mut selected = None;
        v.tree.change::<List>(id, |l| {
            if act == Act::Focus {
                if let Some(Part::Heading(i)) = &part {
                    l.focus_heading(pos, *i);
                } else {
                    l.heading_focus = None;
                }
            }
            let choose =
                matches!(act, Act::Choose | Act::Press) && !matches!(part, Some(Part::Heading(_)));
            if let Some(Hit::Heading(i)) =
                l.perform(pos, part.as_ref(), if choose { Act::Choose } else { act })
            {
                self.sort(l, pos, i);
            } else if choose {
                selected = l.selected().map(|r| r.key.clone())
            }
            Some(Change::Look)
        });
        if let Some(id) = selected
            && self.c.rows().any(|m| get(m, "id") == id)
        {
            self.open(id, out)
        }
        if let Some(l) = v.tree.get::<List>(id) {
            self.remember_top(l, scrolling);
        }
    }
    pub fn list_input(
        &mut self,
        e: &Event,
        _key: Option<Key>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) -> bool {
        let Some(id) = v.nodes.id(LIST) else {
            return false;
        };
        let pos = at(v, id);
        let focus = v.nodes.focused == Some(id);
        let mut chosen = None;
        let mut used = true;
        v.tree.change::<List>(id, |l| {
            match *e {
                Event::Pointer(Pointer::Down {
                    at,
                    press: Press::Left,
                    ..
                }) if pos.rect.contains(at) => {
                    l.heading_focus = None;
                    self.held = true;
                    out.push(Effect::Focus(LIST));
                    out.push(Effect::Capture(true));
                    l.handle(pos, Input::Down(at));
                }
                Event::Pointer(Pointer::Moved(at)) if self.held || pos.rect.contains(at) => {
                    l.handle(pos, Input::Move(at));
                }
                Event::Pointer(Pointer::Up {
                    at,
                    press: Press::Left,
                }) if self.held => {
                    self.held = false;
                    out.push(Effect::Capture(false));
                    if let Some(Hit::Heading(i)) = l.handle(pos, Input::Up(at)).event {
                        self.sort(l, pos, i);
                    }
                }
                Event::Pointer(Pointer::Wheel {
                    at,
                    notches,
                    across,
                    ..
                }) if pos.rect.contains(at) => {
                    used = l.wheel(
                        pos,
                        (120. * notches).round() as i32,
                        Wheel::Lines(3),
                        across,
                    );
                }
                Event::Focus(false) | Event::Uncaptured if self.held => {
                    self.held = false;
                    l.handle(pos, Input::Lost);
                    used = false;
                }
                Event::Key(k)
                    if focus
                        && k.down
                        && !k.held.control
                        && (l.heading_focus.is_some() || k.code == 9 && k.held.shift) =>
                {
                    used = self.heading_key(l, pos, k);
                    return used.then_some(Change::Look);
                }
                Event::Text(_) if focus && l.heading_focus.is_some() => return None,
                Event::Text(ch) if focus && !ch.is_whitespace() => {
                    l.letter(pos, ch);
                }
                Event::Key(k) if focus && k.down && matches!(k.code, 32..=40) => {
                    if k.code == 33 || k.code == 34 {
                        l.page_with(pos, k.code == 34, k.held.control);
                    } else {
                        use ButtonKey::*;
                        let key = match k.code {
                            32 => Space,
                            35 => End,
                            36 => Home,
                            37 => Left,
                            38 => Up,
                            39 => Right,
                            _ => Down,
                        };
                        l.modified(pos, key, k.held.control, k.held.shift);
                    }
                }
                _ => {
                    used = false;
                    return None;
                }
            }
            chosen = l.selected().map(|r| r.key.clone());
            Some(Change::Look)
        });
        if let Some(s) = chosen {
            self.open(s, out)
        }
        if used
            && let Some(l) = v.tree.get::<List>(id)
            && (self.list_top != Some(l.first_row())
                || !matches!(e, Event::Pointer(Pointer::Moved(_))))
        {
            let scrolling = matches!(e, Event::Pointer(Pointer::Wheel { .. } | Pointer::Moved(_)));
            self.remember_top(l, scrolling);
        }
        used
    }
}
