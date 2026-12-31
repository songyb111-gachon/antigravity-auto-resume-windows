//! One choice of several, as a small card with its explanation under it (SoftFields.cs `ChoiceCard`, `ChoiceGroup`):
//! at rest it stands up like a button, chosen it lies in a well with its edge and its name in the accent.
//!
//! Each card is a widget of its own in a column whose gap is [`GAP`]; [`Group`] is what makes them one: which is chosen,
//! which the Tab key comes to, and where the arrows go.

use car_brand::checkbox::LAYOUT;
use car_platform::ui::text::Align;
use car_platform::ui::{Colour, Point, Rect};

use super::{
    Ability, Access, Action, Control, Input, Key, Keys, Kind, LIFT, Reply, Touch, Value, Where,
    exact, ring,
    words::{Margin, Words},
};
use crate::clock::{Clock, Glide, TRANSITION};
use crate::layout::{Measuring, Widths};
use crate::paint::Body;
use crate::theme::{Corner, Recipe, Role, Theme, Token, mix};
use crate::tree::{Change, NodeId, Paint, Tree, Widget};

/// The mark that says "one of these": how large, how far in and down, how thick.
const MARK: f32 = 16.0;
const MARK_AT: (f32, f32) = (14.0, 12.0);
const MARK_LINE: f32 = 1.5;
/// Where the words start and what is free after them.
const TEXT_AT: f32 = 40.0;
const TEXT_END: f32 = 12.0;
/// The words have at least this much room.
const TEXT_LEAST: f32 = 80.0;
const PAD: f32 = 12.0;
/// The name is drawn this far down, and the sentence this far under it.
const NAME_AT: f32 = 10.0;
const HELP_GAP: f32 = 2.0;

/// The gap between two choices.
pub fn gap() -> f32 {
    LAYOUT.at("segment_gap").f() as f32
}

/// It is to be the one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chosen;

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    name: Words,
    help: Words,
    chosen: bool,
    /// The Tab key comes to it: the chosen one, or the first while none is.
    stop: bool,
    turn: Glide<f32>,
    touch: Touch,
    speaks: bool,
}

/// The colours of a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub fill: Colour,
    pub edge: Colour,
    pub name: Colour,
    pub mark: Colour,
    pub help: Colour,
}

impl Look {
    fn mixed(self, other: Look, amount: f64) -> Look {
        Look {
            fill: mix(self.fill, other.fill, amount),
            edge: mix(self.edge, other.edge, amount),
            name: mix(self.name, other.name, amount),
            mark: mix(self.mark, other.mark, amount),
            help: self.help,
        }
    }
}

/// At rest, under the pointer, and chosen.
pub fn looks(theme: &Theme) -> [Look; 3] {
    let of = |fill, edge, name, mark, help| Look {
        fill: theme.colour(fill),
        edge: theme.colour(edge),
        name: theme.colour(name),
        mark: theme.colour(mark),
        help: theme.colour(help),
    };
    let left = |fill| {
        of(
            fill,
            Token::Line,
            Token::Ink,
            Token::Muted,
            Token::Secondary,
        )
    };
    // On Highlight everything is in the colour every contrast theme pairs with it.
    let chosen = if theme.is_contrast() {
        let on = Token::OnAccent;
        of(Token::AccentSoft, Token::Accent, on, on, on)
    } else {
        let accent = Token::Accent;
        of(Token::Inset, accent, accent, accent, Token::Secondary)
    };
    [left(Token::Raised), left(Token::Surface), chosen]
}

impl Choice {
    pub fn new(name: impl Into<String>, help: impl Into<String>) -> Choice {
        Choice {
            name: Words::new(name, Role::Name, Align::Start, Margin::Kept),
            help: Words::new(help, Role::Help, Align::Start, Margin::Kept),
            chosen: false,
            stop: false,
            turn: Glide::at(0.0),
            touch: Touch::new(Keys::Space),
            speaks: false,
        }
    }

    /// It says itself what it is, and the keyboard comes to it: where nothing round it speaks for it.
    pub fn speaking(mut self) -> Choice {
        self.speaks = true;
        self
    }

    pub fn is_chosen(&self) -> bool {
        self.chosen
    }

    fn set(&mut self, clock: &Clock, chosen: bool, stop: bool) -> Option<Change> {
        self.stop = stop;
        if self.chosen == chosen {
            return None;
        }
        self.chosen = chosen;
        self.turn
            .go(clock, if chosen { 1.0 } else { 0.0 }, TRANSITION);
        Some(Change::Look)
    }

    fn room(width: f32) -> f32 {
        (width - TEXT_AT - TEXT_END).max(TEXT_LEAST)
    }
}

impl Widget for Choice {
    fn name(&self) -> &str {
        self.name.text()
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let (name, help) = (self.name.widths(with), self.help.widths(with));
        let around = TEXT_AT + TEXT_END;
        Widths {
            least: name.least.max(help.least).max(TEXT_LEAST) + around,
            ideal: name.ideal.max(help.ideal).max(TEXT_LEAST) + around,
        }
    }

