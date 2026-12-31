//! Placement and input at the owner boundary.
use super::*;
type Beat = Box<dyn FnMut((i32, i32))>;
#[derive(Default)]
struct Sizing {
    frame: Option<Beat>,
    hidden: bool,
}
#[derive(Default)]
pub(super) struct Mail(pub(super) VecDeque<Event>, Sizing);
impl Receiver for Mail {
    fn event(&mut self, _: Id, event: Event) {
        self.push(event)
    }
}
impl Mail {
    pub(super) fn push(&mut self, event: Event) {
        if let Event::Seen(on) = event {
            self.1.hidden = !on;
        }
        if event == Event::Beat
            && !self.1.hidden
            && let Some(frame) = &mut self.1.frame
        {
            if let Some(size) = self.0.iter().rev().find_map(|e| match e {
                Event::Resized { size, .. } if size.0 > 0 && size.1 > 0 => Some(*size),
                _ => None,
            }) {
                frame(size);
            }
            if self.0.back() == Some(&Event::Beat) {
                return;
            }
        }
        self.0.push_back(event)
    }
    /// Windows' own sizing loop delivers Beat while the application pump
    /// cannot return. Draw the mounted tree only, leaving input and page
    /// changes for the normal turn. A nested notification never waits.
    pub(super) fn sizing(
        &mut self,
        canvas: Canvas,
        state: &Rc<RefCell<Scene>>,
        surface: &Surface<'_>,
        drawing: &Drawing,
        start: Instant,
    ) -> Rc<RefCell<Canvas>> {
        let canvas = Rc::new(RefCell::new(canvas));
        let target = Rc::downgrade(&canvas);
        let scene = Rc::downgrade(state);
        let setter = surface.setter.for_edit();
        let skin = Skin::new(drawing, surface.skin.theme().clone());
        self.1.frame = Some(Box::new(move |size| {
            let (Some(scene), Some(target)) = (scene.upgrade(), target.upgrade()) else {
                return;
            };
            let (Ok(mut s), Ok(mut canvas)) = (scene.try_borrow_mut(), target.try_borrow_mut())
            else {
                return;
            };
            s.clock.tick(start.elapsed());
            let scale = s.shell.room.scale;
            setter.set_scale(scale);
            s.sizing(&setter, size);
            canvas.resize(size.0 as u32, size.1 as u32, scale);
            s.shell.tree.change_all(Change::Look);
            if let Err(error) = Surface::draw(&skin, &setter, &mut canvas, &mut s) {
                faults::fault(error);
            }
        }));
        canvas
    }
}

use car_platform::{handover, sync::Mutex, ui::peer};

/// Keep ordinary launches of this installation in order until the first frame
/// can answer a second launch. A replacement has to start beside its owner.
fn first_window(
    exe: &Path,
    ask: Option<peer::Request>,
    send: impl FnOnce(&Path, &peer::Request) -> bool,
) -> Result<Option<Mutex>, i32> {
    let Some(ask) = ask else { return Ok(None) };
    let home = handover::spelled(&exe.to_string_lossy());
    let mut first = Mutex::for_home(&home, "dashboard-opening", 30.);
    let acquired = first.enter().is_ok();
    if send(exe, &ask) {
        return Err(0);
    }
    if !acquired {
        return Err(1);
    }
    Ok(Some(first))
}

#[derive(Default)]
pub(super) struct Opens {
    queue: VecDeque<peer::Request>,
    // Only the last launch acknowledged during the question needs a new window on discard.
    question: bool,
}
impl Opens {
    pub fn receive(&mut self, ask: peer::Request, foreground: impl FnOnce() -> bool) {
        if foreground() {
            if self.question {
                self.queue.pop_back();
            }
            self.question = true;
        }
        self.queue(ask);
    }
    pub fn after_close(&mut self, ordinary: bool) -> Option<Request> {
        if !ordinary || !self.question {
            return None;
        }
        let ask = self.queue.pop_back()?;
        self.question = false;
        Some(Request {
            page: ask.page,
            row: ask.row,
            ..Request::default()
        })
    }
    pub fn queue(&mut self, ask: peer::Request) {
        self.queue.push_back(ask);
    }
    pub fn collect(&mut self, mail: &RefCell<Mail>) {
        let mut mail = mail.borrow_mut();
        mail.0.retain(|e| {
            if let Event::Open(ask) = e {
                self.queue.push_back(ask.clone());
                return false;
            }
            true
        });
    }
    pub fn forward(&mut self, mut send: impl FnMut(&peer::Request) -> bool) -> bool {
        while let Some(ask) = self.queue.front() {
            if !send(ask) {
                return false;
            }
            self.queue.pop_front();
        }
        true
    }
    pub fn blocked(&self, book: &Book, d: &Data) -> bool {
        !self.queue.is_empty() || book.opening(d)
    }
    pub fn activate(
        &mut self,
        stance: Stance,
        free: bool,
        book: &Book,
        d: &mut Data,
        ms: u64,
    ) -> bool {
        // A queued question cannot open until the owner is restored.
        if stance == Stance::Minimised && !self.queue.is_empty() {
            return true;
        }
        self.take(free, book, d, ms)
    }
    pub fn take(&mut self, free: bool, book: &Book, d: &mut Data, ms: u64) -> bool {
        if !free || book.opening(d) {
            return false;
        }
        let Some(ask) = self.queue.pop_front() else {
            return false;
        };
        if self.queue.is_empty() {
            self.question = false;
        }
        if let Some(page) = ask.page
            && page != d.page
        {
            d.show(&page, ms);
        }
        if ask.row.is_some() {
            d.queued_row = ask.row;
            d.after_change();
        }
        true
    }
}

