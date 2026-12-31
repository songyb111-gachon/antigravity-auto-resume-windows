//! A switch (SoftFields.cs `SoftCheck`, SoftTheme.cs `Soft.SwitchLive`): something that runs, on or off. A knob in a
//! well, which fills with the accent as the knob goes over.

use car_platform::ui::{Colour, Point, Rect};

use super::toggle::{Glyph, Toggle, Turned, from_start, size};
use super::{
    Ability, Access, Action, Control, Input, Kind, RING, Reply, Touch, Value, Where, curve, ring,
};
use crate::clock::Clock;
use crate::layout::{Measuring, Widths};
use crate::paint::{Body, shape};
use crate::theme::{Corner, Recipe, Theme, Token, mix};
use crate::tree::{Change, Paint, Widget};

/// How much wider than round the knob is while it is held down: toward the way it would go.
const HELD: f32 = 0.25;
/// How far one that is off has faded into what it stands on.
const FADED: f64 = 0.5;
const GAP: f32 = 9.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Switch(Toggle);

/// The colours at one end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    pub fill: Colour,
    pub edge: Colour,
    pub knob: Colour,
}

impl Side {
    fn mixed(self, other: Side, amount: f64) -> Side {
        Side {
            fill: mix(self.fill, other.fill, amount),
            edge: mix(self.edge, other.edge, amount),
            knob: mix(self.knob, other.knob, amount),
        }
    }
}

/// How it is drawn turned off and turned on, standing on `ground`, with the pointer `hot` on it and `live` usable. In
/// high contrast nothing is mixed: only its words say that it is off.
pub fn sides(theme: &Theme, ground: Colour, hot: f64, live: f64) -> [Side; 2] {
    let of = |fill, edge, knob| Side {
        fill: theme.colour(fill),
        edge: theme.colour(edge),
        knob: theme.colour(knob),
    };
    let on = of(Token::Accent, Token::Accent, Token::OnAccent);
    if theme.is_contrast() {
        return [of(Token::Inset, Token::Line, Token::Ink), on];
    }
    let off = of(Token::Inset, Token::Line, Token::Muted);
    let warm_off = of(Token::Surface, Token::Line, Token::Muted);
    let warm_on = of(Token::AccentHover, Token::AccentHover, Token::OnAccent);
    let gone = Side {
        fill: ground,
        edge: ground,
        knob: ground,
    };
    let end = |side: Side, warm| side.mixed(warm, hot).mixed(gone, FADED * (1.0 - live));
    [end(off, warm_off), end(on, warm_on)]
}

impl Switch {
    pub fn new(text: impl Into<String>, on: bool) -> Switch {
        Switch(Toggle::new(text.into(), on))
    }

    pub fn is_on(&self) -> bool {
        self.0.on
    }

    /// Turns it: it was asked for and is so now.
    pub fn set_on(&mut self, clock: &Clock, on: bool) -> Option<Change> {
        self.0.set_on(clock, on)
    }

    pub fn set_text(&mut self, text: &str) -> Option<Change> {
        self.0.words.set(text)
    }

    fn glyph() -> Glyph {
        Glyph {
            width: size("switch_width"),
            height: size("switch_height"),
            gap: GAP,
        }
    }

    fn draw(&self, with: &Paint<'_, '_>, track: Rect) {
        let clock = with.clock;
        let looks = self.0.touch.looks(clock);
        let turned = f64::from(self.0.turn.value(clock));
        let [off, on] = sides(with.skin.theme(), with.ground, looks.hot, looks.live);
        let body = |side: Side, depth| Body {
            corner: Corner::Round,
            fill: side.fill,
            edge: side.edge,
            depth,
        };
        if turned < 1.0 {
            let well = (looks.live >= 1.0).then_some(Recipe::Inset);
            with.skin.body(with.painter, track, body(off, well));
        }
        if turned > 0.0 {
            let over = Side {
                fill: on.fill.at(turned),
                edge: on.edge.at(turned),
                knob: on.knob,
            };
            with.skin.body(with.painter, track, body(over, None));
        }
        let round = size("knob");
        let wider = round * HELD * looks.down as f32;
        let x = size("knob_inset") + (size("knob_travel") - wider) * turned as f32;
        let x = track.x + from_start(with.flow, track.w, x, round + wider);
        let knob = Rect::new(x, track.y + (track.h - round) / 2.0, round + wider, round);
        let colour = mix(off.knob, on.knob, turned);
        if wider <= 0.0 {
            let centre = Point::new(knob.x + round / 2.0, knob.y + round / 2.0);
            with.painter.fill_circle(centre, round / 2.0, colour);
        } else {
            let outline = shape::outline(knob, round / 2.0, 0.0);
            if let Some(pill) = curve(with, &outline) {
                with.painter.fill_shape(&pill, colour);
            }
        }
    }
}

impl Widget for Switch {
    fn name(&self) -> &str {
        self.0.words.text()
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        self.0.widths(Switch::glyph(), with)
    }

    fn height(&self, with: &Measuring<'_>, width: f32) -> f32 {
        self.0.height(Switch::glyph(), with, width)
    }

    fn overhang(&self) -> f32 {
        RING
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let glyph = Switch::glyph();
        let track = self.0.glyph(glyph, with, rect);
        self.draw(with, track);
        ring(with, &self.0.touch, track, Corner::Round);
        self.0.write(glyph, with, rect);
    }
}

impl Control for Switch {
    type Event = Turned;

    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Turned> {
        self.0.handle(at, input)
    }

    fn access(&self) -> Access<'_> {
        Access {
            value: Value::On(self.0.on),
            ..Access::pressed(
                Kind::Switch,
                self.0.words.text(),
                Action::Toggle,
                &self.0.touch,
            )
        }
    }

    fn touch(&self) -> &Touch {
        &self.0.touch
    }

    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        self.0.set_ability(clock, ability)
    }
}
