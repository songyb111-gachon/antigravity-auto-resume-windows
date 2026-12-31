//! Dashboard.SoftTip and SoftMenu.SoftTipWindow. The host schedules the
//! supplied deadline and puts the card in a click-through combo::layer.
use crate::{
    access::{Role, Said},
    clock::{Clock, Glide, PRESS, TRANSITION},
    controls::{
        exact,
        words::{Margin, Words},
    },
    layout::{Flow, Measuring, Widths},
    theme::{Corner, Role as Face, Token},
    tree::{Paint, Widget},
};
use car_platform::ui::{Pixels, Rect, text::Align};
use std::time::Duration;

pub const DELAY: Duration = Duration::from_millis(500);
const WIDEST: f32 = 420.;
const INSET: f32 = 8.;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Opened,
    Closed,
}

pub struct Tip {
    words: Words,
    /// What it says the next time: an open card keeps the words it opened with.
    next: Option<String>,
    deadline: Option<Duration>,
    auto_pop: Duration,
    caption: bool,
    open: bool,
    fade: Glide<f32>,
}
fn words(text: String) -> Words {
    Words::new(text, Face::Body, Align::Start, Margin::Kept)
}
impl Tip {
    pub fn new(text: impl Into<String>, auto_pop: Duration) -> Self {
        Self {
            words: words(text.into()),
            next: None,
            deadline: None,
            caption: false,
            auto_pop: auto_pop.max(Duration::from_secs(1)),
            open: false,
            fade: Glide::at(0.),
        }
    }
    pub fn caption(text: impl Into<String>) -> Self {
        Self {
            caption: true,
            ..Self::new(text, Duration::ZERO)
        }
    }
    /// Other words for the same owner: neither its wait nor its card begins again for them.
    pub fn reword(&mut self, text: String) {
        if self.open {
            self.next = Some(text);
        } else {
            self.next = None;
            self.words = words(text);
        }
    }
    pub fn native_placement(&self, contrast: bool) -> bool {
        contrast && !self.caption
    }
    /// Once on entry. A new owner has a new Tip. A move inside one does
    /// not extend its lifetime or reopen a tip that has timed out.
    pub fn enter(&mut self, clock: &Clock, delay: Duration) {
        if !self.open
            && let Some(text) = self.next.take()
        {
            self.words = words(text);
        }
        if !self.words.is_empty() && self.deadline.is_none() && !self.open {
            self.deadline = Some(clock.now() + if self.caption { DELAY } else { delay })
        }
    }
    pub fn deadline(&self) -> Option<Duration> {
        self.deadline
    }
    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn tick(&mut self, clock: &Clock) -> Option<Event> {
        if clock.now() < self.deadline? {
            return None;
        }
        if self.open {
            return self.leave(clock);
        }
        self.fade.go(clock, 1., TRANSITION);
        self.open = true;
        self.deadline = (!self.caption).then(|| clock.now() + self.auto_pop);
        Some(Event::Opened)
    }
    /// Leave, button down, owner hidden or disposed.
    pub fn leave(&mut self, clock: &Clock) -> Option<Event> {
        self.deadline = None;
        if !self.open {
            return None;
        }
        self.open = false;
        if self.caption {
            self.fade.jump(0.)
        } else {
            self.fade.go(clock, 0., PRESS)
        }
        Some(Event::Closed)
    }
    pub fn alpha(&self, clock: &Clock) -> u8 {
        (self.fade.value(clock) * 255.).round_ties_even() as u8
    }
    pub fn place(
        &self,
        m: &Measuring<'_>,
        work: Pixels,
        pointer: (i32, i32),
        flow: Flow,
    ) -> Pixels {
        let px = |v: f32| (v * m.scale).round_ties_even() as i32;
        let width = (self.widths(m).ideal * m.scale).ceil() as i32;
        let height = (self.height(m, width as f32 / m.scale) * m.scale).ceil() as i32;
        let x = pointer.0 - if flow == Flow::RightToLeft { width } else { 0 };
        let y = pointer.1 + px(20.);
        Pixels::new(
            x.min(work.x + work.w - width).max(work.x),
            y.min(work.y + work.h - height).max(work.y),
            width,
            height,
        )
    }
}
impl Widget for Tip {
    fn name(&self) -> &str {
        self.words.text()
    }
    fn said(&self) -> Said<'_> {
        Said::new(Role::Tip, self.name())
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        let pad = 2. * exact(INSET, m.scale);
        let widths = self.words.widths(m);
        let ideal = if self.caption {
            self.words.line(m, Face::Body).width
        } else {
            widths.ideal.min(exact(WIDEST, m.scale))
        } + pad;
        Widths {
            least: (widths.least + pad).min(ideal),
            ideal,
        }
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        let pad = 2. * exact(INSET, m.scale);
        if self.caption {
            self.words.line(m, Face::Body).height + pad
        } else {
            self.words.extent(m, (width - pad).max(1. / m.scale)).height + pad
        }
    }
    fn paint(&self, w: &Paint<'_, '_>, rect: Rect) {
        let s = w.painter.scale();
        if self.native_placement(w.skin.theme().is_contrast()) {
            w.skin.fill(
                w.painter,
                rect,
                Corner::Square,
                w.skin.colour(Token::Raised),
            );
            w.skin.edge(
                w.painter,
                rect,
                Corner::Square,
                w.skin.colour(Token::Line),
                1. / s,
            );
        } else {
            let theme = w.skin.theme();
            let shape = crate::paint::shape::outline(
                rect,
                theme.radius(Corner::Card, rect.w.min(rect.h)),
                theme.smoothing(),
            );
            if let Some(clip) = crate::controls::curve(w, &shape) {
                w.painter.within(&clip, |p| w.skin.card(p, rect))
            }
        }
        self.words
            .draw_down(w, rect.grown(-exact(INSET, s)), w.skin.colour(Token::Ink));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Motion;
    #[test]
    fn leaving_cancels_the_deadline_and_expiry_happens_once() {
        // SoftChrome.cs:428, Dashboard.cs:1279-1281,1314. SoftMenu.cs:1030,1120.
        let clock = Clock::new(Motion::All);
        let mut t = Tip::new("Words", Duration::ZERO);
        t.enter(&clock, DELAY);
        clock.tick(Duration::from_millis(499));
        assert_eq!(t.tick(&clock), None);
        t.leave(&clock);
        clock.tick(DELAY);
        assert_eq!(t.tick(&clock), None);
        t.enter(&clock, DELAY);
        clock.tick(DELAY * 2);
        assert_eq!(t.tick(&clock), Some(Event::Opened));
        assert_eq!(t.deadline(), Some(Duration::from_secs(2)));
        clock.tick(DELAY * 4);
        assert_eq!(t.alpha(&clock), 255);
        assert_eq!(t.tick(&clock), Some(Event::Closed));
        assert_eq!(t.leave(&clock), None);
        clock.tick(DELAY * 4 + PRESS);
        assert_eq!(t.alpha(&clock), 0);
    }
    // SoftMenu.cs:1034-1048 with Motion.Allowed false, and ToolTip.SetToolTip under an open card.
    #[test]
    fn with_motion_reduced_it_is_there_and_gone_at_once_and_new_words_wait_for_the_next_card() {
        let clock = Clock::new(Motion::Nothing);
        let mut t = Tip::new("One", Duration::from_secs(5));
        t.enter(&clock, DELAY);
        t.reword("Two".into());
        assert_eq!((t.name(), t.deadline()), ("Two", Some(DELAY)));
        clock.tick(DELAY);
        assert_eq!(t.tick(&clock), Some(Event::Opened));
        assert_eq!(t.alpha(&clock), 255);
        t.reword("Three".into());
        assert_eq!(t.name(), "Two");
        t.leave(&clock);
        assert_eq!((t.alpha(&clock), t.name()), (0, "Two"));
        t.enter(&clock, DELAY);
        assert_eq!(t.name(), "Three");
    }
}
