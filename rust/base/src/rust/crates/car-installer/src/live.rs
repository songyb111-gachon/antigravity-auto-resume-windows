//! The setup window at work: a program of its own (`present`), or over the Dashboard, whose loop turns it (`Live`).
use crate::{
    Flow, Shortcut,
    carrier::{self, Carried},
    dashboard,
    input::Response,
    look::{self, Look},
    native::Native,
    runner::{Delivery, Run},
    window::{Action, Close, Effect, Window},
};
use car_platform::{
    cmdline, kernel,
    ui::{
        Drawn, desktop,
        dpi::PerMonitor,
        installer,
        r#loop::{self as events, Going, Until},
        peer,
        screen::{Monitor, Screens},
        taskbar,
        window::{
            Event, Id, Receiver, Show, Window as Handle,
            modal::{Observer, Signal},
        },
    },
};
use car_ui::{clock::Pace, edit::Clicks, scroll::Wheel};
use std::{
    cell::RefCell,
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};

mod launch;
#[cfg(test)]
use launch::relaunch;
pub use launch::setup;

#[derive(Default)]
struct Mail(VecDeque<Event>);
impl Receiver for Mail {
    fn event(&mut self, _: Id, event: Event) {
        self.0.push_back(event)
    }
}

#[derive(Default)]
struct Parent(RefCell<VecDeque<Close>>);
impl Observer for Parent {
    fn notify(&self, _: bool, event: Signal) {
        match event {
            Signal::Shutdown => self.0.borrow_mut().push_back(Close::Shutdown),
            Signal::Gone | Signal::ReceiverGone | Signal::Close => {
                self.0.borrow_mut().push_back(Close::Owner)
            }
            _ => {}
        }
    }
    fn input(&self, _: &Event) -> bool {
        false
    }
    fn fading(&self) -> bool {
        false
    }
}

enum Message {
    Tell(Delivery),
    Notes(Option<String>, mpsc::Sender<bool>),
    Changed(i32, String),
}

/// Work owns no UI object. Questions wait on the worker, never on the window.
pub struct Updates(mpsc::Sender<Message>);
impl Updates {
    pub fn tell(&self, d: Delivery) {
        let _ = self.0.send(Message::Tell(d));
    }
    pub fn line(&self, s: &str) {
        self.tell(Delivery::Line(s.into()))
    }
    pub fn ask(&self, notes: Option<String>) -> bool {
        let (send, receive) = mpsc::channel();
        self.0.send(Message::Notes(notes, send)).is_ok() && receive.recv() == Ok(true)
    }
}

mod delivery;
use delivery::Target;
#[cfg(test)]
mod visibility;
#[derive(Default)]
struct Follow {
    last: Option<Duration>,
    alone: Option<Duration>,
    aside: bool,
}
impl Follow {
    fn consider(&mut self, now: Duration, found: bool, running: bool) -> Option<bool> {
        if !running || found {
            self.alone = None
        } else if self.aside
            && now.saturating_sub(*self.alone.get_or_insert(now)) < Duration::from_secs(10)
        {
            return None;
        }
        let hide = running && found;
        if self.aside == hide {
            return None;
        }
        self.aside = hide;
        Some(hide)
    }
    fn restore(&self, w: &Window, hidden: bool) -> Option<bool> {
        (!w.closed).then_some(w.modal && !self.aside && hidden)
    }
    fn tick(&mut self, n: &Native, now: Duration) {
        let s = n.scene.borrow();
        let Some(restore) = self.restore(&s.window, !n.handle.is_shown()) else {
            return;
        };
        if restore {
            drop(s);
            n.handle.show(Show::Beside);
            return;
        }
        let Some(folder) = &s.window.notices.handed_to else {
            return;
        };
        let running = s.window.running();
        if running
            && self
                .last
                .is_some_and(|t| now.saturating_sub(t) < Duration::from_millis(250))
        {
            return;
        }
        self.last = Some(now);
        let next = running
            .then(|| peer::shown_from(folder, dashboard::PROGRAM))
            .flatten();
        drop(s);
        match self.consider(now, next.is_some(), running) {
            Some(true) => {
                if let Some(handle) = next {
                    n.handle.hand_front(handle)
                }
                n.handle.show(Show::Hidden)
            }
            Some(false) => n.handle.show(Show::Beside),
            None => {}
        }
    }
}

type Work = Box<dyn FnOnce(Flow, &Updates) -> i32 + Send>;
struct Session {
    worker: Option<std::thread::JoinHandle<i32>>,
    changing: Option<std::thread::JoinHandle<()>>,
    task: Option<Work>,
    retry: Option<Box<dyn Fn() -> Work>>,
    send: mpsc::Sender<Message>,
    answer: Option<mpsc::Sender<bool>>,
    root: PathBuf,
    observe: fn(&std::path::Path) -> bool,
    change: fn(&std::path::Path, Shortcut) -> (i32, String),
    run: Run,
}
mod session;

