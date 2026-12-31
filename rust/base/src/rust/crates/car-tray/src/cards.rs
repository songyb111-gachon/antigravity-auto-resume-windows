//! Stack policy only. CardMotion owns time, including grace, return,
//! delayed entrance and a slide retargeted in flight.
use crate::{
    card::{Card, Screen},
    icon::Icon,
    pump::Actions,
    surfaces::Cards,
    wire::*,
    words::flag,
};
use car_machine::{caught::catch, json::Value};
use car_surface::notice_card::{self as model, CardMotion};
use car_ui::clock::Clock;
use std::time::{Duration, Instant};

pub(crate) struct Slot<T> {
    pub body: T,
    pub motion: CardMotion,
    pub edge: &'static str,
    pub seen: bool,
    pub hover: bool,
    pub size: (i64, i64),
    id: Option<Value>,
    key: String,
    pub(crate) clicked: bool,
    replaced: bool,
    pushed: bool,
}
impl<T> Slot<T> {
    pub(crate) fn new(
        body: T,
        size: (i64, i64),
        notice: &Value,
        now: f64,
        reduced: bool,
        hold: f64,
    ) -> Self {
        let hold = if flag(notice, "stays") {
            model::UNTIL_CLICKED
        } else {
            hold
        };
        Self {
            body,
            motion: CardMotion::new(now, hold, reduced, None),
            edge: "bottom",
            seen: false,
            hover: false,
            size,
            id: Some(get(notice, "id").clone()),
            key: text(notice, "key").into(),
            clicked: false,
            replaced: false,
            pushed: false,
        }
    }
    pub fn take_click(&mut self, now: f64) -> bool {
        // Retirement can precede dispatch of the last release on this card.
        if std::mem::replace(&mut self.clicked, true) {
            return false;
        }
        self.seen = true;
        let _ = self.motion.retire(now, false);
        true
    }
    fn living(&self) -> bool {
        !matches!(self.motion.phase, "exit" | "gone")
    }
    fn complete(&mut self, ok: bool, post: &mut impl FnMut(Action)) {
        if let Some(id) = self.id.take() {
            post(Action::NoticeComplete { id, shown: ok })
        }
    }
}
// A failure after insertion also has to undo a retirement or a slide
// started on behalf of the rejected notice. Never copy a native window.
fn try_admit<T>(
    slots: &mut Vec<Slot<T>>,
    new: Slot<T>,
    now: f64,
    finish: impl FnOnce(&mut [Slot<T>], f64) -> bool,
) -> Result<bool, ()> {
    let before: Vec<_> = slots
        .iter()
        .map(|s| (s.motion.clone(), s.replaced, s.pushed, s.edge))
        .collect();
    let (index, delay) = admit(slots, new, now);
    let admitted = catch(|| finish(slots, delay)).map_err(|_| ());
    if admitted != Ok(true) {
        slots.remove(index);
        for (s, saved) in slots.iter_mut().zip(before) {
            (s.motion, s.replaced, s.pushed, s.edge) = saved;
        }
    }
    admitted
}
fn admit<T>(slots: &mut Vec<Slot<T>>, mut new: Slot<T>, now: f64) -> (usize, f64) {
    let replacement = slots
        .iter()
        .position(|s| s.living() && !s.key.is_empty() && s.key == new.key);
    let delay = if let Some(i) = replacement {
        let _ = slots[i].motion.retire(now, true);
        slots[i].replaced = true;
        new.motion.delay(model::SWAP_MS);
        model::SWAP_MS
    } else {
        if slots.iter().any(Slot::living) {
            new.motion.delay(model::STACK_DELAY_MS as f64)
        }
        0.
    };
    let index = replacement.unwrap_or(0);
    slots.insert(index, new);
    for s in slots
        .iter_mut()
        .filter(|s| s.living())
        .skip(model::MAX_CARDS as usize)
    {
        let _ = s.motion.retire(now, false);
        s.pushed = true;
    }
    (index, delay)
}
fn restack<T>(slots: &mut [Slot<T>], screen: Screen, now: f64, delay: f64) {
    // No place is reserved for a departing card after this layout.
    for s in slots.iter_mut().filter(|s| s.motion.phase == "exit") {
        let _ = s.motion.retire(now, false);
    }
    let sizes: Vec<_> = slots
        .iter()
        .filter(|s| s.living())
        .map(|s| s.size)
        .collect();
    let work = screen.work.map(i64::from);
    let gap = (12. * screen.dpi / 96.).round_ties_even() as i64;
    let (places, edge) = model::stack_positions(
        &sizes,
        work,
        screen.whole.map(i64::from),
        screen.anchor.map(|a| a.map(i64::from)),
        gap,
        gap,
    );
    for (i, s) in slots.iter_mut().filter(|s| s.living()).enumerate() {
        if let Some(&(x, y)) = places.get(i) {
            if s.motion.position.is_none() {
                s.edge = edge;
            }
            if s.motion.position.as_deref() != Some(&[x, y]) {
                s.motion.move_to(now, vec![x, y], delay)
            }
        } else {
            let _ = s.motion.retire(now, false);
            s.pushed = true
        }
    }
    if let Some((_, y)) = places.first() {
        let step = model::stack_direction(edge, *y, sizes[0].1, work) * (sizes[0].1 + gap);
        for s in slots.iter_mut() {
            if !std::mem::take(&mut s.pushed) {
                continue;
            }
            if let Some(p) = s.motion.position.as_ref() {
                s.motion.move_to(now, vec![p[0], p[1] + step], 0.)
            }
        }
    }
}
fn hover<T>(slots: &mut [Slot<T>], now: f64) {
    let hovered = slots.iter().any(|s| s.hover);
    for s in slots {
        if hovered != s.motion.paused {
            let _ = s.motion.pause(now, hovered);
        }
    }
}
// A failed or gone card releases its provider and window in this pass.
// An acknowledged notice never generates a second completion, even at teardown.
fn visit<T>(
    slots: &mut Vec<Slot<T>>,
    mut present: impl FnMut(&mut Slot<T>) -> Result<(), ()>,
    mut post: impl FnMut(Action),
) {
    slots.retain_mut(|s| {
        if !s.motion.gone() && !matches!(catch(|| present(s)), Ok(Ok(()))) {
            s.complete(false, &mut post);
            return false;
        }
        if s.seen || s.motion.gone() {
            s.complete(s.seen || s.replaced, &mut post)
        }
        !s.motion.gone()
    })
}
use car_platform::ui::tray::notice::Focus;
#[derive(Default)]
struct Follow<T>(Option<(T, Duration)>);
impl<T> Follow<T> {
    fn shown(&mut self, before: Option<T>, now: Duration) {
        if let Some(before) = before {
            self.0.get_or_insert((before, now)).1 = now + Duration::from_millis(500);
        }
    }
    fn poll(
        &mut self,
        now: Duration,
        read: impl FnOnce() -> Option<T>,
        compare: impl FnOnce(T, T),
    ) -> Option<Duration> {
        let (_, due) = self.0.as_ref()?;
        if *due > now {
            return Some(*due - now);
        }
        let (before, _) = self.0.take()?;
        if let Some(after) = read() {
            compare(before, after)
        }
        None
    }
}
fn sample() -> Option<Focus> {
    catch(Focus::read).ok()
}

