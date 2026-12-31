//! How a control is pressed, by the pointer and by the keyboard, and how far each of its looks has come.
//!
//! [`Press`] is the state machine and nothing else: what comes in is one [`Input`], what goes out is whether it was the
//! control's and whether it is a click. [`Touch`] is that machine with the three glides every control has: under the
//! pointer, held down, switched off. A glide here is an amount from 0 to 1 and never a colour, so a new theme half way
//! through is drawn right.

use std::time::Duration;

use car_brand::motion;
use car_platform::ui::{Point, Rect};

use crate::clock::{Clock, Glide, PRESS, TRANSITION};
use crate::layout::Flow;
use crate::tree::Change;

/// How long a control that a call has switched off keeps its look: a call that is over sooner shows nothing.
pub const BUSY_HOLD: Duration = Duration::from_millis(150);

/// The keys a control may answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Space,
    Enter,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

/// What brought the keyboard here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Keyboard,
    Pointer,
}

/// What a window tells a control. Places are in the window's DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// The pointer moved. Told also while the control holds the pointer and it is somewhere else.
    Move(Point),
    /// The pointer went out of the window or onto another control.
    Leave,
    /// The first button went down.
    Down(Point),
    Up(Point),
    /// The pointer was taken from the control that held it.
    Lost,
    /// The pointer is still held down, and `scroll::held_after`, then `scroll::HELD_EVERY`, has passed.
    Held,
    KeyDown(Key),
    KeyUp(Key),
    Focus(By),
    Blur,
    /// The reader began to use the keyboard: from now on the window shows where it is.
    Cues,
}

/// Where a control stands when it is told something.
#[derive(Clone, Copy, Debug)]
pub struct Where<'a> {
    pub clock: &'a Clock,
    pub rect: Rect,
    pub flow: Flow,
    /// Device pixels in a DIP.
    pub scale: f32,
}

/// What a control answers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reply<E> {
    /// It was this control's; false goes on to whoever holds it (Escape closes a dialog nothing in it wanted).
    pub taken: bool,
    pub event: Option<E>,
    pub change: Option<Change>,
}

impl<E> Reply<E> {
    /// Not this control's, and nothing came of it.
    pub fn passed() -> Reply<E> {
        Reply {
            taken: false,
            event: None,
            change: None,
        }
    }
}

/// Whether the keyboard is on a control, and whether that is shown: a control clicked on has no ring.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    Away,
    Quiet,
    Shown,
}

/// What holds a control down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hold {
    #[default]
    None,
    /// The pointer, which may have gone off it since.
    Pointer,
    Space,
    /// Enter has clicked already; the control stays down until the key comes up.
    Enter,
}

/// Which keys click a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys {
    /// Space when it comes up, Enter when it goes down: a button.
    Button,
    /// Space when it comes up; Enter when it goes down, which does not show: a tab.
    Tab,
    /// Both when they come up: a link.
    Link,
    /// Space alone; Enter is the dialog's: a switch, a check box, a choice.
    Space,
    /// None: a caption button, which the keyboard never comes to.
    None,
}

/// What came of an input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Felt {
    pub taken: bool,
    pub click: bool,
}

/// How a control is held, as a machine without a clock or a look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Press {
    over: bool,
    hold: Hold,
    focus: Focus,
}

impl Press {
    pub fn over(self) -> bool {
        self.over
    }

    pub fn hold(self) -> Hold {
        self.hold
    }

    pub fn focus(self) -> Focus {
        self.focus
    }

    /// Whether it shows as pressed: a pointer that has gone off it shows what letting go there would do, nothing.
    pub fn is_down(self) -> bool {
        match self.hold {
            Hold::None => false,
            Hold::Pointer => self.over,
            Hold::Space | Hold::Enter => true,
        }
    }

    /// Lets go without a click: it was switched off, or its window is hidden.
    pub fn let_go(&mut self) {
        self.hold = Hold::None;
    }