fn mouse(scale: f32) -> Clicks {
    let (lines, millis, w, h) = installer::mouse();
    Clicks {
        wheel: if lines == u32::MAX {
            Wheel::Page
        } else {
            Wheel::Lines(lines)
        },
        interval: Duration::from_millis(millis.into()),
        width: w as f32 / scale,
        height: h as f32 / scale,
    }
}
pub struct Finished {
    /// The run's code, or nothing where the window closed before one: put off, or the session ended.
    pub code: Option<i32>,
    pub dashboard: bool,
    pub log: String,
}

/// The Dashboard under its own setup window: that window's owner, held while it is up, and how it is drawn now.
pub struct Over<'a> {
    pub window: &'a Handle,
    pub theme: car_ui::theme::Theme,
    pub motion: car_ui::clock::Motion,
    /// Windows' text size, as far as the Dashboard took it.
    pub text: f32,
}
enum Dress {
    Installed(Look),
    Over(car_ui::theme::Theme, car_ui::clock::Motion, f32),
}
impl Dress {
    fn on(&self, m: &Monitor) -> (car_ui::theme::Theme, car_ui::clock::Motion, f32) {
        match self {
            Self::Installed(look) => look.display(m),
            Self::Over(theme, motion, text) => (theme.clone(), *motion, m.dpi.scale() * text),
        }
    }
}

/// The window while it is up. `turn` is one pass of whichever loop owns the thread. The owner is let go first, so that
/// Windows activates it rather than another program's window, and the icons outlive the window that shows them.
pub struct Live {
    held: Option<Box<dyn std::any::Any>>,
    native: Native,
    _icons: Option<(taskbar::Icon, taskbar::Icon)>,
    watch: Rc<installer::Watch>,
    mail: Rc<RefCell<Mail>>,
    parent: Rc<Parent>,
    dress: Dress,
    clicks: Clicks,
    session: Session,
    receive: mpsc::Receiver<Message>,
    follow: Follow,
    start: Instant,
    motion: car_ui::clock::Motion,
    ambient: car_ui::still::Ambient,
}
impl Live {
    /// Shown, and its run begun where it begins by itself. Nothing where there is no screen to show it on.
    pub fn open(
        mut window: Window,
        over: Option<&Over<'_>>,
        work: impl FnOnce(Flow, &Updates) -> i32 + Send + 'static,
    ) -> Drawn<Option<Self>> {
        let owner = over.map(|o| o.window);
        let bounds = owner.map(Handle::place).unwrap_or_else(desktop::pointer);
        let screens = Screens::now();
        let Some(monitor) = screens.of(bounds) else {
            return Ok(None);
        };
        let root = PathBuf::from(&window.flow.facts.home);
        let dress = match over {
            Some(o) => Dress::Over(o.theme.clone(), o.motion, o.text),
            None => Dress::Installed(Look::read(&root)),
        };
        let (theme, motion, scale) = dress.on(monitor);
        let mail = Rc::new(RefCell::new(Mail::default()));
        let icons = taskbar::Icon::installed(&root.join(car_brand::names::ICON));
        let parent = Rc::new(Parent::default());
        window.modal = owner.is_some();
        // A dashboard job or stdin relay may own a single-use input.
        window.one_shot = true;
        let held = owner.map(|o| {
            let observer: Rc<dyn Observer> = parent.clone();
            o.observe(&observer, true);
            Box::new(o.hold_input()) as Box<dyn std::any::Any>
        });
        let native = Native::prepare_for(
            window,
            &mail,
            theme,
            scale,
            monitor.work,
            motion,
            (icons.as_ref(), owner),
        )?;
        let watch = installer::Watch::attach(&native.handle);
        let (send, receive) = mpsc::channel();
        let mut live = Self {
            held,
            native,
            _icons: icons,
            watch,
            mail,
            parent,
            dress,
            clicks: mouse(scale),
            session: Session {
                worker: None,
                changing: None,
                task: Some(Box::new(work)),
                retry: None,
                send,
                answer: None,
                root,
                observe: look::shortcut,
                change: crate::install::shortcut::change,
                run: Run::default(),
            },
            receive,
            follow: Follow::default(),
            start: Instant::now(),
            motion,
            ambient: Default::default(),
        };
        let initial = live.native.show()?;
        live.session.effect(&mut live.native, initial);
        live.native.handle.come_forward();
        live.keep();
        Ok(Some(live))
    }
    fn keep(&self) {
        let s = self.native.scene.borrow();
        self.watch
            .keep_visible(s.window.running() || s.window.modal);
    }
    /// How far the owner's settings let it move by now.
    pub fn moves(&mut self, motion: car_ui::clock::Motion) {
        self.motion = motion;
        if let Dress::Over(_, held, _) = &mut self.dress {
            *held = motion
        }
    }
    /// InstallerWindow.OwnRunEnded: the finished page is all that stands.
    pub fn ended(&self) -> bool {
        let s = self.native.scene.borrow();
        !s.window.running() && s.window.code.is_some()
    }
    /// Closes that finished page, as another installation asks of the Dashboard. A run is never closed.
    pub fn dismiss(&mut self) {
        if self.ended() {
            self.native.deliver(|w, _| w.close(Close::User));
        }
    }
    /// How long the thread may rest where nothing else wakes it.
    pub fn rest(&self) -> Until<'static> {
        let s = self.native.scene.borrow();
        let wait = if s.window.running() {
            crate::runner::HEAR_INTERVAL
        } else {
            Duration::from_millis(250)
        };
        match s.clock.take_pace() {
            Pace::Frame => Until::Frame(&[]),
            Pace::Breath => Until::Time(wait.min(car_ui::clock::BREATH)),
            Pace::Still => Until::Time(wait),
        }
    }
    /// One pass, after the thread's messages were pumped. The window is gone from the screen once it answers.
    pub fn turn(&mut self) -> Drawn<Option<Finished>> {
        let result = self.step();
        self.session.after_draw(&mut self.receive, result)
    }
    fn step(&mut self) -> Drawn<Option<Finished>> {
        let n = &mut self.native;
        for why in self.parent.0.take() {
            n.deliver(|w, _| w.close(why));
        }
        let now = self.start.elapsed();
        let still = car_platform::presence::still;
        self.ambient
            .keep(&n.scene.borrow().clock, self.motion, still);
        let seen = n.handle.seen();
        n.scene.borrow_mut().window.visibility(seen);
        n.tick(now);
        let batch = std::mem::take(&mut self.mail.borrow_mut().0);
        for event in batch {
            if matches!(event, Event::Close) {
                let effect = n.close_from(self.watch.take());
                self.session.effect(n, effect);
                continue;
            }
            if matches!(event, Event::Scaled(_) | Event::Around(_))
                && let Some(m) = Screens::now().of(n.handle.place())
            {
                let (theme, motion, scale) = self.dress.on(m);
                {
                    let mut scene = n.scene.borrow_mut();
                    self.motion = motion;
                    if scene.skin.theme() != &theme {
                        let frame = car_ui::chrome::framed(&theme);
                        n.handle.dress(
                            frame.look,
                            theme.appearance() == car_ui::theme::Appearance::Dark,
                        );
                        scene.skin.set_theme(theme);
                    }
                }
                self.clicks = mouse(scale);
                n.refit(scale, m.work);
            }
            let response = n.event(&event, &self.clicks)?;
            self.session.respond(n, response, Some(&event))?;
        }
        for request in n.access.take_requests() {
            let response = n.request(request)?;
            self.session.respond(n, response, None)?;
        }
        self.session.turn(n, &self.receive);
        self.follow.tick(n, now);
        self.keep();
        let s = self.native.scene.borrow();
        if s.window.closed {
            let end = Finished {
                code: s.window.code,
                dashboard: s.window.open_dashboard(),
                log: s.window.log.clone(),
            };
            drop(s);
            self.held = None;
            return Ok(Some(end));
        }
        drop(s);
        if self.native.handle.seen() {
            self.native.paint()?;
        }
        Ok(None)
    }
}