/// A prompt that cannot open while minimised needs no animation timer.
pub(super) fn rest(
    canvas: &RefCell<Canvas>,
    pace: Pace,
    deadline: Duration,
    delays: [Option<Duration>; 5],
) -> bool {
    let wait = delays.into_iter().flatten().fold(deadline, Duration::min);
    match pace {
        Pace::Frame => {
            let canvas = canvas.borrow();
            let handles = canvas.ready().into_iter().collect::<Vec<_>>();
            if events::rest(Until::Frame(&handles)).is_some() {
                canvas.take();
            }
        }
        Pace::Breath => {
            events::rest(Until::Time(wait.min(car_ui::clock::BREATH)));
        }
        Pace::Still => {
            events::rest(Until::Time(wait));
            return false;
        }
    }
    true
}

/// How soon the next turn has to come. `waits`: a frame is due, and the one before it is still on its way.
pub(super) fn pace(visible: bool, waits: bool, clock: &Clock) -> Pace {
    match (visible, waits) {
        (false, _) => Pace::Still,
        (true, true) => Pace::Frame,
        (true, false) => clock.take_pace(),
    }
}

pub(super) fn presentation(behind: bool, maximized: bool, enabled: bool) -> Show {
    if behind && (enabled || !maximized) {
        Show::Beside
    } else if maximized {
        Show::Maximised
    } else {
        Show::Normal
    }
}

pub(super) fn show(window: &Window, request: &Request, behind: bool) {
    // Keep the window disabled through the maximise and placement behind
    // the foreground application. If the hold fails, show without activation.
    let inactive = (behind && request.maximized).then(|| window.hold_input());
    window.show(presentation(behind, request.maximized, window.enabled()));
    if behind {
        window.stand_behind_front();
    } else if request.front(false) {
        window.come_forward();
    }
    drop(inactive);
}

pub(super) fn motion(prefs: &Preferences) -> Quiet {
    Quiet {
        reduced: prefs.reduced,
        battery_saver: car_platform::presence::battery_saver(),
        animations_off: !desktop::animations(),
        contrast: prefs.theme.is_contrast(),
        ..Quiet::default()
    }
}

pub(super) fn stamp(root: &Path) -> u64 {
    let Ok(m) = root.join(car_brand::names::CONFIG_PATH).metadata() else {
        return 0;
    };
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| {
            (d.as_nanos() as u64 / 100)
                .wrapping_mul(31)
                .wrapping_add(m.len())
        })
}

/// Where the window opens, `row` pixels wide at least for its tabs (app/tabs.rs), on a screen with the room for them.
pub(super) fn opening(work: Pixels, dpi: Dpi, request: &Request, row: i32) -> Pixels {
    let wide = |v| dpi.pixels(v).max(row).min(work.w);
    let min = (wide(800.), dpi.pixels(420.).min(work.h));
    if let Some(at) = request.bounds {
        return reopen::place(at, work, min, request.frame);
    }
    let size = (wide(1000.), dpi.pixels(618.).min(work.h));
    let (x, y) = screen::centred(work, size, work);
    Pixels::new(x, y, size.0, size.1)
}

pub(super) fn setter(drawing: &Drawing, locale: &str, flow: Flow) -> Typesetter {
    let reading = if flow == Flow::RightToLeft {
        Reading::RightToLeft
    } else {
        Reading::LeftToRight
    };
    Typesetter::new(drawing, locale, reading)
}

