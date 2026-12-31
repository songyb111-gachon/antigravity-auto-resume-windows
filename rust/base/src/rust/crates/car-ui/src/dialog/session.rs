use super::*;
use car_platform::ui::window::modal::{Observer, Signal};
use std::{cell::Cell, rc::Weak};
#[derive(Clone, Copy, Debug)]
pub(super) enum Action {
    Open,
    Minimise,
    Restore,
    Move,
    Resize,
    Scale,
    ThemeChanged,
    VeilFailed,
    Close,
    Shutdown,
    OwnerClosed,
    Lost,
    ReceiverGone,
    Accept,
    Child,
    Return,
}
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct State {
    pub hidden: bool,
    pub visible: bool,
    pub ended: bool,
    pub child: bool,
    pub bare: bool,
    pub deferred: bool,
}
impl State {
    pub fn apply(&mut self, e: Action) -> Option<Outcome> {
        use Action::*;
        if self.ended {
            self.visible = false;
            return None;
        }
        match e {
            Open => self.visible = true,
            Minimise => self.hidden = true,
            Restore => self.hidden = false,
            Move | Resize => {}
            Scale | ThemeChanged => self.deferred = true,
            VeilFailed => self.bare = true,
            Child => self.child = true,
            Return => self.child = false,
            Close | Accept if self.child => return None,
            _ => {
                self.ended = true;
                self.visible = false;
                return Some(match e {
                    Accept => Outcome::Accept,
                    _ => Outcome::Cancel,
                });
            }
        };
        None
    }
}
/// Publish the terminal state and answer before releasing the native pair.
/// Destruction can synchronously deliver another close or focus notification.
pub(super) fn transition<T>(
    current: &Cell<State>,
    mail: &Cell<Option<Outcome>>,
    windows: &RefCell<Option<T>>,
    event: Action,
) {
    let mut state = current.get();
    let result = state.apply(event);
    current.set(state);
    if let Some(answer) = result {
        mail.set(Some(answer));
        let released = windows.take();
        drop(released);
    }
}
type Cover = dyn Fn(&Window) -> Option<Veil>;
/// Lifetime of one ShowDialog. Only weak hooks live on the two windows.
/// The mailbox survives the receiver and is drained once by the caller.
pub struct Session {
    cover: Box<Cover>,
    pub ticket: Ticket,
    owner: Weak<Window>,
    windows: RefCell<Option<Rc<Modal>>>,
    question: RefCell<Dialog>,
    state: Cell<State>,
    answer: Cell<Option<Outcome>>,
    saved: Cell<Option<NodeId>>,
    clock: Rc<Clock>,
    queued: Cell<bool>,
    handled_return: Cell<bool>,
    review: Cell<Review>,
    called: Cell<bool>,
    fade: RefCell<Fade>,
    fading: Cell<bool>,
    first: Cell<bool>,
    came_on: Cell<bool>,
    notified: Cell<bool>,
}
fn can_fade(motion: Motion, cloaked: bool, pulse: bool) -> bool {
    pulse && motion != Motion::Nothing && cloaked
}

#[test]
fn a_dialog_without_a_pulse_opens_opaque_even_with_motion() {
    assert!(!can_fade(Motion::All, true, false));
    assert!(can_fade(Motion::All, true, true));
    assert!(!can_fade(Motion::Nothing, true, true));
    assert!(!can_fade(Motion::All, false, true));
}