    /// Takes one input. `over` is whether the pointer is on the control; only the pointer's inputs ask it.
    pub fn feel(&mut self, input: Input, over: impl Fn(Point) -> bool, keys: Keys) -> Felt {
        const TAKEN: Felt = Felt {
            taken: true,
            click: false,
        };
        const CLICK: Felt = Felt {
            taken: true,
            click: true,
        };
        match input {
            Input::Move(at) => {
                self.over = over(at);
                Felt {
                    taken: self.over || self.hold == Hold::Pointer,
                    click: false,
                }
            }
            Input::Leave => {
                self.over = false;
                Felt::default()
            }
            Input::Down(at) => {
                self.over = over(at);
                if !self.over {
                    return Felt::default();
                }
                if self.hold == Hold::None {
                    self.hold = Hold::Pointer;
                }
                TAKEN
            }
            Input::Up(at) => {
                self.over = over(at);
                if self.hold != Hold::Pointer {
                    return Felt::default();
                }
                self.hold = Hold::None;
                if self.over { CLICK } else { TAKEN }
            }
            Input::Lost => {
                if self.hold == Hold::Pointer {
                    self.hold = Hold::None;
                }
                Felt::default()
            }
            Input::Held => Felt::default(),
            Input::KeyDown(Key::Escape) if self.hold != Hold::None => {
                self.hold = Hold::None;
                TAKEN
            }
            Input::KeyDown(key) => {
                let hold = match (key, keys) {
                    (Key::Space, Keys::Button | Keys::Tab | Keys::Link | Keys::Space) => {
                        Hold::Space
                    }
                    (Key::Enter, Keys::Tab) if self.hold == Hold::None => return CLICK,
                    (Key::Enter, Keys::Button | Keys::Link) => Hold::Enter,
                    _ => return Felt::default(),
                };
                // A key that repeats while it is held, or a second one, starts nothing.
                if self.hold != Hold::None {
                    return TAKEN;
                }
                self.hold = hold;
                if hold == Hold::Enter && keys == Keys::Button {
                    CLICK
                } else {
                    TAKEN
                }
            }
            Input::KeyUp(key) => {
                let clicks = match (self.hold, key) {
                    (Hold::Space, Key::Space) => true,
                    (Hold::Enter, Key::Enter) => keys == Keys::Link,
                    _ => return Felt::default(),
                };
                self.hold = Hold::None;
                if clicks { CLICK } else { TAKEN }
            }
            Input::Focus(by) => {
                self.focus = match by {
                    By::Keyboard => Focus::Shown,
                    By::Pointer => Focus::Quiet,
                };
                Felt::default()
            }
            Input::Cues => {
                if self.focus == Focus::Quiet {
                    self.focus = Focus::Shown;
                }
                Felt::default()
            }
            Input::Blur => {
                self.focus = Focus::Away;
                if matches!(self.hold, Hold::Space | Hold::Enter) {
                    self.hold = Hold::None;
                }
                Felt::default()
            }
        }
    }
}

/// Whether a control can be used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ability {
    #[default]
    Ready,
    /// Not until the call it, or its page, waits for is over. It does nothing, and says so after [`BUSY_HOLD`].
    Busy,
    Off,
}

/// How far a control has come from switched off (0) to usable (1).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Live {
    ability: Ability,
    from: f32,
    began: Duration,
    waits: Duration,
    /// Runs as long as the change does, to say that it wants the next frame and to end at once where nothing moves.
    run: Glide<f32>,
}

impl Live {
    fn new(ability: Ability) -> Live {
        Live {
            ability,
            from: 0.0,
            began: Duration::ZERO,
            waits: Duration::ZERO,
            run: Glide::at(1.0),
        }
    }

    fn target(&self) -> f32 {
        if self.ability == Ability::Ready {
            1.0
        } else {
            0.0
        }
    }

    fn value(&self, clock: &Clock) -> f32 {
        let to = self.target();
        if !self.run.moves(clock) {
            return to;
        }
        self.run.value(clock);
        let gone = clock
            .now()
            .saturating_sub(self.began)
            .saturating_sub(self.waits);
        let gone = motion::ease(gone.as_secs_f64() / TRANSITION.as_secs_f64()) as f32;
        self.from + (to - self.from) * gone
    }

    /// Whether it still looks usable: it is, or a call has only just begun.
    fn holds(&self, clock: &Clock) -> bool {
        self.ability == Ability::Ready
            || (self.run.moves(clock) && clock.now().saturating_sub(self.began) < self.waits)
    }

    fn set(&mut self, clock: &Clock, ability: Ability) -> bool {
        if ability == self.ability {
            return false;
        }
        let from = self.value(clock);
        let shown = !self.holds(clock);
        *self = Live {
            ability,
            from,
            began: clock.now(),
            waits: if ability == Ability::Busy {
                BUSY_HOLD
            } else {
                Duration::ZERO
            },
            run: Glide::at(0.0),
        };
        // Back before anything showed: nothing moves.
        if ability == Ability::Ready && !shown {
            self.run.jump(1.0);
        } else {
            self.run.go(clock, 1.0, self.waits + TRANSITION);
        }
        true
    }
}

