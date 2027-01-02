//! The shell callbacks and motion clock of TrayIcon.cs. Timers 1, 2 and 3
//! keep the second, the current frame cadence and the hover probe separate.
#[cfg(test)]
use crate::stage::{Image, Placement, Tray, desktop, presence};
use crate::{
    pump::Actions,
    wire::{get, text},
    words::{self, Parts},
};
use car_brand::tray_motion::*;
use car_machine::{
    caught::catch,
    json::{Str, Value},
};
use car_platform::ui::{
    Pixels,
    dpi::PerMonitor,
    tray::{Change, Message},
};
#[cfg(not(test))]
use car_platform::{
    presence,
    ui::{
        desktop,
        taskbar::Icon as Image,
        tray::{Placement, Tray},
    },
};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant, SystemTime},
};
const SECOND: usize = 1;
const FRAME: usize = 2;
const PROBE: usize = 3;
pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
pub fn day() -> Option<&'static str> {
    let (y, m, d) = desktop::today();
    car_brand::days::day_look(y, m, d)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Select(bool),
    Double,
    Menu,
    Tip((i32, i32)),
    Hide(bool),
    Move,
    Restart,
    Close,
}
pub fn callback(v4: bool, note: u16, point: (i32, i32)) -> Option<Input> {
    Some(match (v4, note) {
        (true, 0x406) => Input::Tip(point),
        (true, 0x407) => Input::Hide(false),
        (true, 0x200) => Input::Move,
        (true, 0x201 | 0x204) => Input::Hide(true),
        (true, 0x400) | (false, 0x202) => Input::Select(false),
        (true, 0x401) => Input::Select(true),
        (_, 0x203) => Input::Double,
        (_, 0x7b) | (false, 0x205) => Input::Menu,
        _ => return None,
    })
}
#[derive(Default)]
struct Hover {
    heard: bool,
    last: Option<Instant>,
    silent: u8,
    fallback: bool,
    broken: bool,
}
impl Hover {
    fn custom(&self, v4: bool) -> bool {
        v4 && !self.broken && !self.fallback
    }
    fn moved(&mut self, v4: bool, now: Instant) -> bool {
        self.custom(v4) && !self.heard && self.last.replace(now).is_none()
    }
    fn probe(&mut self, now: Instant, over: bool) -> bool {
        let Some(last) = self.last.take() else {
            return false;
        };
        if self.heard || self.broken || (!over && now.duration_since(last).as_secs_f64() >= 1.) {
            return false;
        }
        self.silent += 1;
        self.fallback = self.silent >= 2;
        self.fallback
    }
    fn opened(&mut self) -> bool {
        self.last = None;
        self.silent = 0;
        self.heard = true;
        std::mem::take(&mut self.fallback)
    }
}
#[derive(Default)]
struct Session {
    locked: bool,
    away: bool,
}
impl Session {
    fn update(&mut self, change: usize) -> bool {
        match change {
            7 => self.locked = true,
            8 => self.locked = false,
            2 | 4 => self.away = true,
            1 | 3 => self.away = false,
            _ => return false,
        }
        true
    }
    fn held(&self) -> bool {
        self.locked || self.away
    }
}
include!("icon/frames.rs");
fn register(mut notify: impl FnMut(Change, bool) -> bool, hover: &Hover, old: bool) -> bool {
    if !notify(Change::Add, !hover.custom(old)) {
        return false;
    }
    let v4 = notify(Change::Version, false);
    if hover.custom(v4) || hover.custom(old) {
        notify(Change::Modify, !hover.custom(v4));
    }
    v4
}
pub(crate) fn recorded_add(label: &str, calls: &mut Vec<Value>) {
    register(
        |op, system| {
            calls.push(op.recorded(label, system).into());
            true
        },
        &Hover::default(),
        false,
    );
}
pub struct Icon {
    pub tray: Tray,
    pub content: Content,
    actions: Actions,
    version4: bool,
    /// The shell took the last change. Whether the icon is there where it did not, only the next answer tells.
    registered: bool,
    retry_delete: bool,
    hover: Hover,
    session: Session,
    ambient: std::cell::RefCell<car_ui::still::Ambient>,
    motion: Motion,
    placement: Placement,
    epoch: Instant,
    last: String,
    failed: bool,
    unconfirmed: bool,
    pub through: Option<f64>,
}
impl Icon {
    pub fn create(e: &Value, actions: Actions) -> Option<Self> {
        let tray = Tray::new(Path::new(text(e, "icon"))).ok()?;
        tray.on_session_end(actions.session_end());
        let mut this = Self {
            tray,
            actions,
            content: Content::new(e),
            version4: false,
            registered: false,
            retry_delete: false,
            hover: Hover::default(),
            session: Session::default(),
            ambient: Default::default(),
            motion: Motion::default(),
            placement: Placement::default(),
            epoch: Instant::now(),
            last: String::new(),
            failed: false,
            unconfirmed: false,
            through: None,
        };
        this.add();
        this.tray.timer(SECOND, Some(1000));
        if let Some(size) = this.tray.frame_size() {
            this.motion.build(
                size,
                if desktop::contrast().is_some() {
                    None
                } else {
                    day()
                },
                &this.actions,
            );
        }
        Some(this)
    }
    pub fn shown(&self) -> Value {
        self.content.shown(self.failed, self.unconfirmed)
    }
    pub fn parts(&self) -> Parts {
        words::parts(
            &self.shown(),
            &self.content.catalog,
            now(),
            &self.content.edition,
        )
    }
    pub fn unseen(&self) -> bool {
        self.failed || self.unconfirmed
    }
    pub fn held(&self) -> bool {
        let mut ambient = self.ambient.borrow_mut();
        self.session.held() || ambient.still(self.epoch.elapsed(), presence::still)
    }
    /// Something opens now, and is not to start on an answer a second old.
    pub fn ask_again(&self) {
        self.ambient.borrow_mut().again()
    }
    pub fn rect(&self) -> Option<Pixels> {
        self.tray.rect()
    }
    pub fn strings(&mut self, e: &Value) {
        self.content.strings(e);
        self.last.clear()
    }
    pub fn enabled(&self) -> bool {
        get(&self.content.settings, "show_tray") != &Value::Bool(false)
    }
    pub fn set_settings(&mut self, settings: &Value) {
        let was = self.enabled();
        self.content.settings = settings.clone();
        if self.enabled() != was {
            if was {
                self.retry_delete = !self.tray.notify(Change::Delete, "", false) && self.registered;
                self.tray.timer(PROBE, None);
                self.record(false, "");
            } else {
                self.retry_delete = false;
                self.add();
                self.refresh(false);
            }
        }
    }
    pub fn add(&mut self) {
        let tip = self.parts().tooltip();
        let (mut added, mut applied) = (false, false);
        let version4 = register(
            |change, system| {
                let ok = self.tray.notify(change, &tip, system);
                match change {
                    Change::Version => {}
                    Change::Add => (added, applied) = (ok, ok),
                    _ => applied = ok,
                }
                ok
            },
            &self.hover,
            self.version4,
        );
        // Not added, it may stand as it was: in the version of that time.
        if added {
            self.version4 = version4
        }
        self.record(applied, &tip);
    }
    /// What the shell said to the last change of the icon and its words. Refused, its picture rests until one is taken.
    fn record(&mut self, ok: bool, tip: &str) {
        self.registered = ok;
        if ok {
            tip.clone_into(&mut self.last)
        } else {
            self.motion.key = None;
            self.motion.pace = None;
            self.tray.timer(FRAME, None);
        }
    }
    fn modify(&mut self) {
        let tip = self.parts().tooltip();
        let ok = self
            .tray
            .notify(Change::Modify, &tip, !self.hover.custom(self.version4));
        self.record(ok, &tip);
    }
    pub fn tip_failed(&mut self) {
        self.hover.broken = true;
        self.actions
            .log
            .write("tray tip card unavailable (RuntimeError)");
        self.modify();
    }
    pub fn refresh(&mut self, attention: bool) {
        if !self.enabled() {
            return;
        }
        (self.failed, self.unconfirmed) = self.content.alerts();
        let marks = get(&self.content.snapshot, "failures");
        self.through = [
            (self.failed, "failed_at"),
            (self.unconfirmed, "unconfirmed_at"),
        ]
        .into_iter()
        .filter(|(shown, _)| *shown)
        .filter_map(|(_, key)| crate::wire::number(get(marks, key)))
        .reduce(f64::max);
        let shown = self.shown();
        let contrast = desktop::contrast().is_some();
        let look = if contrast { None } else { day() };
        if self.motion.needs_build(Instant::now(), look)
            && let Some(size) = self.tray.frame_size()
        {
            self.motion.build(size, look, &self.actions)
        }
        if self.motion.frames.is_some() {
            self.motion.state = ICON_FOR_LIGHT
                .at(words::light(&shown, now(), attention))
                .s();
            self.motion.moving = icon_frame_ms(Some(self.motion.state), 0., false, 1)
                .ok()
                .flatten()
                .is_some()
                && self.motion.retry.is_none()
                // The soak's light moves whoever is there: it is the frames that are measured.
                && (cfg!(feature = "soak")
                    || icon_motion_allowed(
                        self.content.reduced(),
                        contrast,
                        self.held(),
                        false,
                        false,
                        true,
                    ) && !self.placement.hidden()
                        && self.rect().is_some());
        }
        self.paint(true);
    }
    fn paint(&mut self, refresh: bool) {
        // After a refusal each refresh changes the icon with its picture first, and adds it only where that is refused too:
        // the shell refuses to add one that is there, and to change one that is not.
        let again = !self.registered;
        if again && !refresh {
            return;
        }
        let ms = self.epoch.elapsed().as_secs_f64() * 1000.;
        let next = match self.motion.pixels(ms) {
            Ok(frame) => {
                if frame.is_some() && self.motion.retry.is_none() {
                    self.motion.failures = 0;
                }
                frame.map(Some)
            }
            Err(e) => {
                self.motion.frames = None;
                self.motion.key = None;
                self.motion.pace = None;
                self.motion
                    .back_off(&self.actions, format!("tray motion failed ({e})"));
                self.tray.timer(FRAME, None);
                Some(None)
            }
        };
        let system = !self.hover.custom(self.version4);
        if refresh {
            let tip = self.parts().tooltip();
            let ok = if let Some(frame) = next {
                self.tray.replace(frame, Change::Modify, &tip, system)
            } else if again || self.last != tip {
                self.tray.notify(Change::Modify, &tip, system)
            } else {
                true
            };
            self.record(ok, &tip);
            if !ok {
                if again {
                    self.add();
                    if self.registered {
                        self.paint(true);
                    }
                }
                return;
            }
        } else if let Some(frame) = next
            && !self.tray.replace(frame, Change::Frame, "", false)
        {
            self.motion.key = None;
        }
        let pace = self
            .motion
            .frames
            .as_ref()
            .and_then(|f| {
                icon_frame_ms(Some(self.motion.state), ms, !self.motion.moving, f.fine)
                    .ok()
                    .flatten()
            })
            .map(|ms| ms as u32);
        if pace != self.motion.pace {
            self.tray.timer(FRAME, pace);
            self.motion.pace = pace
        }
    }
    pub fn built(&mut self, attention: bool) {
        let Some(rx) = &self.motion.pending else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("RuntimeError"),
        };
        self.motion.pending = None;
        match result {
            Ok(Built { frames, slow }) => {
                self.motion.frames = Some(frames);
                self.motion.key = None;
                self.motion.retry = None;
                if slow {
                    self.motion.back_off(
                        &self.actions,
                        "tray motion unavailable (over its time budget)".into(),
                    );
                }
            }
            Err(reason) => {
                self.motion
                    .back_off(&self.actions, format!("tray motion unavailable ({reason})"));
            }
        }
        self.refresh(attention);
    }
    pub(crate) fn away(&self) -> bool {
        self.session.held()
    }
    pub fn message(&mut self, message: Message, attention: bool) -> Option<Input> {
        if !self.enabled() && !matches!(message, Message::Close | Message::Session(_)) {
            match message {
                Message::Timer(SECOND) if self.retry_delete => {
                    self.retry_delete = !self.tray.notify(Change::Delete, "", false);
                }
                Message::Restart => self.retry_delete = false,
                _ => {}
            }
            return None;
        }
        match message {
            Message::Callback { note, point } => match callback(self.version4, note, point)? {
                Input::Move => {
                    if self.hover.moved(self.version4, Instant::now()) {
                        self.tray.timer(PROBE, Some(2000))
                    }
                }
                event @ Input::Tip(_) => {
                    self.tray.timer(PROBE, None);
                    if self.hover.opened() {
                        self.modify()
                    }
                    if !self.hover.broken {
                        return Some(event);
                    }
                }
                other => return Some(other),
            },
            Message::Restart => return Some(Input::Restart),
            Message::Timer(PROBE) => {
                self.tray.timer(PROBE, None);
                let _dpi = PerMonitor::enter();
                let p = desktop::pointer();
                let over = self.rect().is_some_and(|r| {
                    r.x <= p.x && p.x < r.x + r.w && r.y <= p.y && p.y < r.y + r.h
                });
                if self.hover.probe(Instant::now(), over) {
                    self.actions.log.write("tray tip card waits: no hover word from the shell, Windows' tooltip meanwhile");
                    self.modify();
                }
            }
            Message::Timer(FRAME) => self.paint(false),
            Message::Timer(_) => self.refresh(attention),
            Message::Frames => self.built(attention),
            Message::Session(n) => {
                if self.session.update(n) {
                    self.ask_again();
                    self.refresh(attention);
                    if self.session.held() {
                        return Some(Input::Hide(true));
                    }
                }
            }
            Message::Close => return Some(Input::Close),
        }
        None
    }
}
#[cfg(test)]
mod tests;
