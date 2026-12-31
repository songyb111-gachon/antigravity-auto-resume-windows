//! HostSurfaces and TrayIcon.
//! Neither the icon nor an individual view runs a second event loop.
#[cfg(test)]
use crate::stage::desktop;
use crate::{
    icon::{self, Content, Icon, Input},
    menu,
    menu_window::{self, MenuWindow, Outcome},
    paint,
    pump::Actions,
    tip_card::Tip,
    wire::{Action, Surfaces},
    words,
};
use car_machine::{caught::catch, json::Value};
#[cfg(not(test))]
use car_platform::ui::desktop;
use car_platform::ui::{Drawn, Pixels, tray::Message};
use car_ui::{
    clock::{Clock, Motion},
    theme::Appearance,
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Select { keyboard: bool },
    Show,
    Double,
}

pub trait Popup {
    fn visible(&self) -> bool;
    fn pending(&self) -> bool;
    fn attention(&self) -> bool;
    fn open(&mut self, why: Open, anchor: Option<Pixels>) -> Drawn<()>;
    fn hide(&mut self);
    /// What the person had pressed in it before the icon was pressed. It comes first, as it was first.
    fn settle(&mut self, clock: &Clock, icon: &Icon);
    fn strings(&mut self, c: &Content);
    fn snapshot(&mut self, view: &Value);
    fn settings(&mut self, settings: &Value);
    fn tick(&mut self, clock: &Clock, icon: &Icon) -> Drawn<(Option<Duration>, bool)>;
    fn openings(&self) -> u64;
}
pub trait Cards {
    fn away(&mut self) {}
    fn snapshot(&mut self, _: &Value) {}
    fn settle(&mut self) {}
    fn show(&mut self, notice: &Value, icon: &Icon);
    fn tick(&mut self, clock: &Clock, icon: &Icon) -> Option<Duration>;
}
/// The popup and the cards a watcher's host has.
pub struct Live;
impl Factory for Live {
    fn popup(&self, c: &Content, a: Actions) -> Drawn<Box<dyn Popup>> {
        Ok(Box::new(crate::popup::Window::new(c, a)))
    }
    fn cards(&self, _: &Content, actions: Actions) -> Drawn<Box<dyn Cards>> {
        Ok(Box::new(crate::cards::Stack::new(actions)))
    }
}
pub trait Factory {
    fn popup(&self, content: &Content, actions: Actions) -> Drawn<Box<dyn Popup>>;
    fn cards(&self, content: &Content, actions: Actions) -> Drawn<Box<dyn Cards>>;
}
#[derive(Default)]
struct Views {
    popup: Option<Box<dyn Popup>>,
    last: Option<Value>,
    broken: bool,
    want_seen: bool,
    through: Option<f64>,
    presented: bool,
    /// What failed last, of what the frame on the screen shows.
    drawn: Option<f64>,
}
impl Views {
    fn acknowledge(&mut self, presented: bool) -> bool {
        presented && std::mem::take(&mut self.want_seen)
    }
    fn frame(
        &mut self,
        tick: impl FnOnce(&mut dyn Popup) -> Drawn<(Option<Duration>, bool)>,
    ) -> Result<(Option<Duration>, bool), ()> {
        let Some(p) = self.popup.as_mut() else {
            return Ok((None, false));
        };
        match catch(|| tick(&mut **p)) {
            Ok(Ok((wait, painted))) => {
                self.presented = painted && p.visible();
                if !p.visible() && !p.pending() {
                    self.want_seen = false;
                }
                Ok((wait, self.acknowledge(painted)))
            }
            _ => {
                self.broken = true;
                self.popup = None;
                self.want_seen = false;
                Err(())
            }
        }
    }
    fn visible(&self) -> bool {
        self.popup.as_ref().is_some_and(|p| p.visible())
    }
    fn attention(&self) -> bool {
        self.popup
            .as_ref()
            .is_some_and(|p| p.visible() && p.attention())
    }
    fn hide(&mut self) {
        self.presented = false;
        self.want_seen = false;
        if let Some(p) = &mut self.popup {
            p.hide()
        }
    }
    fn snapshot(&mut self, view: &Value) {
        if view == &Value::Null {
            return;
        }
        self.last = Some(view.clone());
        if let Some(p) = &mut self.popup {
            p.snapshot(view)
        }
    }
    fn open(
        &mut self,
        why: Open,
        anchor: Option<Pixels>,
        make: impl FnOnce() -> Drawn<Box<dyn Popup>>,
    ) -> Drawn<()> {
        if self.popup.is_none() {
            let mut p = make()?;
            if let Some(last) = &self.last {
                p.snapshot(last)
            }
            self.popup = Some(p)
        }
        self.popup
            .as_mut()
            .expect("created popup")
            .open(why, anchor)
    }
}
#[derive(Default)]
pub(crate) struct Life {
    started: bool,
    closed: bool,
}
impl Life {
    pub(crate) fn begin(&mut self) -> bool {
        !std::mem::replace(&mut self.started, true)
    }
    pub(crate) fn end(&mut self) -> bool {
        self.started && !std::mem::replace(&mut self.closed, true)
    }
}
pub struct Host {
    actions: Actions,
    life: Life,
    factory: Option<Box<dyn Factory>>,
    clock: Clock,
    epoch: Instant,
    tip: Option<Tip>,
    menu: Option<MenuWindow>,
    native: Option<menu_window::Native>,
    paused: bool,
    menu_replies: Vec<std::sync::mpsc::Receiver<Value>>,
    power_nonce: Value,
    menu_broken: bool,
    dark: Option<bool>,
    theming: bool,
    views: Views,
    cards: Option<Box<dyn Cards>>,
    icon: Option<Icon>,
}
fn dismiss_menu<M>(
    old: &mut Option<M>,
    finish: impl FnOnce(&mut M) -> Option<Outcome>,
) -> Option<Outcome> {
    old.take().as_mut().and_then(finish)
}
impl Host {
    pub fn new(actions: Actions) -> Self {
        Self {
            actions,
            life: Life::default(),
            factory: None,
            clock: Clock::new(Motion::All),
            epoch: Instant::now(),
            tip: None,
            menu: None,
            native: None,
            paused: false,
            menu_replies: Vec::new(),
            power_nonce: Value::Null,
            menu_broken: false,
            dark: None,
            theming: true,
            views: Views::default(),
            cards: None,
            icon: None,
        }
    }
    pub fn with(mut self, views: Box<dyn Factory>) -> Self {
        self.factory = Some(views);
        self
    }
    fn can_open(&self) -> bool {
        self.factory.is_some() && !self.views.broken
    }
    fn open(&mut self, why: Open) {
        self.tip = None;
        if !self.can_open() {
            if why == Open::Double {
                self.act(1)
            }
            return;
        }
        // Saver can change between the second tick and a click.
        if let Some(icon) = &self.icon {
            icon.ask_again()
        }
        self.motion();
        self.settle();
        let was_presented = self.views.visible() && self.views.presented;
        let (Some(icon), Some(factory)) = (&mut self.icon, &self.factory) else {
            return;
        };
        let result = catch(|| {
            self.views.open(why, icon.rect(), || {
                factory.popup(&icon.content, self.actions.clone())
            })
        });
        let shown =
            |p: &Option<Box<dyn Popup>>| p.as_ref().is_some_and(|p| p.visible() || p.pending());
        if !matches!(result, Ok(Ok(()))) {
            self.views.broken = true;
            self.views.popup = None;
            self.actions
                .log
                .write("tray popup unavailable (RuntimeError)");
        } else if why != Open::Double {
            // Seen once it stands on the screen; the click that closes it has seen it there.
            self.views.through = icon.through;
            self.views.want_seen = icon.unseen() && shown(&self.views.popup);
            if was_presented
                && icon.unseen()
                && !self.views.want_seen
                && let Some(at) = self.views.drawn
            {
                self.actions.post(Action::FailureSeen(at));
                icon.refresh(self.views.attention())
            }
        }
        if !self.views.visible() || self.views.popup.as_ref().is_some_and(|p| p.pending()) {
            self.views.presented = false;
        }
    }
    fn settle(&mut self) {
        if let (Some(p), Some(icon)) = (&mut self.views.popup, &self.icon) {
            let _ = catch(|| p.settle(&self.clock, icon));
        }
    }
    fn act(&mut self, id: u32) {
        if id == 6 {
            self.open(Open::Show)
        } else if let Some(a) = menu::action(id, self.paused, &self.power_nonce) {
            if matches!(a, Action::Toggle(_) | Action::DisarmPower(_)) {
                let (tx, rx) = std::sync::mpsc::channel();
                self.menu_replies.push(rx);
                self.actions.ask(a, move |answer| {
                    let _ = tx.send(answer);
                });
            } else {
                self.actions.post(a)
            }
        }
    }
    fn menu(&mut self) {
        self.native = None;
        self.tip = None;
        if let Some(Outcome::Chosen(id)) = dismiss_menu(&mut self.menu, |m| {
            let _ = catch(|| m.tick(&self.clock));
            m.take()
        }) {
            self.act(id)
        }
        self.settle();
        self.views.hide();
        let Some(icon) = &self.icon else { return };
        let view = icon.shown();
        self.paused = words::paused(&view);
        self.power_nonce = crate::wire::get(&view, "power_nonce").clone();
        let c = &icon.content;
        if self.theming {
            let dark = matches!(paint::appearance(&c.settings), Appearance::Dark);
            if self.dark != Some(dark) {
                self.theming = icon.tray.prefer_dark(dark);
                self.dark = Some(dark)
            }
        }
        let entries = menu::items(&view, &c.catalog, icon::now(), true, self.can_open());
        let at = paint::pointer();
        if !self.menu_broken {
            match catch(|| MenuWindow::open(entries.clone(), c, at, false, &self.clock)) {
                Ok(Ok(m)) => {
                    self.menu = Some(m);
                    return;
                }
                Ok(Err(e)) if e.step == "SetForegroundWindow" => {}
                _ => {
                    self.menu_broken = true;
                    self.actions
                        .log
                        .write("tray menu drawn unavailable (RuntimeError)")
                }
            }
        }
        self.native = menu_window::Native::open(&entries, at, None, &self.actions);
    }
    fn input(&mut self, input: Input) {
        match input {
            Input::Select(keyboard) => self.open(Open::Select { keyboard }),
            Input::Double => self.open(Open::Double),
            Input::Menu => self.menu(),
            Input::Tip(point) => {
                if self.native.is_some()
                    || self.views.visible()
                    || self.menu.as_ref().is_some_and(MenuWindow::visible)
                {
                    return;
                }
                if let Some(icon) = &mut self.icon {
                    self.tip = None;
                    match catch(|| Tip::show(icon, point, &self.clock)) {
                        Ok(Ok(t)) => self.tip = Some(t),
                        _ => icon.tip_failed(),
                    }
                }
            }
            Input::Hide(true) => self.tip = None,
            Input::Hide(false) => {
                if let Some(t) = &mut self.tip {
                    t.hide(&self.clock)
                }
            }
            Input::Restart => {
                self.tip = None;
                self.native = None;
                self.settle();
                self.views.hide();
                if let Some(icon) = &mut self.icon {
                    icon.add()
                }
            }
            Input::Close => self.close(),
            Input::Move => {}
        }
    }
    fn motion(&self) {
        if let Some(icon) = &self.icon {
            self.clock
                .set_motion(if icon.content.reduced() || desktop::contrast().is_some() {
                    Motion::Nothing
                } else if icon.held() {
                    Motion::OnceOnly
                } else {
                    Motion::All
                })
        }
    }
    fn menu_results(&mut self) {
        let mut failed = false;
        self.menu_replies.retain(|rx| match rx.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            result => {
                failed |= !result.is_ok_and(|r| words::flag(&r, "ok"));
                false
            }
        });
        if !failed {
            return;
        }
        let Some(icon) = &self.icon else { return };
        if !icon.enabled() {
            return;
        }
        let line = crate::wire::get(&icon.content.catalog, "action.failed").clone();
        if !self.views.visible() {
            self.open(Open::Show);
            self.views.want_seen = false;
        }
        if let Some(p) = &mut self.views.popup {
            let mut field = self.views.last.clone().unwrap_or_else(|| {
                crate::wire::object([
                    ("read", true.into()),
                    ("view", Value::Object(Default::default())),
                ])
            });
            let mut view = match crate::wire::get(&field, "view") {
                Value::Object(view) => view.clone(),
                _ => Default::default(),
            };
            // The old snapshot's deadline belongs to its previous notice.
            view.shift_remove("notice_until");
            view.insert("notice".into(), line);
            crate::plan::set(&mut field, "view", Value::Object(view));
            p.snapshot(&field);
        }
    }
    fn messages(&mut self) {
        self.menu_results();
        if let Some(chosen) = self.native.as_ref().and_then(menu_window::Native::poll) {
            self.native = None;
            if let Some(id) = chosen {
                self.act(id)
            }
        }
        let Some(icon) = &mut self.icon else { return };
        icon.built(self.views.attention());
        let messages = icon.tray.take();
        for message in messages {
            let Some(icon) = &mut self.icon else { break };
            let input = icon.message(message, self.views.attention());
            if matches!(message, Message::Session(_))
                && icon.away()
                && let Some(cards) = &mut self.cards
            {
                cards.away();
            }
            if matches!(message, Message::Timer(1) | Message::Session(_)) {
                self.motion()
            }
            if let Some(input) = input {
                self.input(input)
            }
        }
    }
    fn draw(&mut self) -> Option<Duration> {
        let mut wait = None;
        let mut ask = |next: Option<Duration>| wait = wait.into_iter().chain(next).min();
        if let Some(m) = &mut self.menu {
            match catch(|| m.tick(&self.clock)) {
                Ok(Ok(t)) => {
                    ask(t);
                    let result = m.take();
                    if m.done() {
                        self.menu = None
                    }
                    if let Some(Outcome::Chosen(id)) = result {
                        self.act(id)
                    }
                }
                _ => {
                    self.menu = None;
                    self.menu_broken = true;
                    self.actions
                        .log
                        .write("tray menu drawn unavailable (RuntimeError)")
                }
            }
        }
        if let Some(i) = &mut self.icon {
            if let Some(t) = &mut self.tip {
                match catch(|| t.tick(i, &self.clock)) {
                    Ok(Ok(d)) => {
                        ask(d);
                        if t.done() {
                            self.tip = None
                        }
                    }
                    _ => {
                        self.tip = None;
                        i.tip_failed()
                    }
                }
            }
            match self.views.frame(|p| p.tick(&self.clock, i)) {
                Ok((wait, seen)) => {
                    ask(wait);
                    if self.views.presented {
                        self.views.drawn = i.through
                    }
                    if seen
                        && i.unseen()
                        && let Some(at) = self.views.through
                    {
                        self.actions.post(Action::FailureSeen(at));
                        i.refresh(self.views.attention());
                    }
                }
                Err(()) => self
                    .actions
                    .log
                    .write("tray popup unavailable (RuntimeError)"),
            }
            if let Some(c) = &mut self.cards {
                ask(c.tick(&self.clock, i))
            }
        }
        wait
    }
}
impl Surfaces for Host {
    fn start(&mut self, event: &Value) {
        if !self.life.begin() {
            return;
        }
        let Ok(Some(icon)) = catch(|| Icon::create(event, self.actions.clone())) else {
            self.actions.log.write("tray unavailable (RuntimeError)");
            return;
        };
        if let Some(factory) = &self.factory {
            if let Ok(Ok(cards)) = catch(|| factory.cards(&icon.content, self.actions.clone())) {
                self.cards = Some(cards);
            } else {
                self.actions
                    .log
                    .write("notification card unavailable (RuntimeError)")
            }
        }
        self.icon = Some(icon);
        self.motion();
        self.actions.acknowledge(
            self.cards.is_some().then_some(Action::CardsAttached),
            Action::TrayStarted,
        )
    }
    fn snapshot(&mut self, s: &Value, popup: &Value) {
        if let Some(i) = &mut self.icon {
            i.content.snapshot = s.clone();
            if let Some(cards) = &mut self.cards {
                cards.snapshot(s);
            }
            self.views.snapshot(popup)
        }
    }
    fn strings(&mut self, event: &Value) {
        if let Some(i) = &mut self.icon {
            i.strings(event);
            if let Some(p) = &mut self.views.popup {
                p.strings(&i.content)
            }
        }
    }
    fn settings(&mut self, settings: &Value) {
        if let Some(i) = &mut self.icon {
            i.set_settings(settings);
            if !i.enabled() {
                self.tip = None;
                self.menu = None;
                self.native = None;
                self.views.hide();
            }
            self.motion();
            if let Some(m) = &mut self.menu {
                m.follow_settings(settings)
            }
            if let Some(t) = &mut self.tip {
                t.follow_settings()
            }
            if let Some(p) = &mut self.views.popup {
                p.settings(settings)
            }
        }
    }
    fn paint_cards(&mut self) {
        if let (Some(cards), Some(icon)) = (&mut self.cards, &self.icon) {
            self.clock.tick(self.epoch.elapsed());
            cards.tick(&self.clock, icon);
        }
    }
    fn notice(&mut self, notice: &Value) {
        if let (Some(c), Some(icon)) = (&mut self.cards, &self.icon) {
            c.show(notice, icon)
        }
    }
    fn close(&mut self) {
        if !self.life.end() {
            return;
        }
        if let car_platform::ui::r#loop::Going::Over(code) = car_platform::ui::r#loop::pump_tray() {
            car_platform::ui::r#loop::stop(code);
        }
        self.settle();
        if let Some(cards) = &mut self.cards {
            let _ = catch(|| cards.settle());
        }
        if let Some(Some(id)) = self.native.as_ref().and_then(menu_window::Native::poll) {
            self.act(id)
        }
        if let Some(Outcome::Chosen(id)) = dismiss_menu(&mut self.menu, |m| {
            let _ = catch(|| m.tick(&self.clock));
            m.take()
        }) {
            self.act(id)
        }
        let detached = self.cards.is_some().then_some(Action::CardsDetached);
        if let Some(cards) = self.cards.take()
            && catch(|| drop(cards)).is_err()
        {
            self.actions
                .log
                .write("notification card cleanup failed (RuntimeError)")
        }
        self.menu = None;
        self.native = None;
        self.tip = None;
        if let Some(p) = self.views.popup.take()
            && catch(|| drop(p)).is_err()
        {
            self.actions
                .log
                .write("tray popup cleanup failed (RuntimeError)")
        }
        self.icon = None;
        self.actions.acknowledge(detached, Action::Closed)
    }
    fn openings(&self) -> u64 {
        self.views.popup.as_ref().map_or(0, |p| p.openings())
    }
    fn tick(&mut self) -> Option<Duration> {
        self.clock.tick(self.epoch.elapsed());
        self.messages();
        self.draw()
    }
}
#[cfg(test)]
mod tests;