/// The window as a program of its own.
pub fn present(
    window: Window,
    work: impl FnOnce(Flow, &Updates) -> i32 + Send + 'static,
) -> Drawn<Finished> {
    show_program(window, work, None)
}

pub(crate) fn repeatable(
    window: Window,
    work: impl FnOnce(Flow, &Updates) -> i32 + Clone + Send + 'static,
) -> Drawn<Finished> {
    show_program(
        window,
        work.clone(),
        Some(Box::new(move || Box::new(work.clone()))),
    )
}

fn show_program(
    window: Window,
    work: impl FnOnce(Flow, &Updates) -> i32 + Send + 'static,
    retry: Option<Box<dyn Fn() -> Work>>,
) -> Drawn<Finished> {
    let _aware = PerMonitor::enter();
    let over = |code| Finished {
        code: Some(code),
        dashboard: false,
        log: String::new(),
    };
    let Some(mut live) = Live::open(window, None, work)? else {
        return Ok(over(crate::NOT_STARTED));
    };
    if let Some(make) = retry {
        live.allow_retry(make);
    }
    loop {
        if let Going::Over(code) = events::pump() {
            return Ok(over(live.session.finish(&mut live.receive).unwrap_or(code)));
        }
        if let Some(end) = live.turn()? {
            return Ok(end);
        }
        events::rest(live.rest());
    }
}

#[test]
fn follows_only_until_the_other_window_is_gone_or_the_run_ends() {
    let mut f = Follow::default();
    let time = Duration::from_secs;
    assert_eq!(f.consider(time(0), true, true), Some(true));
    assert_eq!(f.consider(time(1), false, true), None);
    assert_eq!(f.consider(time(10), false, true), None);
    assert_eq!(f.consider(time(11), false, true), Some(false));
    assert_eq!(f.consider(time(12), true, true), Some(true));
    assert_eq!(f.consider(time(13), true, false), Some(false));
}

#[cfg(test)]
mod answers;
