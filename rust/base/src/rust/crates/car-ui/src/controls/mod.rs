//! The controls of every window (v0.6.29, WINDOW-DESIGN.md 3.5 and step W1b): one file each.
//!
//! | here | what | the C# it follows |
//! |---|---|---|
//! | [`touch`] | how a control is pressed, and how far its looks have come | SoftTheme.cs (`Transition`, `BusyHold`) |
//! | [`words`] | the words on a control, which wrap and grow | |
//! | [`button`] | a button: plain, primary, danger | SoftTheme.cs (`SoftButton`) |
//! | [`icon`] | a caption button: a glyph | SoftChrome.cs (`CaptionButton`) |
//! | [`link`] | a link | SoftFields.cs (`SoftLink`) |
//! | [`switch`], [`check`] | on or off, now or in a list | SoftFields.cs (`SoftSwitch`, `SoftCheck`) |
//! | [`choice`] | one of several, as cards | SoftFields.cs (`ChoiceCard`, `ChoiceGroup`) |
//! | [`number`] | a number with one more and one less | SoftFields.cs (`SoftNumber`) |
//! | [`chip`] | a state in a word | SoftTheme.cs (`Soft.Chip`) |
//! | [`step`] | the mark before a step | InstallerWindow.cs (`StepMark`) |
//! | [`progress`] | how far, and how much is left | InstallerWindow.cs (`InstallerBar`), AdvancedMeter.cs |
//! | [`mark`] | the light in the taskbar's button | Marks.cs (`TaskbarMark`) |
//! | [`thumb`] | a small picture in a well | AdvancedEditor.cs (`SoftThumb`) |
//!
//! A control is a [`Widget`] that also takes [`Input`]s and says what came of them ([`Control::handle`]) as an event of
//! its own type. It gets its words and its values from the caller, and a value moves only when the caller says so: a
//! switch that was pressed asks to be turned, and turns when it has been. What it is to a screen reader is
//! [`Control::access`]; [`access`] answers it for any widget of a tree, which is what the access tree (W0e) reads.
//!
//! What a person sees is what the C# window shows: every size, colour and motion is that one's, and
//! `tests/controls.rs` holds each against what that window draws. The caller holds the pointer (`SetCapture`) for a control while [`Touch::press`] says [`touch::Hold::Pointer`].

pub mod button;
pub mod check;
pub mod chip;
pub mod choice;
pub mod icon;
pub mod link;
pub mod mark;
pub mod number;
pub mod pill;
pub mod progress;
pub mod step;
pub mod switch;
pub mod tab;
pub mod thumb;
mod toggle;
pub mod touch;
pub mod words;

use std::any::Any;

use car_platform::ui::{Colour, Geometry, Outline, Rect};

use crate::clock::Clock;
use crate::layout::Flow;
use crate::light::Light;
use crate::paint::shape::outline;
use crate::theme::{Corner, SystemColours, Theme, Token, mix};
use crate::tree::{Change, NodeId, Paint, Tree, Widget};
pub use toggle::Turned;
pub use touch::{Ability, By, Focus, Input, Key, Keys, Reply, Touch, Where};

/// What a control is, in the words of UI Automation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Button,
    /// One of the pages, or of the sections of a page.
    Tab,
    Link,
    Switch,
    CheckBox,
    Radio,
    Spinner,
    Progress,
    Meter,
    Status,
    Text,
}

/// What a control holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    None,
    /// A switch or a check box: whether it is on.
    On(bool),
    /// One of several: whether it is the one.
    Chosen(bool),
    Number {
        now: i64,
        least: i64,
        most: i64,
    },
    /// Of a hundred.
    Percent(u8),
    Text(&'a str),
}

/// What a screen reader can do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Press,
    Toggle,
    Choose,
    /// Give it a number.
    Set,
}

/// What a control is to someone who does not see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Access<'a> {
    pub kind: Kind,
    pub name: &'a str,
    /// What is said after the name: the sentence under a choice.
    pub help: &'a str,
    pub value: Value<'a>,
    pub action: Action,
    pub ability: Ability,
    pub focus: Focus,
    /// Whether the Tab key comes to it.
    pub tab_stop: bool,
}

impl<'a> Access<'a> {
    /// What only shows something: no action, no keyboard.
    pub(crate) fn shown(kind: Kind, name: &'a str, value: Value<'a>) -> Access<'a> {
        Access {
            kind,
            name,
            help: "",
            value,
            action: Action::None,
            ability: Ability::Ready,
            focus: Focus::Away,
            tab_stop: false,
        }
    }

    pub(crate) fn pressed(kind: Kind, name: &'a str, action: Action, touch: &Touch) -> Access<'a> {
        Access {
            action,
            ability: touch.ability(),
            focus: touch.press().focus(),
            tab_stop: touch.is_ready(),
            ..Access::shown(kind, name, Value::None)
        }
    }
}

/// Something that is pressed, turned, chosen or set.
pub trait Control: Widget {
    type Event;

    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Self::Event>;

    fn access(&self) -> Access<'_>;

    fn touch(&self) -> &Touch;

    /// Whether the pointer is a hand over it while it can be used.
    fn hand(&self) -> bool {
        true
    }

    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change>;
}

/// Tells the control `id` of a tree something: the tree marks what has to be drawn again.
pub fn tell<C: Control>(
    tree: &mut Tree,
    id: NodeId,
    clock: &Clock,
    flow: Flow,
    input: Input,
) -> Reply<C::Event> {
    let rect = tree.rect(id);
    let scale = if rect.w > 0.0 {
        tree.pixels(id).w as f32 / rect.w
    } else {
        1.0
    };
    let mut reply = Reply::passed();
    tree.change::<C>(id, |control| {
        reply = control.handle(
            Where {
                clock,
                rect,
                flow,
                scale,
            },
            input,
        );
        reply.change
    });
    reply
}

