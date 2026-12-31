//! A measured share remaining. A nonzero sliver is at least as wide as the groove is tall.
use crate::{frame::*, model::*};
use car_machine::json::Map;
use car_platform::ui::Rect;
use car_ui::{
    access,
    clock::{Glide, TRANSITION},
    layout::{Edges, Flow, Kind, Measuring, Place, Style, Widths},
    paint::Body,
    theme::{Corner, Recipe, Role, Token},
    tree::{NodeId, Paint, Widget},
};
use car_window::{
    display::{Words, number, object, usage_left},
    page::{Label, View},
};
use std::{cell::RefCell, collections::HashMap};

struct Meter {
    label: String,
    share: Glide<f32>,
    low: bool,
}
fn width(left: f32, inner: f32, h: f32) -> f32 {
    if left <= 0. || inner <= 0. {
        0.
    } else {
        (inner * left.min(100.) / 100.)
            .round_ties_even()
            .max(h)
            .min(inner)
    }
}
impl Widget for Meter {
    fn said(&self) -> access::Said<'_> {
        access::Said::new(access::Role::Progress, &self.label)
    }
    fn widths(&self, _: &Measuring<'_>) -> Widths {
        Widths {
            ideal: 120.,
            least: 120.,
        }
    }
    fn height(&self, _: &Measuring<'_>, _: f32) -> f32 {
        8.
    }
    fn paint(&self, w: &Paint<'_, '_>, r: Rect) {
        let scale = w.painter.scale();
        let px = 1. / scale;
        let track = Rect::new(r.x, r.y, r.w - px, r.h - px);
        let tone = if self.low {
            Token::Warning
        } else {
            Token::Accent
        };
        let skin = w.skin;
        skin.body(
            w.painter,
            track,
            Body {
                corner: Corner::Round,
                fill: skin.colour(Token::Inset),
                edge: skin.colour(if self.low { tone } else { Token::Line }),
                depth: Some(Recipe::Inset),
            },
        );
        let inner = track.w - 2. * px;
        let h = track.h - 2. * px;
        let len = width(self.share.value(w.clock), inner * scale, h * scale) / scale;
        if len <= 0. || h <= 0. {
            return;
        }
        let x = track.x
            + px
            + if w.flow == Flow::RightToLeft {
                inner - len
            } else {
                0.
            };
        skin.fill(
            w.painter,
            Rect::new(x, track.y + px, len, h),
            Corner::Round,
            skin.colour(tone),
        );
    }
}
pub fn span(w: &Words<'_>, seconds: f64) -> String {
    let n = (seconds.ceil() as i64).max(60);
    let m = n % 3600 / 60;
    if n >= 86400 {
        return w.field("time.days", "n", n / 86400);
    }
    if n < 3600 {
        return w.field("time.minutes", "n", m);
    }
    let h = w.field("time.hours", "n", n / 3600);
    if m == 0 {
        h
    } else {
        format!("{h} {}", w.field("time.minutes", "n", m))
    }
}
#[derive(Default)]
pub struct Shares(RefCell<HashMap<String, f32>>);
impl Shares {
    pub fn retain(&self, m: &Map) {
        self.0.borrow_mut().retain(|k, _| {
            maps(m, "profiles")
                .any(|p| k.rsplit_once('/').is_some_and(|(id, _)| id == get(p, "id")))
        });
    }
    pub fn draw(&self, c: &Catalog, v: &mut View<'_>, p: NodeId, m: &Map) {
        for k in ["five_hour", "weekly"] {
            let title = c.w(&format!("accounts.{k}"));
            let key = format!("{}/{k}", get(m, "id"));
            let mut left = -1.;
            let mut low = false;
            let words = if let Some(r) = object(m, k) {
                let used = number(r, "used").max(0.);
                left = (100. - used.min(100.)) as f32;
                low = used >= 90.;
                let percent = c.fill("accounts.percent", "n", usage_left(used));
                let remain = number(r, "resets_at") - v.data.now;
                if remain > 0. {
                    let duration = span(
                        &Words {
                            locale: v.locale,
                            data: v.data,
                        },
                        remain,
                    );
                    c.fill("accounts.meter", "percent", percent)
                        .replace("{time}", &c.embed(duration))
                } else {
                    percent
                }
            } else {
                c.w("accounts.not_read")
            };
            let old = self.0.borrow_mut().insert(key, left).unwrap_or(left);
            let mut share = Glide::at(if left < 0. { left } else { old.max(0.) });
            share.go(v.clock, left, TRANSITION);
            let r = group(
                v,
                p,
                Style::of(Kind::Row {
                    gap: 8.,
                    place: Place::Centre,
                })
                .pad(Edges {
                    start: 26.,
                    top: 1.,
                    bottom: 1.,
                    end: 0.,
                }),
            );
            let label = format!("{title} {words}");
            put(
                v,
                r,
                Style::default(),
                Label::new(title, Role::Body, Token::Secondary),
            );
            put(v, r, Style::default(), Meter { label, share, low });
            put(
                v,
                r,
                Style::default().grow(1),
                Label::new(
                    words,
                    Role::Body,
                    if low {
                        Token::Warning
                    } else {
                        Token::Secondary
                    },
                ),
            );
        }
    }
}
#[test]
fn unavailable_empty_low_and_full_do_not_overdraw() {
    for (share, b) in [(-1., 0.), (0., 0.), (0.01, 5.), (10., 12.), (120., 117.)] {
        assert_eq!(width(share, 117., 5.), b);
    }
    assert_eq!(usage_left(99.7), 1)
}
#[cfg(test)]
#[path = "meter_tests.rs"]
mod tests;
