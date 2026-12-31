//! A number in a well with two small buttons, one more and one less (SoftFields.cs `SoftNumber`). It is as wide as its
//! place in the C# window, and its buttons are Windows' own sixteen pixels at every scale.
//!
//! What is written in it is the editor's (W1a), which stands in [`Number::room`]. The arrows, the buttons and the pointer held on them ask for another number; the wheel does not.

use crate::edit::{Editor, Field, Kind as FieldKind, TextField};
use car_brand::checkbox::LAYOUT;
use car_platform::ui::{Outline, Piece, Point, Rect};

use super::{
    Ability, Access, Action, Control, Focus, Input, Key, Keys, Kind, Reply, Touch, Value, Where,
    curve, exact, middle, touch::Hold,
};
use crate::clock::{Clock, Glide, PRESS, TRANSITION};
use crate::layout::{Flow, Measuring, Widths};
use crate::measure::Measure;
use crate::paint::{Body, RING_WIDTH};
use crate::theme::{Corner, Recipe, Role, TextSize, Token, mix};
use crate::tree::{Change, Paint, Widget};

/// What is free before the number and after the buttons.
const BEFORE: f32 = 8.0;
const AFTER: f32 = 4.0;
/// How far in the borderless edit writes.
const INDENT: f32 = 4.0;
/// How wide the buttons are, in device pixels.
const BUTTONS: f32 = 16.0;
/// UpDownBase.PreferredHeight with BorderStyle.None adds three device pixels to Font.Height.
const EDIT_EXTRA: f32 = 3.0;
const ROUND: f32 = 4.0;
/// How wide a wedge is, where there is room for it with this much beside.
const WEDGE: f32 = 7.0;
const BESIDE: f32 = 4.0;

/// Which of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    More,
    Less,
}

/// It is to be this from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Set(pub i64);

/// What it may be, and how far one press goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub least: i64,
    pub most: i64,
    pub step: i64,
}

impl Bounds {
    /// The number one press from `now`, kept inside.
    pub fn stepped(self, now: i64, half: Half) -> i64 {
        let to = match half {
            Half::More => now.saturating_add(self.step),
            Half::Less => now.saturating_sub(self.step),
        };
        self.kept(to)
    }

