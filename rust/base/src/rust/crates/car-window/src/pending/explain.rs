//! DashboardActions.ShowExplain and Dashboard.GateList.
use crate::{
    actions::{edition, status, usage_check},
    display::{Words, items, number, object, text, yes},
    page::View,
};
use car_machine::json::{Map, Value};
use car_platform::ui::{
    Point, Rect,
    window::{Event, Pointer, Press},
};
use car_ui::{
    access,
    controls::{Input, chip::Chip},
    layout::Measuring,
    scroll::{self, Extents, Scroller, Wheel},
    theme::{Role, Token},
    tree::{Label, Paint, Widget},
};
use std::cell::{Cell, RefCell};
pub(super) const ORDER: [&str; 13] = [
    "consent",
    "engine_compatible",
    "single_owner",
    "submission_safe",
    "identity",
    "known_failure",
    "schedule",
    "chain_budget",
    "attempt_budget",
    "no_progress_budget",
    "thread_available",
    "no_newer_user_work",
    "usage",
];

fn checks() -> impl Iterator<Item = &'static str> {
    ORDER
        .into_iter()
        .filter(|&key| key != "engine_compatible" || car_brand::names::has_compatibility_gate())
}

fn pair<'a>(g: &'a Map, k: &str) -> (&'a str, &'a str) {
    let a = items(g, k);
    let take = |i: usize| match a.get(i) {
        Some(Value::Str(s)) => s.as_str().unwrap_or_default(),
        _ => "",
    };
    (take(0), take(1))
}
fn note(w: &Words<'_>, r: &Map, g: &Map) -> String {
    let would = number(r, "would_send_at");
    if would > 0. {
        return w.field("explain.would_send", "time", w.clock_time(would));
    }
    let mut observed = "";
    for k in checks() {
        let (code, reason) = pair(g, k);
        if code == "PASS" {
            continue;
        }
        if reason == "observe_only" && observed.is_empty() {
            observed = reason;
            continue;
        }
        let why = match (reason, text(r, "hold")) {
            (
                "held",
                Some(
                    h @ ("workspace_changed" | "context_cost" | "after_sleep" | "account_changed"),
                ),
            ) => h,
            _ => reason,
        };
        if car_surface::all_wait::shown_reason(why) {
            return w.s(&format!("why.{why}"));
        }
    }
    if observed.is_empty() {
        String::new()
    } else {
        w.s("why.observe_only")
    }
}
fn under(v: &View<'_>, w: &Words<'_>, r: &Map, g: &Map) -> String {
    let mut parts = vec![note(w, r, g)];
    if text(r, "category") == Some("usage_limit") {
        if let Some(usage) = status(w.data)
            .and_then(|m| object(m, "watcher"))
            .and_then(|m| object(m, "usage"))
        {
            let latest = crate::display::quota::weekly_reset(usage, r);
            if latest > w.data.now {
                parts.push(w.field("usage.weekly_block", "time", w.when(latest)));
                parts.push(w.s("usage.weekly_credit"))
            }
            parts.extend(w.usage_for(usage, Some(r)))
        }
        if let Some(c) = object(r, "usage_check")
            && let Some(line) = usage_check(w, c)
        {
            let who = w.s(if text(c, "source") == Some("rescan") {
                "action.rescan"
            } else {
                "action.retry_now"
            });
            parts.push(format!("{who} · {line}"))
        }
        let mut extra = String::new();
        v.plug.usage_note(&mut extra);
        parts.push(extra);
    }
    if yes(r, "once_words") {
        parts.push(w.s("explain.once_words"))
    }
    parts.retain(|s| !s.is_empty());
    parts.join("\n")
}
#[derive(Default, PartialEq)]
pub(super) struct Checks {
    pub as_of: String,
    pub rows: Vec<(String, String, Token)>,
    pub body: String,
}
impl Checks {
    pub fn read(v: &View<'_>, r: Option<&Map>) -> Self {
        let w = Words {
            locale: v.locale,
            data: v.data,
        };
        let empty = |body| Self {
            body,
            ..Default::default()
        };
        let Some(r) = r else {
            return empty(w.s("explain.none_selected"));
        };
        if edition(r) {
            return empty(text(r, "row_said").unwrap_or_default().into());
        }
        let Some(g) = object(r, "gates") else {
            return empty(w.s("explain.not_checked"));
        };
        let stamp = number(r, "gates_at");
        let as_of = if stamp > 0. {
            w.field("explain.as_of", "time", w.ago(stamp))
        } else {
            String::new()
        };
        let rows = checks()
            .map(|k| {
                let (code, reason) = pair(g, k);
                let (word, tone) = match code {
                    "PASS" => (w.s("gate.result.pass"), Token::Success),
                    "BLOCK" => (w.s("gate.result.block"), Token::Danger),
                    "WAIT" => (
                        match reason {
                            "postponed" if number(r, "not_before") > 0. => w.field(
                                "explain.postponed",
                                "time",
                                w.clock_time(number(r, "not_before")),
                            ),
                            "quiet_hours" if number(r, "next_retry_at") > 0. => w.field(
                                "explain.quiet_hours",
                                "time",
                                w.clock_time(number(r, "next_retry_at")),
                            ),
                            "held" => w.s("explain.held"),
                            "offline" => w.s("explain.offline"),
                            _ => w.s("gate.result.wait"),
                        },
                        Token::Waiting,
                    ),
                    _ => (w.s("gate.result.unknown"), Token::Paused),
                };
                (
                    w.data
                        .lookup(w.locale, &format!("gate.{k}"))
                        .unwrap_or_else(|| k.replace('_', " ")),
                    word,
                    tone,
                )
            })
            .collect();
        Self {
            as_of,
            rows,
            body: under(v, &w, r, g),
        }
    }
}
// A private viewport keeps thirteen checks from increasing the height of both cards.
#[derive(Default)]
pub(super) struct Gates {
    pub title: String,
    pub checks: Checks,
    pub scroll: std::rc::Rc<RefCell<Scroller>>,
    pub track: Cell<Rect>,
    pub held: bool,
}
impl Gates {
    pub fn arrange(
        &self,
        m: Measuring<'_>,
        r: Rect,
        flow: car_ui::layout::Flow,
    ) -> (Rect, f32, Label) {
        let s = m.scale;
        let exact = |d: f32| (d * s).round_ties_even() / s;
        let line = m.measure.font_height(Role::Body.style(m.text)) + exact(12.);
        let label = Label::new(&self.checks.body, Role::Body, Token::Secondary);
        let rows = self.checks.rows.len() as f32 * line;
        let height = |width| {
            rows + if self.checks.body.is_empty() {
                0.
            } else {
                (if rows > 0. { exact(8.) } else { 0. }) + label.height(&m, width)
            }
        };
        let mut width = (r.w - exact(6.)).max(1.);
        let bar = height(width) > r.h;
        let place = |x, y, w, h| flow.place(Rect::new(x, y, w, h), r.w).moved(r.x, r.y);
        self.track.set(if bar {
            width = (width - exact(scroll::GUTTER)).max(1.);
            let margin = exact(scroll::TRACK_MARGIN);
            let track = exact(scroll::TRACK_WIDTH);
            place(
                r.w - track - margin,
                margin,
                track,
                (r.h - 2. * margin).max(0.),
            )
        } else {
            Rect::default()
        });
        self.scroll.borrow_mut().set_extents(
            Extents {
                viewport: (r.h * s).round() as i32,
                extent: m.up(height(width)),
            },
            s,
        );
        (place(0., 0., width, r.h), line, label)
    }
    pub fn input(&mut self, at: car_ui::controls::Where<'_>, m: Measuring<'_>, e: &Event) -> bool {
        let r = at.rect;
        self.arrange(m, r, at.flow);
        let clock = at.clock;
        let mut b = self.scroll.borrow_mut();
        let (p, input) = match *e {
            Event::Pointer(Pointer::Wheel {
                at,
                notches,
                across: false,
                ..
            }) if r.contains(at) => {
                return b.wheel(clock, (notches * 120.).round() as i32, Wheel::system());
            }
            Event::Pointer(Pointer::Down {
                at,
                press: Press::Left,
                ..
            }) if r.contains(at) => (at, Input::Down(at)),
            Event::Pointer(Pointer::Moved(at)) => (at, Input::Move(at)),
            Event::Pointer(Pointer::Up {
                at,
                press: Press::Left,
            }) if self.held => (at, Input::Up(at)),
            Event::Uncaptured | Event::Focus(false) | Event::Pointer(Pointer::Left) => {
                (Point::default(), Input::Lost)
            }
            _ => return false,
        };
        let used = b.input(clock, self.track.get(), false, at.flow, Some(p), input);
        match input {
            Input::Down(_) => self.held = used,
            Input::Up(_) | Input::Lost => self.held = false,
            _ => {}
        }
        used
    }
}
impl Widget for Gates {
    fn name(&self) -> &str {
        &self.title
    }
    fn said(&self) -> access::Said<'_> {
        let mut a = access::Said::new(access::Role::List, &self.title);
        let mut spoken = self
            .checks
            .rows
            .iter()
            .map(|(a, b, _)| format!("{a}: {b}"))
            .collect::<Vec<_>>();
        if !self.checks.body.is_empty() {
            spoken.push(self.checks.body.clone())
        }
        a.help = spoken.join(", ").into();
        a
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        let s = p.painter.scale();
        let m = Measuring {
            measure: p.setter,
            text: p.text,
            scale: s,
        };
        let (inner, h, note) = self.arrange(m, r, p.flow);
        let mut bar = self.scroll.borrow_mut();
        let mut y = r.y - bar.offset(p.clock) as f32 / s;
        let gap = (8. * s).round_ties_even() / s;
        p.painter.clipped(r, |_| {
            for (i, (name, word, tone)) in self.checks.rows.iter().enumerate() {
                if i > 0 {
                    p.painter.fill(
                        Rect::new(inner.x, y, inner.w, s.floor().max(1.) / s),
                        p.skin.colour(Token::Line),
                    )
                }
                let chip = Chip::new(word, *tone);
                let cw = chip.widths(&m).ideal;
                let label = Label::new(name, Role::Body, Token::Ink).one_line();
                let area = |x, width| {
                    p.flow
                        .place(Rect::new(x, 0., width, h), inner.w)
                        .moved(inner.x, y)
                };
                label.paint_cell(
                    p,
                    area(0., (inner.w - cw - gap).max(0.)),
                    p.skin.colour(Token::Ink),
                );
                let cell = area((inner.w - cw).max(0.), cw);
                chip.paint(p, chip.in_cell(&m, cell, p.flow));
                y += h;
            }
            if !self.checks.body.is_empty() {
                if !self.checks.rows.is_empty() {
                    y += gap
                }
                note.paint(p, Rect::new(inner.x, y, inner.w, note.height(&m, inner.w)))
            }
        });
        if !self.track.get().is_empty() {
            bar.draw(p, p.painter.pixels(self.track.get()), p.ground, false)
        }
    }
}

#[test]
fn card_boundary_explain_includes_the_products_gate() {
    assert_eq!(
        checks().any(|key| key == "engine_compatible"),
        !car_brand::names::lacks("compatibility")
            || matches!(car_brand::product_text!(local_card, ""), "yes")
    );
}
