//! A page's tab in a strip, or a section's in a column (Dashboard.cs `NavButton`): a word on the ground, which comes up
//! as a body under the pointer; the chosen one is pressed into a well, its word heavier and in the accent. Without
//! wells the design underlines it, or lays it on a quiet accent.
//!
//! A tab in a strip is as wide as its word is in the heavier of its two weights, so choosing one moves nothing.

use car_brand::tables_gen::SPACING;
use car_platform::ui::Rect;
use car_platform::ui::text::Align;

use super::{
    Ability, Access, Action, Control, Input, Key, Keys, Kind, OWN, Paints, RING, Reply, Touch,
    Value, Where, exact, ring,
    words::{Margin, Words},
};
use crate::clock::{Clock, Glide, TRANSITION};
use crate::layout::{Flow, Measuring, Widths};
use crate::paint::{ACCENT_BAR, Body};
use crate::theme::{Corner, Recipe, Role, Theme, Token};
use crate::tree::{Change, NodeId, Paint, Tree, Widget};

/// What is free beside a tab's word in a strip with room, and in one that has none left; and above and under it.
pub const PAD: f32 = 18.0;
pub const PAD_LEAST: f32 = 9.0;
const PAD_DOWN: f32 = 8.0;
/// A section's tab, and where its word begins and ends.
const SECTION: (f32, f32) = (230.0, 40.0);
const INDENT: f32 = 12.0;

/// How the tabs stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    /// Beside each other: the pages.
    Strip,
    /// Under each other: a page's sections.
    Column,
}

/// It was picked, chosen or not before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picked;

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    words: Words,
    stand: Stand,
    pad: f32,
    chosen: bool,
    turn: Glide<f32>,
    touch: Touch,
}

/// What a tab is drawn in: its body and word, and how much there is of the bar that marks it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub paints: Paints,
    pub mark: f64,
}

/// At rest, under the pointer, held down, and chosen.
pub fn looks(theme: &Theme) -> [Look; 4] {
    let of = |fill, edge, ink, mark| Look {
        paints: Paints::of(theme, fill, edge, ink),
        mark,
    };
    let clear = |ink, mark| {
        let mut look = of(Token::Raised, Token::Line, ink, mark);
        look.paints.fill = look.paints.fill.at(0.0);
        look.paints.edge = look.paints.edge.at(0.0);
        look
    };
    let left = |fill| of(fill, Token::Line, Token::Secondary, 0.0);
    let soft = Token::AccentSoft;
    let chosen = if theme.is_contrast() {
        of(soft, soft, Token::OnAccent, 0.0)
    } else if theme.accent_bar() {
        clear(Token::Accent, 1.0)
    } else if theme.depth() {
        of(Token::Inset, Token::Inset, Token::Accent, 0.0)
    } else {
        of(soft, soft, Token::Accent, 0.0)
    };
    let rest = clear(Token::Secondary, 0.0);
    [rest, left(Token::Raised), left(Token::Inset), chosen]
}

impl Tab {
    pub fn new(text: impl Into<String>, stand: Stand) -> Tab {
        let align = match stand {
            Stand::Strip => Align::Centre,
            Stand::Column => Align::Start,
        };
        Tab {
            words: Words::new(text, Role::Nav, align, Margin::Kept),
            stand,
            pad: PAD,
            chosen: false,
            turn: Glide::at(0.0),
            touch: Touch::new(Keys::Tab),
        }
    }

    pub fn set_text(&mut self, text: &str) -> Option<Change> {
        self.words.set(text)
    }

    /// What is free beside its word, from [`PAD`] down to [`PAD_LEAST`]: every tab of a strip alike.
    pub fn set_pad(&mut self, pad: f32) -> Option<Change> {
        let pad = pad.clamp(PAD_LEAST, PAD);
        let other = pad != self.pad;
        self.pad = pad;
        other.then_some(Change::Size)
    }

    pub fn is_chosen(&self) -> bool {
        self.chosen
    }

    /// A rebuilt strip keeps the selection glide. Pointer and keyboard state belong to the old router.
    pub fn continue_selection(&mut self, clock: &Clock, old: &Tab) -> Option<Change> {
        let chosen = self.chosen;
        self.turn = old.turn;
        self.chosen = old.chosen;
        self.set_chosen(clock, chosen)
    }

    pub fn set_chosen(&mut self, clock: &Clock, chosen: bool) -> Option<Change> {
        if self.chosen == chosen {
            return None;
        }
        self.chosen = chosen;
        self.turn
            .go(clock, if chosen { 1.0 } else { 0.0 }, TRANSITION);
        Some(Change::Look)
    }

    fn role(&self) -> Role {
        if self.chosen {
            Role::NavCurrent
        } else {
            Role::Nav
        }
    }

    fn wide(&self, with: &Measuring<'_>, pad: f32) -> f32 {
        let word = [Role::Nav, Role::NavCurrent]
            .map(|role| self.words.line(with, role).width)
            .into_iter()
            .fold(0.0, f32::max);
        word + 2.0 * exact(pad, with.scale) + OWN / with.scale
    }

    /// The bar of a design that marks the chosen one: under it in a strip, at its start in a column.
    fn underline(&self, with: &Paint<'_, '_>, face: Rect) -> Rect {
        let scale = with.painter.scale();
        let bar = exact(ACCENT_BAR, scale);
        let inset = exact(SPACING.at("xs").f() as f32, scale);
        match self.stand {
            Stand::Strip => Rect::new(
                face.x + inset,
                face.end_y() - bar,
                face.w - 2.0 * inset,
                bar,
            ),
            Stand::Column => with
                .flow
                .place(Rect::new(0.0, inset, bar, face.h - 2.0 * inset), face.w)
                .moved(face.x, face.y),
        }
    }
}