impl Session {
    pub fn ask<R: Receiver + 'static>(
        owner: &Rc<Window>,
        receiver: &Rc<RefCell<R>>,
        mut question: Dialog,
        work: Pixels,
        theme: &Theme,
        clock: Rc<Clock>,
        saved: Option<NodeId>,
    ) -> Drawn<Rc<Self>> {
        let pair = Rc::new(question.windows(owner, receiver, work, theme)?);
        let answers = question.manner.answers;
        let state = State {
            hidden: owner.stance() == Stance::Minimised,
            ..Default::default()
        };
        let weak = Rc::downgrade(receiver);
        let theme = theme.clone();
        let s = Rc::new(Self {
            cover: Box::new(move |owner| cover(owner, &weak.upgrade()?, &theme).ok().flatten()),
            ticket: Ticket::new(),
            owner: Rc::downgrade(owner),
            windows: RefCell::new(Some(pair.clone())),
            question: RefCell::new(question),
            state: Cell::new(state),
            answer: Cell::new(None),
            saved: Cell::new(saved),
            clock,
            queued: Cell::default(),
            handled_return: Cell::default(),
            review: Cell::new(if answers == Answers::Taken {
                Review::Direct
            } else {
                Review::Ready
            }),
            called: Cell::default(),
            fade: RefCell::default(),
            fading: Cell::new(false),
            first: Cell::new(true),
            came_on: Cell::default(),
            notified: Cell::default(),
        });
        let show = pair.dialog.cues();
        s.with_dialog(|d| d.cues(show));
        let observer: Rc<dyn Observer> = s.clone();
        owner.observe(&observer, true);
        let pulse = pair.dialog.observe(&observer, false);
        if can_fade(s.clock.motion(), pair.dialog.cloaked(), pulse) {
            pair.dialog.fade(0)?;
            s.fading.set(true);
        }
        Ok(s)
    }
    pub fn nested<R: Receiver + 'static>(
        &self,
        receiver: &Rc<RefCell<R>>,
        question: Dialog,
        work: Pixels,
        theme: &Theme,
    ) -> Option<Drawn<Rc<Self>>> {
        let pair = self.pair()?;
        let focus = self.question.try_borrow().ok()?.focus;
        Some(Self::ask(
            &pair.dialog,
            receiver,
            question,
            work,
            theme,
            self.clock.clone(),
            focus,
        ))
    }
    /// A dialog over another goes and comes back with it: only the lowest one is told that the window was minimised.
    pub fn stand_on(&self, lower: &Session) {
        let hidden = lower.state.get().hidden;
        if hidden != self.state.get().hidden {
            self.notify(
                true,
                if hidden {
                    Signal::Minimise
                } else {
                    Signal::Restore
                },
            );
        }
    }
    fn pair(&self) -> Option<Rc<Modal>> {
        self.windows.borrow().clone()
    }
    pub fn input_method(&self) -> Option<car_platform::ui::ime::Session> {
        self.pair()
            .map(|p| car_platform::ui::ime::attach_dialog(p.dialog.clone()))
    }
    pub fn with_window<T>(&self, f: impl FnOnce(&Window) -> T) -> Option<T> {
        self.pair().map(|p| f(&p.dialog))
    }
    pub fn with_dialog<T>(&self, f: impl FnOnce(&mut Dialog) -> T) -> Option<T> {
        if self.state.get().ended {
            return None;
        }
        Some(f(&mut *self.question.try_borrow_mut().ok()?))
    }
    fn send(&self, event: Action) {
        transition(&self.state, &self.answer, &self.windows, event);
    }
    pub fn take(&self, id: Ticket) -> Option<Outcome> {
        if id == self.ticket {
            self.answer.take()
        } else {
            None
        }
    }
    pub fn deferred(&self) -> bool {
        self.state.get().deferred
    }
    pub fn restore(&self, tree: &Tree) -> Option<NodeId> {
        let owner = self.owner.upgrade()?;
        if !self.state.get().ended || !owner.enabled() || !owner.foreground() || !owner.visible() {
            return None;
        }
        let id = self.saved.take()?;
        super::keys::stops(tree).contains(&id).then_some(id)
    }
    pub fn show(&self) -> Drawn<()> {
        if self.state.get().visible {
            return Ok(());
        }
        self.send(Action::Open);
        if !self.state.get().hidden {
            self.reveal()?;
        }
        Ok(())
    }
    fn reveal(&self) -> Drawn<()> {
        let Some(pair) = self.pair() else {
            return Ok(());
        };
        let Some(parent) = self
            .owner
            .upgrade()
            .filter(|o| o.has_receiver() && pair.dialog.has_receiver())
        else {
            self.send(Action::Lost);
            return Ok(());
        };
        let veil = (self.cover)(&parent);
        if veil.is_none() {
            self.send(Action::VeilFailed)
        }
        pair.prepare(&parent, veil);
        // The pulse stands still while nothing of the dialog shows.
        if self.fading.get() && !pair.dialog.pulse() {
            self.fading.set(false);
        }
        let alpha = if self.fading.get() { 0 } else { 255 };
        if let Err(e) = pair.reveal(alpha) {
            self.send(Action::Lost);
            return Err(e);
        }
        if alpha != 0 && !self.notified.replace(true) {
            self.came_on.set(true);
        }
        Ok(())
    }
    pub fn take_came_on(&self) -> bool {
        self.came_on.take()
    }
    fn tick(&self) {
        let Some(pair) = self.pair() else { return };
        if !self.fading.get()
            || !self.state.get().visible
            || self.state.get().hidden
            || pair.dialog.cloaked()
        {
            return;
        }
        let first = self.first.replace(false);
        pair.dialog.flush_frame(first, false);
        let alpha = self.fade.borrow_mut().frame(self.clock.now());
        if alpha > 0 && !self.notified.replace(true) {
            self.came_on.set(true);
        }
        if pair.fade(alpha).is_err() {
            self.send(Action::Lost);
            return;
        }
        if alpha == 255 {
            self.fading.set(false);
            pair.dialog.flush_frame(false, true);
        }
    }
    fn route(&self, f: impl FnOnce(&mut Dialog) -> Option<Outcome>) {
        if self.pair().is_none_or(|p| p.dialog.held()) {
            return;
        }
        self.send(Action::Return);
        if let Some(Some(out)) = self.with_dialog(f) {
            if out == Outcome::Accept && Review::intercept(&self.review) {
                return;
            }
            self.send(match out {
                Outcome::Accept => Action::Accept,
                Outcome::Cancel => Action::Close,
            })
        }
    }
    pub fn checked(&self) -> Option<bool> {
        self.question.try_borrow().ok()?.checked()
    }
    pub fn press(&self, id: NodeId) {
        if self.pair().is_none_or(|p| p.dialog.held()) {
            return;
        }
        if self.with_dialog(|d| d.choice == Some(id)).unwrap_or(false) {
            self.with_dialog(|d| d.choose(&self.clock, !d.checked().unwrap_or(false)));
            return;
        }
        self.route(|d| d.press(id))
    }
    pub fn key(&self, k: Key) {
        self.route(|d| d.key(&self.clock, k))
    }
}
impl Observer for Session {
    fn fading(&self) -> bool {
        self.fading.get() && self.state.get().visible && !self.state.get().hidden
    }
    fn input(&self, event: &car_platform::ui::window::Event) -> bool {
        !self.queued.get() && self.dispatch(event)
    }
    fn notify(&self, owner: bool, event: Signal) {
        use Action::*;
        if self.state.get().ended {
            return;
        }
        let Some(parent) = self.owner.upgrade() else {
            self.send(OwnerClosed);
            return;
        };
        if !parent.has_receiver() {
            self.send(ReceiverGone);
            return;
        }
        let action = match event {
            Signal::Cues(show) if !owner => {
                self.with_dialog(|d| d.cues(show));
                return;
            }
            Signal::Focus(on) if !owner => {
                self.with_dialog(|d| d.activation(&self.clock, on));
                return;
            }
            Signal::Tick if !owner => {
                self.tick();
                return;
            }
            // The Dashboard queues the owner's Close too. The editor must survive
            // until that pump decides whether to discard its draft.
            Signal::Close if owner && self.queued.get() => return,
            Signal::Close if owner => OwnerClosed,
            Signal::Close => {
                self.send(if self.pair().is_some_and(|p| p.dialog.held()) {
                    Child
                } else {
                    Return
                });
                Close
            }
            Signal::Shutdown => Shutdown,
            Signal::Gone => Lost,
            Signal::ReceiverGone => ReceiverGone,
            Signal::Minimise if owner => Minimise,
            Signal::Restore if owner => Restore,
            Signal::Scale => Scale,
            Signal::Theme => ThemeChanged,
            Signal::Move if owner => Move,
            Signal::Resize if owner => Resize,
            _ => return,
        };
        let before = self.state.get();
        self.send(action);
        if before.visible && before.hidden != self.state.get().hidden {
            if before.hidden {
                let _ = self.reveal();
            } else if let Some(pair) = self.pair() {
                pair.hide();
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Review {
    Direct,
    Ready,
    Asked,
    Checking,
}
impl Review {
    fn intercept(state: &Cell<Self>) -> bool {
        if state.get() == Self::Ready {
            state.set(Self::Asked)
        }
        state.get() != Self::Direct
    }
    fn request(state: &Cell<Self>) -> bool {
        if state.get() != Self::Asked {
            return false;
        }
        state.set(Self::Checking);
        true
    }
    fn complete(state: &Cell<Self>, accepted: bool) -> bool {
        if state.get() != Self::Checking {
            return false;
        }
        state.set(Self::Ready);
        accepted
    }
}
#[test]
fn refusal_leaves_the_review_live_and_each_attempt_asks_once() {
    let r = Cell::new(Review::Direct);
    assert!(!Review::intercept(&r));
    r.set(Review::Ready);
    for accept in [false, true] {
        assert!(Review::intercept(&r));
        assert!(Review::request(&r));
        assert!(Review::intercept(&r));
        assert!(!Review::request(&r));
        assert_eq!(Review::complete(&r, accept), accept);
        assert!(!Review::complete(&r, true));
    }
}
impl Session {
    /// Ordered owners let page input precede default keys on the same loop.
    pub fn queue_input(&self) {
        self.queued.set(true)
    }
    pub fn clock(&self) -> Rc<Clock> {
        self.clock.clone()
    }
    /// Its page looks at the answer ([`Answers::Open`]). Another yes waits for that; no, Escape and the close button never.
    pub fn checking(&self) -> bool {
        matches!(self.review.get(), Review::Asked | Review::Checking)
    }
    /// The page has something to do for the dialog that is more than a change in it. The window tells it so once this
    /// pass is over, as it tells it an answer, and the dialog stays.
    pub fn call(&self) {
        self.called.set(true)
    }
    pub fn take_call(&self) -> bool {
        self.called.take() && !self.state.get().ended
    }
    pub fn requested(&self) -> bool {
        Review::request(&self.review)
    }
    pub fn reviewed(&self, accepted: bool) {
        if Review::complete(&self.review, accepted) {
            self.send(Action::Return);
            self.send(Action::Accept)
        }
    }
    pub fn dispatch(&self, event: &car_platform::ui::window::Event) -> bool {
        use car_platform::ui::window::Event;
        // A hosted button handles the key itself. Its translated character
        // must not activate it a second time (including after focus moves).
        if let Event::Key(k) = event {
            self.handled_return.set(
                k.down
                    && k.code == 13
                    && !k.held.alt
                    && !k.held.control
                    && self.question.try_borrow().is_ok_and(|d| d.own_button()),
            );
        }
        match event {
            Event::Text('\r') if self.handled_return.replace(false) => true,
            Event::Key(k)
                if !k.held.alt && !k.held.control && matches!(k.code, 9 | 13 | 27 | 32) =>
            {
                if self.question.try_borrow().is_ok_and(|d| d.page_key(*k)) {
                    return false;
                }
                self.key(*k);
                true
            }
            Event::SystemChar(c) | Event::Text(c) if !c.is_control() => {
                self.route(|d| d.character(*c, matches!(event, Event::SystemChar(_))));
                self.state.get().ended
            }
            _ => false,
        }
    }
}