pub(super) fn heading(locale: &str, data: &Data, plug: &dyn WindowPlug) -> Hero {
    let mut h = Hero::read(locale, data, desktop::seconds());
    plug.hero(&mut h);
    h
}

/// ReleaseCapture synchronously tells this same owner that it lost capture.
/// Suppress only the acknowledgement of our own release. A real transfer
/// still cancels the gesture and dismisses any active menu.
pub(super) fn capture(w: &Window, mail: &RefCell<Mail>, on: bool) {
    let before = mail.borrow().0.len();
    w.capture(on);
    if !on {
        let mut mail = mail.borrow_mut();
        if let Some(i) = mail
            .0
            .iter()
            .skip(before)
            .position(|e| matches!(e, Event::Uncaptured))
        {
            mail.0.remove(before + i);
        }
    }
}

pub fn run(args: &[String], plug: &dyn WindowPlug) -> i32 {
    faults::watch();
    faults::guard(|| begin(args, plug)).unwrap_or(1)
}

fn route(
    exe: &Path,
    args: &[String],
    request: &Request,
    send: impl FnOnce(&Path, &peer::Request) -> bool,
    host: impl FnOnce() -> Option<String>,
    launch: impl FnOnce(&str) -> bool,
) -> Result<(View, Option<Mutex>), i32> {
    let first = first_window(exe, start::hand_over(args, request, false), send)?;
    let view = start::outside(args, false, host, launch);
    if view == View::Relaunched {
        return Err(0);
    }
    Ok((view, first))
}

pub(super) fn position(request: &Request, probe: bool, stand: impl FnOnce()) -> bool {
    let behind = !probe && request.behind(false);
    if behind {
        stand()
    }
    behind
}
fn begin(args: &[String], plug: &dyn WindowPlug) -> i32 {
    let exe = std::env::current_exe();
    let root = exe.as_deref().ok().and_then(Path::parent);
    if let Some(root) = root.filter(|root| start::core(root).is_file()) {
        faults::follow(root);
    }
    // Every window of this program, the setup window's too, is one button in the taskbar.
    desktop::identify(car_brand::names::SETTINGS_AUMID);
    let request = match start::first(
        args,
        |a, r| plug.argument(a, r),
        |named| match named {
            Some((path, parent)) => car_installer::remove::run(path, parent),
            None => car_installer::remove::refused(),
        },
        car_installer::handover::run,
    ) {
        Ok(request) => request,
        Err(code) => return code,
    };
    let (Ok(exe), Some(root)) = (&exe, root) else {
        return 1;
    };
    let _aware = PerMonitor::enter();
    let (view, first) = match route(
        exe,
        args,
        &request,
        start::ask_peer,
        start::host,
        desktop::outside,
    ) {
        Ok(here) => here,
        Err(code) => return code,
    };
    if !start::core(root).is_file() {
        desktop::error(
            TITLE,
            &format!(
                concat!(
                    car_brand::product_text!(name),
                    " is not installed in this location.\r\n\r\n{}"
                ),
                root.display()
            ),
        );
        return 1;
    }
    replacement::restore(plug, &request);
    let mut request = request;
    let mut first = first;
    loop {
        let mut next = None;
        let result = open(root, request, plug, &view, first.take(), None, &mut next);
        match (result, next) {
            (Ok(0), Some(start)) => request = start,
            (Ok(code), _) => return code,
            (Err(e), _) => {
                faults::fault(e);
                return 1;
            }
        }
    }
}

/// What everything is drawn at: the monitor's own scale times the reader's text size.
pub(super) fn drawn_at(monitor: Dpi, text: f32) -> Dpi {
    Dpi::new((monitor.dots() as f32 * text).round() as u32)
}

pub(super) fn initial_data(
    client: &Client,
    wait: Duration,
) -> Drawn<(Data, Drawing, String, mpsc::Receiver<Answer>)> {
    let mut data = Data::new();
    data.now = desktop::seconds();
    let (tx, rx) = mpsc::channel();
    if let Some((_, call)) = data.drain().pop() {
        let _ = client.ask(call, move |result| {
            let _ = tx.send(result);
        });
    }
    let drawing = Drawing::new()?;
    if let Ok(answer) = rx.recv_timeout(wait) {
        data.complete(Read::Strings, answer, 0)
    }
    let locale = data
        .words
        .as_ref()
        .and_then(|w| w.language.as_str())
        .unwrap_or("en")
        .to_owned();
    Ok((data, drawing, locale, rx))
}

