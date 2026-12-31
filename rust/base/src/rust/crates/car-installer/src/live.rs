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

fn relaunch(
    inside: bool,
    outside: bool,
    args: &[String],
    start: impl FnOnce(&str) -> bool,
) -> bool {
    if inside && !outside {
        let mut line = cmdline::quote_all(args);
        if !line.is_empty() {
            line.push(' ')
        }
        line.push_str("--outside");
        return start(&line);
    }
    false
}

pub fn setup(archive: Carried<'static>, args: Vec<String>, outside: bool) -> i32 {
    let host = kernel::host_app(None, None);
    if relaunch(host.family.is_some(), outside, &args, desktop::outside) {
        return 0;
    }
    let Ok(zip) = archive.bytes.archive() else {
        car_platform::setup::tell(&format!(
            "This setup program stops here: {}",
            carrier::unreadable()
        ));
        return carrier::NOT_UNPACKED;
    };
    let root = carrier::home();
    let mut flow = look::interactive(
        &root,
        zip.edition(),
        zip.version(),
        host.app,
        &refs(&args),
        look::shortcut,
    );
    let words = Look::read(&root).words(true);
    if flow.upgrade() && flow.mode == crate::Mode::Install && !flow.maintaining {
        flow.notes = zip.notes(words.0);
    }
    let result = present(Window::new(flow, words), move |answered, updates| {
        let args = answered.switches(&refs(&args));
        archive.logged(answered.confirmation(), &args, &mut |d| updates.tell(d))
    });
    match result {
        Ok(done) => {
            if done.dashboard {
                dashboard::open(&root, None);
            }
            done.code.unwrap_or(crate::CANCELLED)
        }
        Err(_) => carrier::NOT_STARTED,
    }
}

fn refs(words: &[String]) -> Vec<&str> {
    words.iter().map(String::as_str).collect()
}
#[test]
fn a_live_packaged_ancestor_relaunches_the_window_once() {
    use std::collections::HashMap;
    const FAMILY: &str = "ExampleApp_123456789abcd";
    let packaged = || Some(FAMILY.to_string());
    let mut table = HashMap::from([
        (3, (2, 30, None)),
        (2, (1, 20, None)),
        (1, (0, 10, packaged())),
    ]);
    let host = kernel::host_verdict(3, &table, None);
    assert_eq!(host.family, packaged());
    assert_eq!(host.app.as_deref(), Some("ExampleApp"));
    for row in [
        (0, 10, None),
        (0, 31, packaged()),
        (0, 0, packaged()),
        (2, 10, None),
    ] {
        table.insert(1, row);
        assert_eq!(kernel::decide_host(3, &table), None);
    }
    let mut table: HashMap<_, _> = (0..=33).map(|n| (n, (n + 1, 1, None))).collect();
    table.insert(33, (0, 1, packaged()));
    assert_eq!(kernel::decide_host(0, &table), None);
    assert_eq!(kernel::decide_host(1, &table), packaged());
    let args = ["-PluginName".into(), "sample".into()];
    assert!(!relaunch(false, false, &args, |_| panic!()));
    assert!(!relaunch(true, true, &args, |_| panic!()));
    for allowed in [false, true] {
        assert_eq!(
            relaunch(true, false, &args, |line| {
                assert_eq!(line, r#""-PluginName" "sample" --outside"#);
                allowed
            }),
            allowed
        );
    }
}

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
    send: mpsc::Sender<Message>,
    answer: Option<mpsc::Sender<bool>>,
    root: PathBuf,
    observe: fn(&std::path::Path) -> bool,
    change: fn(&std::path::Path, Shortcut) -> (i32, String),
    run: Run,
}
impl Session {
    fn start(&mut self, flow: Flow) {
        let Some(work) = self.task.take() else { return };
        let send = self.send.clone();
        let root = self.root.clone();
        let updates = Updates(send);
        let relay = flow.relay;
        let observe = self.observe;
        let result = car_machine::stack::try_spawn_deep("setup run", move || {
            let (code, shortcut) = catch_unwind(AssertUnwindSafe(|| {
                let code = work(flow, &updates);
                let shortcut = code == 0 && observe(&root);
                (code, shortcut)
            }))
            .unwrap_or((crate::NOT_STARTED, false));
            updates.tell(Delivery::Ended { code, shortcut });
            code
        });
        if let Ok(worker) = result {
            // The progress relay only reads stdin. Its installer lives elsewhere.
            self.worker = (!relay).then_some(worker);
        } else {
            self.run.tell(Delivery::Ended {
                code: crate::NOT_STARTED,
                shortcut: false,
            })
        }
    }
    fn effect(&mut self, n: &mut impl Target, effect: Effect) {
        match effect {
            Effect::Start => self.start(n.flow()),
            Effect::Shortcut(change) => self.shortcut(n, change),
            Effect::Guide => installer::guide(),
            Effect::Answer(yes) => {
                if let Some(reply) = self.answer.take() {
                    let _ = reply.send(yes);
                }
            }
            Effect::Language | Effect::Closed | Effect::None => {}
        }
    }
    fn shortcut(&mut self, n: &mut impl Target, change: Shortcut) {
        let send = self.send.clone();
        let root = self.root.clone();
        let run = self.change;
        self.changing = car_machine::stack::try_spawn_deep("setup shortcut", move || {
            let (code, said) = catch_unwind(|| run(&root, change)).unwrap_or((1, String::new()));
            let _ = send.send(Message::Changed(code, said));
        })
        .ok();
        if self.changing.is_none() {
            n.deliver(|w, c| w.changed(c, 1, ""));
        }
    }
    fn batch(receive: &mpsc::Receiver<Message>) -> impl Iterator<Item = Message> {
        receive.try_iter().take(1024)
    }
    fn turn(&mut self, n: &mut impl Target, receive: &mpsc::Receiver<Message>) {
        for message in Self::batch(receive) {
            match message {
                Message::Tell(d) => self.run.tell(d),
                Message::Notes(notes, answer) => {
                    n.deliver(|w, c| {
                        w.ask(c, notes);
                        Effect::None
                    });
                    if n.notes() && self.answer.is_none() {
                        self.answer = Some(answer)
                    } else {
                        let _ = answer.send(false);
                    }
                }
                Message::Changed(code, said) => {
                    n.deliver(|w, c| w.changed(c, code, &said));
                }
            }
        }
        if self.run.waiting() {
            n.deliver(|w, c| self.run.hear(w, c));
        }
    }
    fn respond(&mut self, n: &mut Native, response: Response, event: Option<&Event>) -> Drawn<()> {
        if let Some(action) = response.menu {
            menu(n, action, event)?
        }
        self.effect(n, response.effect);
        Ok(())
    }
}