impl Widget for Tab {
    fn name(&self) -> &str {
        self.words.text()
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        match self.stand {
            Stand::Strip => Widths {
                least: self.wide(with, PAD_LEAST.min(self.pad)),
                ideal: self.wide(with, self.pad),
            },
            Stand::Column => {
                let width = exact(SECTION.0, with.scale);
                Widths {
                    least: width,
                    ideal: width,
                }
            }
        }
    }

    /// In a strip as tall as the taller of its two weights.
    fn height(&self, with: &Measuring<'_>, _width: f32) -> f32 {
        match self.stand {
            Stand::Strip => {
                let line = [Role::Nav, Role::NavCurrent]
                    .map(|role| self.words.line(with, role).height)
                    .into_iter()
                    .fold(0.0, f32::max);
                line + 2.0 * exact(PAD_DOWN, with.scale) + OWN / with.scale
            }
            Stand::Column => exact(SECTION.1, with.scale),
        }
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let theme = with.skin.theme();
        let touched = self.touch.looks(with.clock);
        let turned = f64::from(self.turn.value(with.clock));
        let [rest, hot, down, chosen] = looks(theme);
        let paints = rest
            .paints
            .mixed(hot.paints, touched.hot)
            .mixed(down.paints, touched.down)
            .mixed(chosen.paints, turned);
        // Round it is the room its ring takes.
        let face = rect.grown(-exact(RING, with.painter.scale()));
        // The shadow inside cannot fade: it comes when the well is half there.
        let well = self.chosen && !theme.is_contrast() && !theme.accent_bar() && turned >= 0.5;
        with.skin.body(
            with.painter,
            face,
            Body {
                corner: Corner::Control,
                fill: paints.fill,
                edge: paints.edge,
                depth: well.then_some(Recipe::Inset),
            },
        );
        let mark = chosen.mark * turned;
        if mark > 0.0 {
            let accent = theme.colour(Token::Accent);
            with.painter
                .fill(self.underline(with, face), accent.at(mark));
        }
        match self.stand {
            Stand::Strip => self.words.draw_line(with, face, self.role(), paints.ink),
            Stand::Column => {
                let scale = with.painter.scale();
                let inner = Rect::new(exact(INDENT, scale), 0., face.w - exact(16., scale), face.h);
                let room = with.flow.place(inner, face.w).moved(face.x, face.y);
                self.words
                    .draw_field_line(with, room, self.role(), paints.ink);
            }
        }
        ring(with, &self.touch, face, Corner::Control);
    }
}

impl Control for Tab {
    type Event = Picked;

    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Picked> {
        let (felt, change) = self.touch.feel(at, input);
        Reply {
            taken: felt.taken,
            event: felt.click.then_some(Picked),
            change,
        }
    }

    fn access(&self) -> Access<'_> {
        Access {
            value: Value::Chosen(self.chosen),
            ..Access::pressed(Kind::Tab, self.words.text(), Action::Choose, &self.touch)
        }
    }

    fn touch(&self) -> &Touch {
        &self.touch
    }

    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        self.touch.set_ability(clock, ability)
    }
}

/// The tabs of one strip or column, in the order they are read.
#[derive(Clone, Debug, PartialEq)]
pub struct Tabs {
    tabs: Vec<NodeId>,
    stand: Stand,
    chosen: Option<usize>,
}

impl Tabs {
    /// `tabs` are the nodes of [`Tab`]s that are shown.
    pub fn new(tabs: Vec<NodeId>, stand: Stand) -> Tabs {
        Tabs {
            tabs,
            stand,
            chosen: None,
        }
    }

    pub fn chosen(&self) -> Option<usize> {
        self.chosen
    }

    pub fn position(&self, id: NodeId) -> Option<usize> {
        self.tabs.iter().position(|each| *each == id)
    }

    /// Makes `chosen` the open page's, and every other not.
    pub fn choose(&mut self, tree: &mut Tree, clock: &Clock, chosen: Option<usize>) {
        self.chosen = chosen.filter(|at| *at < self.tabs.len());
        for (at, id) in self.tabs.iter().enumerate() {
            let is = self.chosen == Some(at);
            tree.change::<Tab>(*id, |tab| tab.set_chosen(clock, is));
        }
    }

    /// Where an arrow takes the keyboard from `from`, round the ends; it opens nothing. Along a strip the side arrows go
    /// the way it is read.
    pub fn arrow(&self, from: NodeId, key: Key, flow: Flow) -> Option<NodeId> {
        let count = self.tabs.len();
        let at = self.position(from)?;
        let turned = self.stand == Stand::Strip && flow == Flow::RightToLeft;
        let on = match key {
            Key::Down => true,
            Key::Up => false,
            Key::Right => !turned,
            Key::Left => turned,
            _ => return None,
        };
        let to = if on { at + 1 } else { at + count - 1 };
        Some(self.tabs[to % count])
    }
}

#[test]
fn only_a_horizontal_strip_reverses_left_and_right() {
    use crate::layout::Style;
    let mut tree = Tree::new(Style::default(), None);
    let ids: Vec<_> = (0..3)
        .map(|_| tree.add(tree.root(), Style::default(), None).unwrap())
        .collect();
    for (stand, flow, left, right) in [
        (Stand::Strip, Flow::LeftToRight, 0, 2),
        (Stand::Strip, Flow::RightToLeft, 2, 0),
        (Stand::Column, Flow::RightToLeft, 0, 2),
    ] {
        let group = Tabs::new(ids.clone(), stand);
        for (key, index) in [
            (Key::Left, left),
            (Key::Right, right),
            (Key::Up, 0),
            (Key::Down, 2),
        ] {
            assert_eq!(group.arrow(ids[1], key, flow), Some(ids[index]));
        }
    }
}