#[cfg(test)]
mod question;
#[cfg(test)]
mod tests {
    //! tests/test_gui_v0620_audit.py.
    use super::*;
    use crate::bridge::{Call, Error, Lines, Transport};
    use std::sync::{Arc, atomic::AtomicBool};

    #[test]
    fn lifecycle_open_waits_for_the_modal_or_follows_the_replacement_once() {
        let ask = peer::Request::read("history");
        for replaced in [true, false] {
            let mail = RefCell::new(Mail::default());
            mail.borrow_mut().0.push_back(Event::Open(ask.clone()));
            let mut opens = Opens::default();
            let mut d = Data::default();
            let b = Book::default();
            opens.collect(&mail);
            assert!(!opens.take(false, &b, &mut d, 0));
            assert!(opens.blocked(&b, &d));
            let mut sent = vec![];
            if replaced {
                assert!(!opens.forward(|_| false));
                assert!(opens.forward(|a| {
                    sent.push(a.clone());
                    true
                }));
                assert_eq!(sent, std::slice::from_ref(&ask));
            }
            assert_eq!(opens.take(true, &b, &mut d, 1), !replaced);
            assert_eq!(d.page == "history", !replaced);
            assert!(!opens.take(true, &b, &mut d, 2));
        }
    }

    #[test]
    fn lifecycle_after_update_can_maximise_only_while_activation_is_held() {
        let r = Request {
            after_update: true,
            maximized: true,
            ..Request::default()
        };
        assert_eq!(
            presentation(r.behind(false), r.maximized, false),
            Show::Maximised
        );
        assert_eq!(presentation(true, true, true), Show::Beside);
        assert_eq!(presentation(true, false, true), Show::Beside);
        assert_eq!(presentation(false, true, true), Show::Maximised);
        assert_eq!(presentation(false, false, true), Show::Normal);
    }

    #[test]
    fn peer_acceptance_and_host_relaunch_both_precede_the_bridge() {
        let path = std::path::PathBuf::from(format!(
            r"D:\Example\{}\host\Dashboard.exe",
            std::process::id()
        ));
        let r = Request::default();
        assert!(matches!(
            route(&path, &[], &r, |_, _| true, || panic!(), |_| panic!()),
            Err(0)
        ));
        for (marked, succeeds) in [(false, true), (true, true), (false, false)] {
            let args = if marked {
                vec!["--outside".into()]
            } else {
                vec![]
            };
            let result = route(
                &path,
                &args,
                &r,
                |_, _| false,
                || Some("ExampleApp_publisher".into()),
                |line| {
                    assert!(!marked);
                    assert_eq!(line, "--outside");
                    succeeds
                },
            );
            if !marked && succeeds {
                assert!(matches!(result, Err(0)))
            } else {
                assert_eq!(
                    result.unwrap().0,
                    View::Stuck("ExampleApp_publisher".into())
                );
            }
        }
    }
    #[test]
    fn parsed_reopen_stands_behind_before_the_first_show() {
        for after in [false, true] {
            let args = if after {
                vec!["--after-update".into()]
            } else {
                vec![]
            };
            let r = start::first(&args, |_, _| false, |_| panic!(), |_| panic!()).unwrap();
            let mut trace = vec![];
            let behind = position(&r, false, || trace.push("behind"));
            trace.push(match presentation(behind, r.maximized, true) {
                Show::Beside => "beside",
                Show::Normal => "normal",
                _ => panic!(),
            });
            assert_eq!(
                trace,
                if after {
                    vec!["behind", "beside"]
                } else {
                    vec!["normal"]
                }
            );
        }
    }
    #[test]
    fn lifecycle_launch_holds_the_installation_until_a_peer_can_take_the_page() {
        let path =
            std::path::PathBuf::from(format!(r"D:\Example\{}\Dashboard.exe", std::process::id()));
        let first = first_window(&path, Some(peer::Request::default()), |_, _| false).unwrap();
        assert!(first.as_ref().is_some_and(Mutex::held));
        assert!(
            first_window(&path, None, |_, _| panic!())
                .unwrap()
                .is_none()
        );
        drop(first);
        let ask = peer::Request::read("settings");
        assert!(matches!(
            first_window(&path, Some(ask.clone()), |_, a| a == &ask),
            Err(0)
        ));
    }