    fn height(&self, with: &Measuring<'_>, width: f32) -> f32 {
        let room = Choice::room(width);
        let help = if self.help.is_empty() {
            0.0
        } else {
            self.help.extent(with, room).height + exact(HELP_GAP, with.scale)
        };
        2.0 * exact(PAD, with.scale) + self.name.extent(with, room).height + help
    }

    fn said(&self) -> crate::access::Said<'_> {
        if self.speaks {
            crate::chrome::said(self.access())
        } else {
            crate::access::Said::new(crate::access::Role::Text, Widget::name(self))
        }
    }

    fn overhang(&self) -> f32 {
        LIFT
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let hot = self.touch.looks(with.clock).hot;
        let turned = f64::from(self.turn.value(with.clock));
        let [rest, warm, chosen] = looks(with.skin.theme());
        let look = rest.mixed(warm, hot).mixed(chosen, turned);
        with.skin.body(
            with.painter,
            rect,
            Body {
                corner: Corner::Control,
                fill: look.fill,
                edge: look.edge,
                depth: Some(if self.chosen {
                    Recipe::Inset
                } else {
                    Recipe::Control
                }),
            },
        );
        ring(with, &self.touch, rect, Corner::Control);
        let scale = with.painter.scale();
        let place = |part: Rect| with.flow.place(part, rect.w).moved(rect.x, rect.y);
        let mark = place(Rect::new(MARK_AT.0, MARK_AT.1, MARK, MARK));
        // Half a pixel down and right of the middle, where the C# window draws it.
        let half = 0.5 / scale;
        let centre = Point::new(mark.x + MARK / 2.0 + half, mark.y + MARK / 2.0 + half);
        with.painter
            .stroke_circle(centre, MARK / 2.0, look.mark, MARK_LINE);
        if turned > 0.0 {
            let dot = look.mark.at(turned);
            with.painter.fill_circle(centre, MARK / 4.0, dot);
        }
        let room = Choice::room(rect.w);
        let setting = self.name.setting(with.text, room);
        let Ok(name) = with.setter.paragraph(self.name.text(), &setting) else {
            return;
        };
        let tall = name.extent().height;
        let line = place(Rect::new(TEXT_AT, exact(NAME_AT, scale), room, tall));
        self.name.draw(with, line, look.name);
        let under = place(Rect::new(TEXT_AT, exact(PAD, scale) + tall, room, 0.0));
        // The sentence is on another ground at once; only what the choice is made of glides.
        let help = if self.chosen { chosen.help } else { rest.help };
        self.help.draw_down(with, under, help);
    }
}

impl Control for Choice {
    type Event = Chosen;

    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Chosen> {
        let (felt, change) = self.touch.feel(at, input);
        Reply {
            taken: felt.taken,
            event: (felt.click && !self.chosen).then_some(Chosen),
            change,
        }
    }

    fn access(&self) -> Access<'_> {
        Access {
            help: self.help.text(),
            value: Value::Chosen(self.chosen),
            tab_stop: self.stop && self.touch.is_ready(),
            ..Access::pressed(Kind::Radio, self.name.text(), Action::Choose, &self.touch)
        }
    }

    fn touch(&self) -> &Touch {
        &self.touch
    }

    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        self.touch.set_ability(clock, ability)
    }
}

/// The choices that are one question, in the order they are read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    choices: Vec<NodeId>,
    chosen: Option<usize>,
}

impl Group {
    /// `choices` are the nodes of [`Choice`]s; `chosen` is which of them is the one, if one is.
    pub fn new(
        tree: &mut Tree,
        clock: &Clock,
        choices: Vec<NodeId>,
        chosen: Option<usize>,
    ) -> Group {
        let mut group = Group {
            choices,
            chosen: None,
        };
        group.choose(tree, clock, chosen);
        group
    }

    pub fn chosen(&self) -> Option<usize> {
        self.chosen
    }

    pub fn position(&self, id: NodeId) -> Option<usize> {
        self.choices.iter().position(|each| *each == id)
    }

    /// Makes `chosen` the one, and every other not.
    pub fn choose(&mut self, tree: &mut Tree, clock: &Clock, chosen: Option<usize>) {
        self.chosen = chosen.filter(|at| *at < self.choices.len());
        let stop = self.chosen.unwrap_or(0);
        for (at, id) in self.choices.iter().enumerate() {
            tree.change::<Choice>(*id, |choice| {
                choice.set(clock, self.chosen == Some(at), at == stop)
            });
        }
    }

    /// Where an arrow goes from `from`: on or back, round the ends, to be focused and chosen at once. Down and right go
    /// on, up and left go back, however the page is read, as Windows' own do.
    pub fn arrow(&self, from: NodeId, key: Key) -> Option<(usize, NodeId)> {
        let count = self.choices.len();
        let at = self.position(from)?;
        let to = match key {
            Key::Down | Key::Right => (at + 1) % count,
            Key::Up | Key::Left => (at + count - 1) % count,
            _ => return None,
        };
        Some((to, self.choices[to]))
    }
}