pub(crate) struct Stack {
    focus: Follow<Focus>,
    slots: Vec<Slot<Card>>,
    actions: Actions,
    epoch: Instant,
    screen: Option<Screen>,
    settings: Value,
}
impl Stack {
    pub fn new(actions: Actions) -> Self {
        Self {
            focus: Follow::default(),
            slots: vec![],
            actions,
            epoch: Instant::now(),
            screen: None,
            settings: Value::Null,
        }
    }
    fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64() * 1000.
    }
    fn add(&mut self, notice: &Value, icon: &Icon) -> Result<bool, ()> {
        let screen = Screen::read(icon)?;
        let card = Card::new(notice, screen, icon, self.now())?;
        if self.slots.is_empty() {
            self.screen = Some(screen);
            self.settings = icon.content.settings.clone()
        } else if self.screen != Some(screen) {
            self.screen = None
        }
        let size = card.size();
        let hold = model::hold_ms(
            &car_platform::ui::tray::notice::duration_ms().map_or(Value::Null, Value::from),
        )
        .map_err(|_| ())?;
        let now = self.now();
        let reduced = card.reduced;
        let slot = Slot::new(card, size, notice, now, reduced, hold);
        try_admit(&mut self.slots, slot, now, |slots, delay| {
            restack(slots, screen, now, delay);
            // Roll back a replacement or overflow that would discard a pending reply.
            if slots.iter().any(|s| !s.living() && s.body.awaiting_reply()) {
                return false;
            }
            hover(slots, now);
            true
        })
    }
    fn step(&mut self, clock: &Clock, icon: &Icon) -> Option<Duration> {
        if self.slots.is_empty() {
            return None;
        }
        let now = self.now();
        let mut refresh = self.settings != icon.content.settings;
        for s in &mut self.slots {
            refresh |= s.messages(&self.actions, now) || s.body.suspended()
        }
        if icon.away() {
            self.away();
            return None;
        }
        let screen = if refresh || self.screen.is_none() {
            Screen::read(icon).ok()
        } else {
            self.screen
        };
        let changed = refresh || self.screen != screen;
        self.screen = screen;
        if changed {
            self.settings = icon.content.settings.clone();
        }
        let actions = &self.actions;
        let post = |a| actions.post(a);
        if changed {
            visit(
                &mut self.slots,
                |s| {
                    let screen = screen.ok_or(())?;
                    s.body.resize(screen, icon)?;
                    s.motion.reduced = s.body.reduced;
                    s.size = s.body.size();
                    Ok(())
                },
                post,
            );
            if let Some(screen) = screen {
                restack(&mut self.slots, screen, now, 0.)
            }
        }
        hover(&mut self.slots, now);
        let mut wait = None;
        let before = self.slots.len();
        visit(
            &mut self.slots,
            |s| {
                let answer = s.present(clock, now);
                if answer.is_err() {
                    actions
                        .log
                        .write("notification card frame failed (RuntimeError)")
                }
                if let Some(d) = answer? {
                    wait = Some(wait.map_or(d, |old: Duration| old.min(d)))
                }
                Ok(())
            },
            post,
        );
        if before != self.slots.len() {
            hover(&mut self.slots, now);
            if let Some(screen) = screen {
                restack(&mut self.slots, screen, now, 0.)
            }
            if !self.slots.is_empty() {
                return Some(Duration::ZERO);
            }
        }
        wait
    }
}
impl Cards for Stack {
    fn away(&mut self) {
        self.settle();
        self.slots.retain_mut(|s| {
            s.complete(s.seen || s.replaced, &mut |a| self.actions.post(a));
            if s.body.awaiting_reply() || s.body.suspended() && s.living() {
                s.body.suspend();
                return true;
            }
            false
        });
    }
    fn snapshot(&mut self, snapshot: &Value) {
        // A start and its withdrawal can arrive between two paints.
        if get(snapshot, "power_countdown") == &Value::Bool(false) {
            let now = self.now();
            for slot in self.slots.iter_mut().filter(|s| s.key == "power_grace") {
                slot.replaced = true;
                let _ = slot.motion.retire(now, true);
            }
        }
    }
    fn settle(&mut self) {
        let now = self.now();
        for s in &mut self.slots {
            s.messages(&self.actions, now);
        }
    }
    fn show(&mut self, notice: &Value, icon: &Icon) {
        let before = sample();
        match catch(|| self.add(notice, icon)) {
            Ok(Ok(true)) => {
                self.focus.shown(before, self.epoch.elapsed());
                return;
            }
            Ok(Ok(false)) => {} // The stack is protecting an outstanding reply.
            _ => self
                .actions
                .log
                .write("notification card unavailable (RuntimeError)"),
        }
        self.actions.post(Action::NoticeComplete {
            id: get(notice, "id").clone(),
            shown: false,
        })
    }
    fn tick(&mut self, clock: &Clock, icon: &Icon) -> Option<Duration> {
        let focus = self
            .focus
            .poll(self.epoch.elapsed(), sample, |before, after| {
                if let Some(line) = before.line(&after) {
                    self.actions.log.write(line)
                }
            });
        let frame = match catch(|| self.step(clock, icon)) {
            Ok(d) => d,
            Err(_) => {
                self.actions
                    .log
                    .write("notification card message failed (RuntimeError)");
                self.clear();
                None
            }
        };
        frame.into_iter().chain(focus).min()
    }
}
impl Stack {
    fn clear(&mut self) {
        for mut s in self.slots.drain(..) {
            s.complete(s.seen || s.replaced, &mut |a| self.actions.post(a))
        }
    }
}
impl Drop for Stack {
    fn drop(&mut self) {
        self.clear()
    }
}
#[cfg(test)]
mod tests;