/// Whether the pointer is a hand over a widget.
pub fn hand(widget: &dyn Widget) -> bool {
    let any: &dyn Any = widget;
    fn of<C: Control>(any: &dyn Any) -> Option<bool> {
        let hand = |control: &C| control.hand() && control.touch().is_ready();
        any.downcast_ref::<C>().map(hand)
    }
    of::<button::Button>(any)
        .or_else(|| of::<link::Link>(any))
        .or_else(|| of::<switch::Switch>(any))
        .or_else(|| of::<check::Check>(any))
        .or_else(|| of::<choice::Choice>(any))
        .or_else(|| of::<tab::Tab>(any))
        .or_else(|| of::<pill::Pill>(any))
        .unwrap_or(false)
}

/// What a widget is to a screen reader, if it is one of the controls.
pub fn access(widget: &dyn Widget) -> Option<Access<'_>> {
    let any: &dyn Any = widget;
    fn of<'a, C: Control>(any: &'a dyn Any) -> Option<Access<'a>> {
        any.downcast_ref::<C>().map(Control::access)
    }
    of::<button::Button>(any)
        .or_else(|| of::<icon::Icon>(any))
        .or_else(|| of::<link::Link>(any))
        .or_else(|| of::<switch::Switch>(any))
        .or_else(|| of::<check::Check>(any))
        .or_else(|| of::<choice::Choice>(any))
        .or_else(|| of::<number::Number>(any))
        .or_else(|| of::<tab::Tab>(any))
        .or_else(|| of::<pill::Pill>(any))
        .or_else(|| any.downcast_ref().map(chip::Chip::access))
        .or_else(|| any.downcast_ref().map(step::Step::access))
        .or_else(|| any.downcast_ref().map(progress::Progress::access))
        .or_else(|| any.downcast_ref().map(progress::Meter::access))
        .or_else(|| any.downcast_ref().map(Light::access))
}

/// The colours a box with words on it is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paints {
    pub fill: Colour,
    pub edge: Colour,
    pub ink: Colour,
}

impl Paints {
    pub(crate) fn of(theme: &Theme, fill: Token, edge: Token, ink: Token) -> Paints {
        Paints {
            fill: theme.colour(fill),
            edge: theme.colour(edge),
            ink: theme.colour(ink),
        }
    }

    pub(crate) fn mixed(self, other: Paints, amount: f64) -> Paints {
        Paints {
            fill: mix(self.fill, other.fill, amount),
            edge: mix(self.edge, other.edge, amount),
            ink: mix(self.ink, other.ink, amount),
        }
    }

    /// The look between four: at rest, under the pointer, held down, switched off.
    pub(crate) fn between([rest, hot, down, off]: [Paints; 4], looks: touch::Looks) -> Paints {
        off.mixed(
            rest.mixed(hot, looks.hot).mixed(down, looks.down),
            looks.live,
        )
    }
}

/// One of Windows' colours by the name car-brand has for it.
pub(crate) fn system(colours: &SystemColours, name: &str) -> Colour {
    match name {
        "Window" => colours.window,
        "Highlight" => colours.highlight,
        "HighlightText" => colours.highlight_text,
        "GrayText" => colours.grey_text,
        _ => colours.window_text,
    }
}

/// One of car-brand's colours, `#RRGGBB`.
pub(crate) fn read(value: &str) -> Colour {
    let [r, g, b] = car_brand::colour::rgb(value).expect("car-brand's colours are #RRGGBB");
    Colour::rgb(r as u8, g as u8, b as u8)
}

/// `length` in the whole pixels the C# window gives it, in DIPs: halves go to the even one (`Soft.Px`), so a field of 35
/// is 52 pixels tall at 150 %.
pub(crate) fn exact(length: f32, scale: f32) -> f32 {
    (length * scale).round_ties_even() / scale
}

/// How far down something `inner` tall stands in the middle of `outer`: the odd pixel is under it.
pub(crate) fn middle(outer: f32, inner: f32, scale: f32) -> f32 {
    ((outer - inner) * scale / 2.0 + 1e-3).floor() / scale
}

/// WinForms flat button's preferred size adds ten device pixels in both
/// axes, independent of TextRenderer overhang and the control's Padding.
pub(crate) const OWN: f32 = 10.0;

/// How far a ring reaches past what it stands round.
pub(crate) const RING: f32 = crate::paint::RING_GAP + crate::paint::RING_WIDTH;

/// How far the shadow under a button reaches past it: 2 aside and 6 of blur, in the design that has the most.
pub(crate) const LIFT: f32 = 12.0;

/// A shape of a control's own, ready to be drawn: every curve and stroke that is not a face or a ring comes through here.
pub(crate) fn curve(with: &Paint<'_, '_>, line: &Outline) -> Option<Geometry> {
    let made = line.chorded(with.painter.scale());
    with.skin.drawing().geometry(&made).ok()
}

/// `rect` with corners of `radius`, half a pixel right and down: where the C# window draws what it draws without GDI+'s
/// half-pixel offset.
pub(crate) fn off(with: &Paint<'_, '_>, rect: Rect, radius: f32) -> Option<Geometry> {
    let half = 0.5 / with.painter.scale();
    let line = outline(
        rect.moved(half, half),
        radius,
        with.skin.theme().smoothing(),
    );
    curve(with, &line)
}

/// The ring round `rect`, while the keyboard is on the control and that is shown.
pub(crate) fn ring(
    with: &Paint<'_, '_>,
    touch: &Touch,
    rect: car_platform::ui::Rect,
    corner: Corner,
) {
    if touch.shows_ring(with.clock) {
        with.skin.ring(with.painter, rect, corner);
    }
}