    #[test]
    fn lifecycle_sizing_draws_before_the_pump_returns_and_keeps_input() {
        let mut mail = Mail::default();
        let drawn = Rc::new(Cell::new(None));
        let capture = drawn.clone();
        mail.1.frame = Some(Box::new(move |size| capture.set(Some(size))));
        mail.push(Event::Text('a'));
        for size in [(900, 460), (1000, 600)] {
            mail.push(Event::Resized {
                size,
                stance: Stance::Normal,
            });
            mail.push(Event::Paint);
            mail.push(Event::Beat);
            assert_eq!(drawn.take(), Some(size));
        }
        assert_eq!(mail.0.front(), Some(&Event::Text('a')));
        mail.push(Event::Seen(false));
        mail.push(Event::Beat);
        assert_eq!(drawn.take(), None);
    }

    /// A helper that takes every request and answers none until it is told to.
    struct Silent {
        lines: Option<Lines>,
        held: mpsc::Sender<(Lines, String)>,
    }
    impl Transport for Silent {
        fn open(&mut self, lines: Lines) -> Result<(), Error> {
            self.lines = Some(lines);
            Ok(())
        }
        fn write(&mut self, line: String) -> Result<(), Error> {
            let lines = self.lines.take().ok_or(Error::Lost)?;
            self.held.send((lines, line)).map_err(|_| Error::Lost)
        }
        fn close(&mut self, _: bool) {}
        fn once(
            &mut self,
            _: Call,
            _: Duration,
            _: Arc<AtomicBool>,
            done: Box<dyn FnOnce(Answer) + Send>,
        ) {
            done(Err(Error::Lost))
        }
    }
    #[test]
    fn a_window_whose_words_do_not_come_opens_in_english_and_takes_them_later() {
        let (held, asked) = mpsc::channel();
        let client = Client::start(Silent { lines: None, held }).unwrap();
        let start = Instant::now();
        let wait = Duration::from_millis(200);
        let (data, _, locale, rx) = initial_data(&client, wait).unwrap();
        assert!(start.elapsed() >= wait && start.elapsed() < Duration::from_secs(30));
        assert_eq!(locale, "en");
        assert!(data.words.is_none() && rx.try_recv().is_err());
        assert_eq!(
            data.word("en", "action.save"),
            crate::hero::word("en", "action.save")
        );
        // The answer is still waited for: what comes late reaches the window's loop.
        let (lines, request) = asked.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(request.contains("strings"));
        let request = car_machine::json::from_str(&request).unwrap();
        let id = crate::display::number(&request.into_object().unwrap(), "id");
        lines.post(Ok(format!(r#"{{"id":{id},"reply":{{"ok":true}}}}"#)));
        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap().is_ok());
    }

    #[test]
    fn it_opens_where_it_was_or_in_the_middle_of_the_pointers_monitor() {
        let work = Pixels::new(1920, 40, 1600, 860);
        let ask = |bounds| Request {
            bounds,
            ..Request::default()
        };
        let at = opening(work, Dpi::PLAIN, &ask(None), 0);
        assert_eq!((at.w, at.h), (1000, 618));
        assert!((2 * at.x + at.w - (2 * work.x + work.w)).abs() <= 1);
        assert!((2 * at.y + at.h - (2 * work.y + work.h)).abs() <= 1);
        let was = Pixels::new(1990, 90, 1100, 700);
        assert_eq!(opening(work, Dpi::PLAIN, &ask(Some(was)), 0), was);
    }

    #[test]
    fn it_is_drawn_at_its_monitors_scale_times_the_text_size() {
        let work = Pixels::new(0, 0, 7680, 4320);
        let dpi = drawn_at(Dpi::new(192), 1.5);
        assert_eq!(dpi.scale(), 3.);
        let at = opening(work, dpi, &Request::default(), 0);
        assert_eq!((at.w, at.h), (3000, 1854));
        // No smaller than its least at that scale, whatever it is asked for.
        let small = Request {
            bounds: Some(Pixels::new(10, 10, 100, 100)),
            ..Request::default()
        };
        let at = opening(work, dpi, &small, 0);
        assert_eq!((at.w, at.h), (2400, 1260));
        assert_eq!(drawn_at(Dpi::new(144), 1.), Dpi::new(144));
    }
}

#[test]
fn first_hour_open_restores_before_deferred_prompt() {
    let mut opens = Opens::default();
    opens.queue(peer::Request::read("history"));
    let mut d = Data::new();
    let b = Book::default();
    assert!(opens.activate(Stance::Minimised, false, &b, &mut d, 0));
    assert!(!opens.activate(Stance::Normal, false, &b, &mut d, 0));
    assert!(opens.take(true, &b, &mut d, 0));
    assert!(!opens.activate(Stance::Minimised, false, &b, &mut d, 0));
}