fn menu(n: &mut Native, action: Action, event: Option<&Event>) -> Drawn<()> {
    use car_platform::ui::clipboard;
    use car_ui::{menu::field::FieldMenu, tree::Change};
    let s = n.scene.borrow();
    let Some(id) = s.view.node(action) else {
        return Ok(());
    };
    let Some(edit) = s.view.tree.get::<crate::log::Log>(id) else {
        return Ok(());
    };
    let mouse = if let Some(Event::Menu(at)) = event {
        *at
    } else {
        None
    };
    let menu = FieldMenu::new(edit, mouse, s.view.room, false)?;
    let theme = s.skin.theme().clone();
    let locale = s.window.words.0;
    let menu_clock = s.clock.for_menu();
    drop(s);
    if let Some(choice) = menu.track(&n.handle, &theme, locale, menu_clock)? {
        n.scene
            .borrow_mut()
            .view
            .tree
            .change::<crate::log::Log>(id, |editor| {
                editor.run(choice, &mut clipboard::System(n.handle.number()));
                Some(Change::Look)
            });
    }
    Ok(())
}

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
    let _aware = PerMonitor::enter();
    let over = |code| Finished {
        code: Some(code),
        dashboard: false,
        log: String::new(),
    };
    let Some(mut live) = Live::open(window, None, work)? else {
        return Ok(over(crate::NOT_STARTED));
    };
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

impl Session {
    fn after_draw(
        &mut self,
        receive: &mut mpsc::Receiver<Message>,
        result: Drawn<Option<Finished>>,
    ) -> Drawn<Option<Finished>> {
        if result.is_err()
            && let Some(code) = self.finish(receive)
        {
            return Ok(Some(Finished {
                code: Some(code),
                dashboard: false,
                log: String::new(),
            }));
        }
        result
    }
    fn finish(&mut self, receive: &mut mpsc::Receiver<Message>) -> Option<i32> {
        // Decline both a displayed question and any still queued or arriving.
        self.answer.take();
        *receive = mpsc::channel().1;
        if let Some(change) = self.changing.take() {
            let _ = change.join();
        }
        self.worker
            .take()
            .map(|run| run.join().unwrap_or(crate::NOT_STARTED))
    }
}

#[cfg(test)]
mod answers;