    pub fn kept(self, value: i64) -> i64 {
        value.min(self.most).max(self.least)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Number {
    name: String,
    now: i64,
    bounds: Bounds,
    editor: Editor,
    touch: Touch,
    /// The half the pointer was on last, whose pill comes and goes.
    half: Half,
    pill: Glide<f32>,
    /// The line inside the edge while the keyboard is in it.
    line: Glide<f32>,
}

fn preferred_height(measure: &dyn Measure, text: TextSize, scale: f32) -> f32 {
    measure.font_height(Role::Body.style(text)) + EDIT_EXTRA / scale
}

fn buttons(rect: Rect, flow: Flow, tall: f32, scale: f32) -> Rect {
    let wide = BUTTONS / scale;
    let place = Rect::new(rect.w - exact(AFTER, scale) - wide, 0.0, wide, tall);
    flow.place(place, rect.w)
        .moved(rect.x, rect.y + middle(rect.h, tall, scale).max(0.0))
}

impl Number {
    pub fn new(name: impl Into<String>, now: i64, bounds: Bounds) -> Number {
        let now = bounds.kept(now);
        let name = name.into();
        let mut editor = Editor::new(Field::new(FieldKind::Number, name.clone()));
        editor.load(&now.to_string());
        Number {
            name,
            editor,
            now,
            bounds,
            touch: Touch::new(Keys::None),
            half: Half::More,
            pill: Glide::at(0.0),
            line: Glide::at(0.0),
        }
    }

    /// Settings validate typed values at Save. Only the arrows apply the limits.
    pub fn validate_on_save(mut self, digit: fn(char) -> Option<u32>) -> Self {
        self.editor.decimal = Some(digit);
        self
    }

    pub fn editor(&mut self) -> &mut Editor {
        &mut self.editor
    }
    fn draft(&self) -> i64 {
        self.editor
            .number(self.now, self.bounds.least, self.bounds.most)
    }
    pub fn now(&self) -> i64 {
        self.now
    }

    /// Shows `now`, kept inside its bounds.
    pub fn set(&mut self, now: i64) -> Option<Change> {
        let now = self.bounds.kept(now);
        if now == self.now && self.editor.value() == now.to_string() {
            return None;
        }
        self.now = now;
        self.editor.load(&now.to_string());
        Some(Change::Look)
    }

    /// The number another program asks for: a value, or the words of one.
    pub fn asked(act: &crate::access::Act) -> Option<i64> {
        match act {
            crate::access::Act::Set(to) if to.is_finite() => Some(to.round() as i64),
            crate::access::Act::Write(words) => words.trim().parse().ok(),
            _ => None,
        }
    }

    /// Other bounds: a ceiling an organisation sets. The number is kept inside them.
    pub fn set_bounds(&mut self, bounds: Bounds) -> Option<Change> {
        self.bounds = bounds;
        self.set(self.now)
    }

    /// Where the number is written.
    pub fn room(rect: Rect, flow: Flow, scale: f32) -> Rect {
        let before = exact(BEFORE, scale);
        let after = exact(AFTER, scale) + BUTTONS / scale;
        // GiveTextRoom sends EC_LEFTMARGIN, even on a mirrored spin.
        let inset = exact(INDENT, scale);
        let mut room = flow.place(
            Rect::new(before, 0.0, (rect.w - before - after).max(0.0), rect.h),
            rect.w,
        );
        room.w = (room.w - inset).max(0.);
        room.moved(rect.x + inset, rect.y)
    }

    // SoftNumber.OnLayout centres the spin (including its three extra
    // pixels). Its edit starts one device pixel below the spin's top.
    fn edit_room(rect: Rect, flow: Flow, scale: f32, tall: f32) -> Rect {
        let mut room = Self::room(rect, flow, scale);
        room.y += middle(rect.h, tall, scale).max(0.) + 1. / scale;
        room.h = tall - EDIT_EXTRA / scale;
        room
    }

    /// Which half `at` is on. The buttons are as tall as the well here for the pointer: what is above the upper wedge is
    /// still its half.
    fn half_at(at: &Where<'_>, point: Point) -> Option<Half> {
        let strip = buttons(at.rect, at.flow, at.rect.h, at.scale);
        strip.contains(point).then(|| {
            if point.y < strip.y + strip.h / 2.0 {
                Half::More
            } else {
                Half::Less
            }
        })
    }

    fn step(&self, half: Half) -> Option<Set> {
        let to = self.bounds.stepped(self.draft(), half);
        (to != self.now || self.editor.value() != to.to_string()).then_some(Set(to))
    }
}

#[test]
fn the_spin_centres_the_native_height_and_keeps_the_edit_margin_on_the_left() {
    let scale = 1.5;
    let px = |v: f32| (v * scale).round() as i32;
    for flow in [Flow::LeftToRight, Flow::RightToLeft] {
        let r = Rect::new(0., 327. / scale, 132. / scale, 52. / scale);
        let e = Number::edit_room(r, flow, scale, 28. / scale);
        assert_eq!((px(e.y), px(e.h)), (340, 25));
        assert_eq!(px(e.w), 92);
        assert_eq!(px(e.x), if flow == Flow::RightToLeft { 28 } else { 18 });
    }
}

impl Widget for Number {
    fn said(&self) -> crate::access::Said<'_> {
        let mut said = self.editor.said();
        said.role = crate::access::Role::Number;
        if !self.touch.is_ready() {
            said.ready = crate::access::Ready::No;
        }
        said
    }
    fn name(&self) -> &str {
        &self.name
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let width = exact(LAYOUT.at("number_width").f() as f32, with.scale);
        Widths {
            least: width,
            ideal: width,
        }
    }

    fn height(&self, with: &Measuring<'_>, _width: f32) -> f32 {
        let spin = preferred_height(with.measure, with.text, with.scale);
        let field = exact(LAYOUT.at("field_height").f() as f32, with.scale);
        field.max(spin + exact(ROUND, with.scale))
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let (painter, skin, clock) = (with.painter, with.skin, with.clock);
        let scale = painter.scale();
        let looks = self.touch.looks(clock);
        let corner = Corner::Control;
        skin.body(
            painter,
            rect,
            Body {
                corner,
                fill: skin.colour(Token::Inset),
                edge: skin.colour(Token::Line),
                depth: Some(Recipe::Inset),
            },
        );
        let line = f64::from(self.line.value(clock));
        let focus = skin.colour(Token::Focus).at(line);
        skin.edge(painter, rect, corner, focus, RING_WIDTH);

        let muted = skin.colour(Token::Muted);
        let ink = mix(muted, skin.colour(Token::Ink), looks.live);
        let tall = preferred_height(with.setter, with.text, scale);
        let room = Self::edit_room(rect, with.flow, scale, tall);
        if let Err(err) = self.editor.inside(with, room, ink) {
            with.setter.fail(err);
        }

        let strip = buttons(rect, with.flow, tall, scale);
        let upper = (strip.h * scale).round().div_euclid(2.0) / scale;
        let shown = f64::from(self.pill.value(clock));
        if shown > 0.0 && !skin.theme().is_contrast() {
            let (top, tall) = match self.half {
                Half::More => (0.0, upper),
                Half::Less => (upper, strip.h - upper),
            };
            let held = self.touch.press().hold() == Hold::Pointer;
            let fill = skin.colour(if held { Token::Raised } else { Token::Surface });
            let pill = Rect::new(strip.x, strip.y + top, strip.w, tall);
            // Half as round as a small corner.
            let round = skin.theme().radius(Corner::Small, tall) / 2.0;
            let outline = crate::paint::shape::outline(pill, round, skin.theme().smoothing());
            if let Some(shape) = curve(with, &outline) {
                painter.fill_shape(&shape, fill.at(shown));
            }
        }
        let colour = mix(muted, skin.colour(Token::Inset), 0.5 * (1.0 - looks.live));
        let wide = WEDGE.min(strip.w - BESIDE).max(2.0 / scale);
        let across = strip.x + strip.w / 2.0;
        let half = strip.h / 2.0;
        for (middle, up) in [
            (strip.y + half / 2.0 + 1.0, true),
            (strip.y + half * 1.5 - 1.0, false),
        ] {
            let tip = if up { -wide / 4.0 } else { wide / 4.0 };
            let outline = Outline {
                start: Point::new(across - wide / 2.0, middle - tip),
                pieces: vec![
                    Piece::Line(Point::new(across + wide / 2.0, middle - tip)),
                    Piece::Line(Point::new(across, middle + tip)),
                ],
                closed: true,
            };
            if let Some(wedge) = curve(with, &outline) {
                painter.fill_shape(&wedge, colour);
            }
        }
    }
}

impl Control for Number {
    type Event = Set;

    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Set> {
        let ready = self.touch.is_ready();
        let held = self.touch.press().hold() == Hold::Pointer;
        let point = match input {
            Input::Move(point) | Input::Down(point) | Input::Up(point) => Some(point),
            _ => None,
        };
        let half = point.and_then(|point| Number::half_at(&at, point));
        // A press in the words is the editor's, which the pointer brings the keyboard to.
        let mut change = None;
        let mut taken = false;
        if half.is_some() || held || !matches!(input, Input::Down(_)) {
            let (felt, look) = self.touch.feel(at, input);
            (taken, change) = (felt.taken, look);
        }
        let mut event = None;
        match input {
            Input::Focus(_) if ready => self.editor.focus(at.clock, true),
            Input::Blur | Input::KeyDown(Key::Enter) if ready => {
                if input == Input::Blur {
                    self.editor.focus(at.clock, false);
                }
                let n = self.draft();
                if self.editor.value() != self.now.to_string()
                    && (self.editor.decimal.is_none()
                        || self.editor.value().parse::<i64>() == Ok(n))
                {
                    self.editor.load(&n.to_string());
                    change = Some(Change::Look);
                    event = (n != self.now).then_some(Set(n));
                }
            }
            _ => {}
        }
        match input {
            Input::Down(_) if ready => event = half.and_then(|half| self.step(half)),
            Input::Held if ready && held && self.pill.target() > 0.0 => {
                event = self.step(self.half)
            }
            Input::KeyDown(Key::Up) if ready => {
                (taken, event) = (true, self.step(Half::More));
            }
            Input::KeyDown(Key::Down) if ready => {
                (taken, event) = (true, self.step(Half::Less));
            }
            _ => {}
        }
        let before = (self.half, self.pill.target(), self.line.target());
        if point.is_some() || matches!(input, Input::Leave) {
            let over = half.filter(|_| ready);
            if let Some(half) = over {
                self.half = half;
            }
            let pill = if over.is_some() { 1.0 } else { 0.0 };
            self.pill.go(at.clock, pill, PRESS);
        }
        let line = if self.touch.press().focus() == Focus::Away {
            0.0
        } else {
            1.0
        };
        self.line.go(at.clock, line, TRANSITION);
        if before != (self.half, self.pill.target(), self.line.target()) {
            change = Some(Change::Look);
        }
        Reply {
            taken,
            event,
            change,
        }
    }

    fn access(&self) -> Access<'_> {
        Access {
            value: Value::Number {
                now: self.now,
                least: self.bounds.least,
                most: self.bounds.most,
            },
            ..Access::pressed(Kind::Spinner, &self.name, Action::Set, &self.touch)
        }
    }

    fn touch(&self) -> &Touch {
        &self.touch
    }

    fn hand(&self) -> bool {
        false
    }

    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        self.touch.set_ability(clock, ability)
    }
}
