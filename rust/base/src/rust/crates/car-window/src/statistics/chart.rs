//! OutcomeChart. Only ratios of unchanged rows move. Never interpolate the counts.
use super::rows::Group;
use car_platform::ui::{Colour, Rect};
use car_ui::{
    access::{self, Said},
    clock::{Clock, Glide, TRANSITION},
    layout::Measuring,
    paint::{Body, Skin},
    skeleton,
    theme::{Corner, Recipe, Role, Token},
    tree::{Change, Label, Paint, Widget},
};

#[derive(PartialEq, Debug)]
pub(super) struct Bar {
    pub label: String,
    pub value: i32,
    pub colour: Token,
}
pub(super) struct Chart {
    title: String,
    wait: Group,
    bars: Vec<Bar>,
    spoken: String,
    shares: Vec<Glide<f32>>,
}
impl Chart {
    pub fn new(title: String, wait: Group) -> Self {
        Self {
            title,
            wait,
            bars: vec![],
            spoken: String::new(),
            shares: vec![],
        }
    }
    pub fn write(&mut self, clock: &Clock, bars: Vec<Bar>, empty: String) -> Option<Change> {
        if self.bars == bars && (!bars.is_empty() || self.spoken == empty) {
            return None;
        }
        self.spoken = if bars.is_empty() {
            empty
        } else {
            bars.iter()
                .map(|b| format!("{} {}", b.label, b.value))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let same = bars
            .iter()
            .map(|b| &b.label)
            .eq(self.bars.iter().map(|b| &b.label));
        let ratio = |bar: &Bar| bar.value as f32 / bars[0].value as f32;
        if same {
            for (glide, bar) in self.shares.iter_mut().zip(&bars) {
                glide.go(clock, ratio(bar), TRANSITION)
            }
        } else {
            self.shares = bars.iter().map(|b| Glide::at(ratio(b))).collect()
        }
        self.bars = bars;
        Some(if same { Change::Look } else { Change::Size })
    }
    fn draw(&self, p: &Paint<'_, '_>, r: Rect) {
        let s = p.painter.scale();
        let px = |x: f32| (x * s).round_ties_even() / s;
        let m = Measuring {
            measure: p.setter,
            text: p.text,
            scale: s,
        };
        let label = |t: &str| Label::new(t, Role::Body, Token::Ink).one_line();
        let wide = |t: &str| (label(t).widths(&m).ideal * s).ceil() / s;
        let line = line_height(&m);
        let row = line + px(12.);
        let track = |words: f32| px(10.).max(r.w - words - wide("0000") - px(24.));
        let place = |x, y, w, h| {
            let mut at = p.flow.place(Rect::new(x, y, w, h), r.w);
            at.x += r.x;
            at.y += r.y;
            at
        };
        let wait = self.wait.borrow();
        if !wait.waiting() {
            if self.bars.is_empty() {
                Label::new(&self.spoken, Role::Body, Token::Ink).paint(p, r);
            } else {
                let words = self
                    .bars
                    .iter()
                    .map(|b| wide(&b.label))
                    .fold(0., f32::max)
                    .min((r.w - wide("0000") - px(34.)).max(0.));
                let lengths: Vec<_> = self
                    .shares
                    .iter()
                    .map(|g| px(track(words) * g.value(p.clock)))
                    .collect();
                let face = |i: usize| {
                    place(
                        words + px(12.),
                        i as f32 * row + px(5.),
                        lengths[i].max(px(2.)),
                        line - px(2.),
                    )
                };
                // Stamp the lifts first, then fill all pills over their neighbours' shadows.
                for i in 0..self.bars.len() {
                    p.skin.body(
                        p.painter,
                        face(i),
                        Body {
                            corner: Corner::Round,
                            fill: Colour::default(),
                            edge: Colour::default(),
                            depth: Some(Recipe::Control),
                        },
                    );
                }
                for (i, b) in self.bars.iter().enumerate() {
                    let fill = p.skin.colour(b.colour);
                    p.skin.body(
                        p.painter,
                        face(i),
                        Body {
                            corner: Corner::Round,
                            fill,
                            edge: fill,
                            depth: None,
                        },
                    );
                    let y = i as f32 * row + px(4.);
                    label(&b.label).paint(p, place(0., y, words, row - px(4.)));
                    let value = b.value.to_string();
                    label(&value).paint(
                        p,
                        place(words + px(18.) + lengths[i], y, wide(&value), row - px(4.)),
                    );
                }
            }
        }
        let strength = wait.strength(p.clock);
        if strength > 0. {
            let words = px(84.);
            let h = skeleton::height(line, s);
            for (i, share) in [0.82, 0.46, 0.24].into_iter().enumerate() {
                let top = i as f32 * row + px(4.) + ((line - h) * s / 2.).floor() / s;
                for (x, width) in [
                    (0., words * (0.6 + 0.4 * skeleton::share(i, 0))),
                    (words + px(12.), track(words) * share),
                ] {
                    skeleton::bar(
                        p,
                        place(x, top, px(width), h),
                        wait.window.unwrap_or(r),
                        p.ground,
                        strength,
                    )
                }
            }
        }
    }
}
fn line_height(m: &Measuring<'_>) -> f32 {
    m.measure.font_height(Role::Body.style(m.text))
}
impl Widget for Chart {
    fn name(&self) -> &str {
        &self.title
    }
    fn said(&self) -> Said<'_> {
        let mut said = Said::new(access::Role::Image, self.name());
        said.help = self.spoken.as_str().into();
        said.value = access::Value::Text(self.spoken.as_str().into(), access::Edit::ReadOnly);
        said
    }
    fn ink(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(Token::Ink))
    }
    fn height(&self, m: &Measuring<'_>, _: f32) -> f32 {
        if self.wait.borrow().waiting() {
            return 220.;
        }
        let px = |x: f32| (x * m.scale).round_ties_even() / m.scale;
        (line_height(m) + px(12.)) * self.bars.len().max(1) as f32 + px(4.)
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        p.painter.clipped(r, |_| self.draw(p, r))
    }
}

#[test]
fn only_the_same_rows_glide_and_only_to_new_ratios() {
    use car_ui::clock::Motion;
    let mut chart = Chart::new("test".into(), Group::default());
    let clock = Clock::new(Motion::All);
    let rows = |n, key: &str| {
        vec![
            Bar {
                label: "first".into(),
                value: 10,
                colour: Token::Accent,
            },
            Bar {
                label: key.to_owned(),
                value: n,
                colour: Token::Paused,
            },
        ]
    };
    chart.write(&clock, rows(2, "second"), String::new());
    assert_eq!(chart.shares[1].value(&clock), 0.2);
    assert!(!chart.shares[1].moves(&clock));
    chart.write(&clock, rows(6, "second"), String::new());
    assert!(chart.shares[1].moves(&clock));
    clock.tick(TRANSITION / 2);
    let part = chart.shares[1].value(&clock);
    assert!(part > 0.2 && part < 0.6);
    chart.write(&clock, rows(3, "second"), String::new());
    assert_eq!(chart.shares[1].value(&clock), part);
    chart.write(&clock, rows(5, "third"), String::new());
    assert_eq!(chart.shares[1].value(&clock), 0.5);
    assert!(!chart.shares[1].moves(&clock));
}