/// How far each look of a control has come, from 0 to 1, at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Looks {
    /// Under the pointer.
    pub hot: f64,
    /// Held down.
    pub down: f64,
    /// Usable: 0 is the look of one that is off.
    pub live: f64,
}

impl Looks {
    pub const REST: Looks = Looks {
        hot: 0.0,
        down: 0.0,
        live: 1.0,
    };
}

/// A control's press with its glides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    press: Press,
    keys: Keys,
    hot: Glide<f32>,
    down: Glide<f32>,
    live: Live,
}

impl Touch {
    pub fn new(keys: Keys) -> Touch {
        Touch {
            press: Press::default(),
            keys,
            hot: Glide::at(0.0),
            down: Glide::at(0.0),
            live: Live::new(Ability::Ready),
        }
    }

    pub fn press(&self) -> Press {
        self.press
    }

    pub fn ability(&self) -> Ability {
        self.live.ability
    }

    /// Whether it may be used now.
    pub fn is_ready(&self) -> bool {
        self.live.ability == Ability::Ready
    }

    /// Whether it looks as if it could be used: a shadow, which does not glide, goes when this does.
    pub fn looks_ready(&self, clock: &Clock) -> bool {
        self.live.holds(clock)
    }

    pub fn shows_ring(&self, clock: &Clock) -> bool {
        self.ringed() && !clock.hide_focus.get()
    }

    /// Whether the ring is drawn round it.
    pub fn ringed(&self) -> bool {
        self.press.focus == Focus::Shown
    }

    /// Takes an input, and sends each look where it now belongs. A control that is off feels the pointer (it is still
    /// under it when it is usable again) and the keyboard's coming and going, and is never pressed.
    pub fn feel(&mut self, at: Where<'_>, input: Input) -> (Felt, Option<Change>) {
        let before = (
            self.press.over,
            self.press.is_down(),
            self.press.focus == Focus::Shown,
        );
        let idle = matches!(
            input,
            Input::Down(_) | Input::Up(_) | Input::KeyDown(_) | Input::KeyUp(_)
        ) && !self.is_ready();
        let felt = if idle {
            Felt::default()
        } else {
            self.press
                .feel(input, |point| at.rect.contains(point), self.keys)
        };
        self.go(at.clock);
        let now = (
            self.press.over,
            self.press.is_down(),
            self.press.focus == Focus::Shown,
        );
        (felt, (before != now).then_some(Change::Look))
    }

    fn go(&mut self, clock: &Clock) {
        // Also on one that is off: that look covers it, and one a call holds back keeps what it showed.
        let to = |on: bool| if on { 1.0 } else { 0.0 };
        self.hot.go(clock, to(self.press.over), TRANSITION);
        self.down.go(clock, to(self.press.is_down()), PRESS);
    }

    /// Switches it on or off. One that goes off is let go of at once, without a click.
    pub fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        if !self.live.set(clock, ability) {
            return None;
        }
        if ability != Ability::Ready {
            self.press.let_go();
        }
        self.go(clock);
        Some(Change::Look)
    }

    /// How far each look has come; asks the clock for the next frame while one is on its way.
    pub fn looks(&self, clock: &Clock) -> Looks {
        Looks {
            hot: f64::from(self.hot.value(clock)),
            down: f64::from(self.down.value(clock)),
            live: f64::from(self.live.value(clock)),
        }
    }
}

#[cfg(test)]
#[path = "touch_tests.rs"]
mod tests;

/// Observe before hit testing or consumption by a floating layer. A click
/// on empty ground changes the ring without moving or blurring focus.
pub fn cues(tree: &mut crate::tree::Tree, clock: &Clock, event: &car_platform::ui::window::Event) {
    use car_platform::ui::{
        frame::Look,
        window::{Event, Pointer},
    };
    let hide = match event {
        Event::Pointer(Pointer::Down { .. })
        | Event::Caption(_, Look::Down)
        | Event::Menu(Some(_)) => true,
        Event::Key(k) if k.down => false,
        _ => return,
    };
    if clock.hide_focus.replace(hide) != hide {
        tree.change_all(Change::Look)
    }
}
