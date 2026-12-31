//! The watcher's host as it runs, but its core: the real pump, icon, popup, menus, tip and cards on their own thread, fed
//! by what this test says and driven by the messages Windows and the shell send. Everything stands on a desktop of its
//! own (`car_platform::ui::elsewhere`).
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use car_machine::json::Value;
use car_platform::ui::dpi::PerMonitor;
use car_platform::ui::elsewhere::{self, Explorer, Look, Reader, Standing};
use car_tray::pump::{self, Core};
use car_tray::surfaces::{Host, Live};
use car_tray::wire::{Action, Surfaces, decode, encode, get, object, text};

use crate::meter::{self, Seeded};

pub const TURN: usize = 6;
pub const TRAY: &str = "CodexAutoResumeTray";
pub const POPUP: &str = "CodexAutoResumePopup";
pub const MENU: &str = "CodexAutoResumeMenu";
pub const TIP: &str = "CodexAutoResumeTip";
pub const CARD: &str = "CodexAutoResumeCard";
/// The class of a menu of Windows' own.
pub const WINDOWS_MENU: &str = "#32768";
pub const ICO: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../assets/codex-auto-resume.ico"
);
pub const ICON: (i32, i32) = (612, 572);

/// Windows' numbers for what it sends.
pub const TIMER: u32 = 0x113;
pub const MOVE: u32 = 0x200;
pub const DOWN: u32 = 0x201;
pub const UP: u32 = 0x202;
pub const RIGHT_UP: u32 = 0x205;
pub const LEAVE: u32 = 0x2a3;
pub const KEY: u32 = 0x100;
pub const CONTEXT: u32 = 0x7b;
pub const SETTINGS: u32 = 0x1a;
pub const ACTIVATE: u32 = 0x06;
pub const SESSION: u32 = 0x2b1;
pub const CANCEL: u32 = 0x1f;
/// The keys.
pub const TAB: usize = 9;
pub const ENTER: usize = 13;
pub const ALT: usize = 0x12;
pub const ESCAPE: usize = 27;
pub const SPACE: usize = 32;
pub const END: usize = 35;
pub const HOME: usize = 36;
pub const ARROW_LEFT: usize = 37;
pub const ARROW_UP: usize = 38;
pub const ARROW_RIGHT: usize = 39;
pub const ARROW_DOWN: usize = 40;
/// WM_APP + 1, and what the shell says with it.
const CALLBACK: u32 = 0x8001;
pub const SELECT: isize = 0x400;
pub const DOUBLE: isize = 0x203;
pub const HOVER: isize = 0x406;
pub const UNHOVER: isize = 0x407;

/// The core this host is fed by.
struct Fed {
    events: Mutex<Receiver<String>>,
    /// How many answers of "nothing" are due at once: the pump looks at its program before each.
    idle: AtomicUsize,
    refuses: AtomicBool,
    posts: Mutex<BTreeMap<String, usize>>,
    said: Mutex<BTreeSet<String>>,
}
fn locked<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}
impl Core for Fed {
    fn next(&self, ms: u32) -> Option<String> {
        let one = |left: usize| left.checked_sub(1);
        if self
            .idle
            .try_update(Ordering::SeqCst, Ordering::SeqCst, one)
            .is_ok()
        {
            return None;
        }
        let wait = Duration::from_millis(ms.into());
        locked(&self.events).recv_timeout(wait).ok()
    }
    fn stop(&self) -> i32 {
        0
    }
    fn post(&self, action: Action) -> Value {
        if let Action::Log(line) = action {
            locked(&self.said).insert(line);
            return object([("ok", true.into())]);
        }
        let card = matches!(action, Action::NoticeAction(_));
        let refuses =
            (card || matches!(action, Action::Popup(..))) && self.refuses.load(Ordering::SeqCst);
        let asked = action.request();
        let name = match text(&asked, "call") {
            "" => text(&asked, "action"),
            call => call,
        };
        *locked(&self.posts).entry(name.to_owned()).or_default() += 1;
        let mut answer = object([("ok", (!refuses).into()), ("error", Value::Null)]);
        if card && !refuses {
            put(&mut answer, "result", "cancelled");
        }
        answer
    }
}

/// What one variant looks like and says.
pub struct Variant {
    pub popup: Value,
    pub card: Value,
    pub tasks: usize,
    strings: String,
    settings: String,
    look: Look,
}

/// The shell's messages can overtake the core's events. Acknowledge the unread
/// view on the UI thread, only after the real host has installed it.
struct Observed {
    host: Host,
    unread: SyncSender<()>,
}
impl Surfaces for Observed {
    fn snapshot(&mut self, snapshot: &Value, popup: &Value) {
        self.host.snapshot(snapshot, popup);
        if get(popup, "read") == &Value::Bool(false) {
            self.unread.try_send(()).expect("one unread view at a time");
        }
    }
    fn start(&mut self, event: &Value) {
        self.host.start(event);
    }
    fn strings(&mut self, event: &Value) {
        self.host.strings(event);
    }
    fn settings(&mut self, settings: &Value) {
        self.host.settings(settings);
    }
    fn notice(&mut self, notice: &Value) {
        self.host.notice(notice);
    }
    fn demo(&mut self, notice: &Value) {
        self.host.demo(notice);
    }
    fn paint_cards(&mut self) {
        self.host.paint_cards();
    }
    fn close(&mut self) {
        self.host.close();
    }
    fn openings(&self) -> u64 {
        self.host.openings()
    }
    fn tick(&mut self) -> Option<Duration> {
        self.host.tick()
    }
}

pub struct World {
    unread: Receiver<()>,
    fed: Arc<Fed>,
    tell: Sender<String>,
    host: Option<std::thread::JoinHandle<i32>>,
    pub shell: Explorer,
    /// The icon's own window: a menu of Windows' has one of the same class.
    icon: isize,
    pub variants: Vec<Variant>,
    pub snapshots: Vec<Value>,
    folder: PathBuf,
    /// What a window says of its place is in the pixels of its screen, as the messages to it are.
    _pixels: PerMonitor,
    /// Where the switch of a popup and the button of a card stand in each variant, from its window's corner.
    places: HashMap<(&'static str, usize), (i32, i32)>,
    number: usize,
    /// Another process that reads these windows as a screen reader does, once one is asked for.
    reader: Option<Reader>,
    /// How often each thing was done: the proof that it was.
    pub done: BTreeMap<&'static str, usize>,
    pub order: Seeded,
    /// How often a surface had to be told twice to go.
    pub nudged: usize,
    /// The look the first repetition has, the seed's choice.
    pub first: usize,
    /// What a log line may say in this run, with everything after it.
    pub expected: Vec<&'static str>,
}
fn list(value: &Value) -> &[Value] {
    match value {
        Value::Array(all) => all,
        _ => &[],
    }
}
pub fn put(map: &mut Value, key: &str, value: impl Into<Value>) {
    car_tray::plan::set(map, key, value);
}

impl World {
    pub fn new() -> World {
        let pixels = PerMonitor::enter();
        let seed = meter::asked("CAR_REPEAT_SEED", 20_261_226);
        let given = decode(include_str!("given.json"));
        let days = |day: &str| match day {
            "christmas" => (2026, 12, 25),
            "new_year" => (2027, 1, 1),
            _ => (2026, 5, 9),
        };
        let variants: Vec<_> = list(get(&given, "variants"))
            .iter()
            .map(|one| {
                let locale = text(one, "locale");
                let words = car_words::l10n::catalog(locale);
                let words = words
                    .into_iter()
                    .map(|(key, word)| (car_machine::json::Str::new(&key), Value::from(word)));
                let strings = object([
                    ("kind", "strings".into()),
                    ("strings", Value::Object(words.collect())),
                    ("locale", locale.into()),
                    ("letters", "".into()),
                ]);
                let settings = object([
                    ("theme", get(one, "theme").clone()),
                    ("design", get(one, "design").clone()),
                    ("reduce_motion", get(one, "reduced").clone()),
                ]);
                let popup = get(one, "popup").clone();
                Variant {
                    tasks: list(get(get(&popup, "view"), "tasks")).len(),
                    popup,
                    card: get(one, "card").clone(),
                    strings: encode(&strings).unwrap(),
                    settings: encode(&object([
                        ("kind", "settings".into()),
                        ("settings", settings),
                    ]))
                    .unwrap(),
                    look: Look {
                        contrast: get(one, "contrast") == &Value::Bool(true),
                        text: car_tray::wire::number(get(one, "text")).unwrap(),
                        day: days(text(one, "day")),
                        pointer: ICON,
                        front: true,
                    },
                }
            })
            .collect();
        assert_eq!(variants.len(), TURN);
        let folder = std::env::temp_dir().join(format!("car-repeat-tray-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("CodexAutoResume.exe");
        std::fs::write(&program, b"MZ").unwrap();

        elsewhere::look_as(variants[0].look);
        let shell = Explorer::new();
        let (tell, events) = channel();
        let (applied, unread) = sync_channel(1);
        let fed = Arc::new(Fed {
            events: Mutex::new(events),
            idle: AtomicUsize::new(0),
            refuses: AtomicBool::new(false),
            posts: Mutex::default(),
            said: Mutex::default(),
        });
        let (core, home) = (fed.clone(), folder.clone());
        let host = std::thread::spawn(move || {
            car_machine::stack::run_deep(move || {
                pump::run(core, &program, &home, |actions| {
                    Box::new(Observed {
                        host: Host::new(actions).with(Box::new(Live)),
                        unread: applied,
                    })
                })
            })
        });
        let mut world = World {
            unread,
            fed,
            tell,
            host: Some(host),
            shell,
            icon: 0,
            variants,
            snapshots: list(get(&given, "snapshots")).to_vec(),
            folder,
            _pixels: pixels,
            places: HashMap::new(),
            number: 0,
            reader: None,
            done: BTreeMap::new(),
            order: Seeded(seed),
            nudged: 0,
            first: (seed % TURN as u64) as usize,
            expected: vec![],
        };
        let mut first = decode(&world.variants[0].strings);
        put(&mut first, "kind", "surfaces");
        put(&mut first, "edition", "advanced");
        put(&mut first, "icon", ICO);
        world.event(&first);
        world.until("the icon", |world| world.posted("tray_started") == 1);
        world.icon = world.standing(TRAY)[0].window;
        world.look(0);
        world.rest();
        world
    }

    // ---------------------------------------------------------------- what the core says
    pub fn event(&self, event: &Value) {
        self.tell.send(encode(event).unwrap()).unwrap();
    }
    pub fn wait_for_unread(&self) {
        self.unread
            .recv_timeout(Duration::from_secs(60))
            .expect("the host received the unread view");
    }
    pub fn snapshot(&self, snapshot: usize, popup: &Value) {
        self.says(&self.snapshots[snapshot % TURN], popup);
    }
    pub fn says(&self, snapshot: &Value, popup: &Value) {
        self.event(&object([
            ("kind", "snapshot".into()),
            ("snapshot", snapshot.clone()),
            ("popup", popup.clone()),
        ]));
    }
    /// The i-th variant's language, theme, design, contrast, text size and day, as the settings and Windows change them.
    pub fn look(&self, i: usize) -> &Variant {
        let one = &self.variants[i % TURN];
        elsewhere::look_as(one.look);
        self.tell.send(one.strings.clone()).unwrap();
        self.tell.send(one.settings.clone()).unwrap();
        one
    }
    /// The pointer elsewhere, and whether a window that asks for the keyboard gets it.
    pub fn point(&self, i: usize, pointer: (i32, i32), front: bool) {
        elsewhere::look_as(Look {
            pointer,
            front,
            ..self.variants[i % TURN].look
        });
    }
    /// `stays`: until it is clicked, so that a busy PC does not take it from the step that is about it.
    pub fn notice(&mut self, key: &str, view: Value, stays: bool) {
        self.number += 1;
        let notice = object([
            ("id", format!("n{}", self.number % 8).into()),
            ("key", key.into()),
            ("title", "Example".into()),
            ("stays", stays.into()),
            ("view", view),
            ("letters", "".into()),
        ]);
        self.event(&object([("kind", "notice".into()), ("notice", notice)]));
    }
    pub fn refuses(&self, refuses: bool) {
        self.fed.refuses.store(refuses, Ordering::SeqCst);
    }
    /// `times` answers of "nothing" one after another.
    pub fn idle(&self, times: usize) {
        self.fed.idle.store(times, Ordering::SeqCst);
        self.until("the pump's looks", |world| {
            world.fed.idle.load(Ordering::SeqCst) == 0
        });
    }
    pub fn posted(&self, name: &str) -> usize {
        locked(&self.fed.posts).get(name).copied().unwrap_or(0)
    }
    /// What the surfaces logged and no action expected: they log their own errors and go on.
    pub fn said(&self) -> Vec<String> {
        let all = locked(&self.fed.said);
        let known = |line: &&String| !self.expected.iter().any(|each| line.starts_with(each));
        all.iter().filter(known).cloned().collect()
    }
    pub fn heard(&self, start: &str) -> bool {
        locked(&self.fed.said)
            .iter()
            .any(|line| line.starts_with(start))
    }

    pub fn did(&mut self, what: &'static str) {
        *self.done.entry(what).or_default() += 1;
    }

    // ---------------------------------------------------------------- what stands here
    pub fn until(&self, what: &str, mut done: impl FnMut(&World) -> bool) {
        let began = Instant::now();
        while !done(self) {
            assert!(
                began.elapsed() < Duration::from_secs(60),
                "{what} did not come; it said {:?}; here {:?}; asked for {:?}; did {:?}",
                self.said(),
                elsewhere::windows()
                    .into_iter()
                    .filter(|each| each.class.starts_with("CodexAutoResume"))
                    .collect::<Vec<_>>(),
                locked(&self.fed.posts),
                self.done
            );
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    /// The same, with `again` done now and once a second until it comes. A surface takes no press while the one before it is
    /// still answered or not yet read again, which on a busy PC is a moment later.
    pub fn insist(&self, what: &str, again: impl Fn(&World), mut done: impl FnMut(&World) -> bool) {
        let mut last = None;
        self.until(what, |world| {
            if last.is_none_or(|at: Instant| at.elapsed() > Duration::from_secs(1)) {
                again(world);
                last = Some(Instant::now());
            }
            done(world)
        });
    }
    pub fn standing(&self, class: &str) -> Vec<Standing> {
        let mut all = elsewhere::windows();
        all.retain(|each| each.class.starts_with(class) && (each.shown || class == TRAY));
        all
    }
    pub fn shown(&self, class: &str, count: usize) -> Standing {
        let mut found = None;
        self.until(class, |world| {
            let mut all = world.standing(class);
            found = (all.len() >= count).then(|| all.swap_remove(0));
            found.is_some()
        });
        found.expect("it stands")
    }
    /// Every window of `class` has ended by itself.
    pub fn ended(&self, class: &str) {
        self.until(&format!("{class}'s end"), |_| !stands(class));
    }
    /// The same after it was told to go. A word lost to a busy PC - a key as the window came in, a click counted with the one
    /// before it - is said again after three seconds, and counted: a surface that does not hear it is a failure (`nudged`).
    pub fn gone(&mut self, class: &'static str) {
        let mut said = Instant::now();
        let mut again = 0;
        self.until(&format!("{class}'s end"), |world| {
            if stands(class) && said.elapsed() > Duration::from_secs(3) {
                for each in world.standing(class) {
                    match class {
                        CARD => world.to(each.window, RIGHT_UP, 0, point(30, 30)),
                        TIP => world.icon(UNHOVER),
                        _ => world.key(each.window, ESCAPE),
                    }
                }
                (said, again) = (Instant::now(), again + 1);
            }
            !stands(class)
        });
        self.nudged += usize::from(again > 0);
    }
    /// Nothing open, no worker left, and the icon at the first snapshot in the first look.
    pub fn rest(&mut self) {
        for class in [POPUP, MENU, TIP, CARD] {
            self.gone(class);
        }
        self.look(0);
        // The host keeps the last view it was given: the same one at every reading.
        self.snapshot(0, &self.variants[0].popup);
        // A day's frames are drawn by a worker, and those of the day before only then: the second look at it asks.
        for _ in 0..3 {
            pause(120);
            self.tick();
        }
        pause(120);
    }

    // ---------------------------------------------------------------- what Windows and the shell send
    pub fn to(&self, window: isize, message: u32, w: usize, l: isize) {
        // A window that has gone meanwhile takes none, as Windows' own message to it is lost.
        elsewhere::post(window, message, w, l);
    }
    pub fn tray(&self) -> isize {
        self.icon
    }
    pub fn icon(&self, note: isize) {
        let at = (ICON.1 as usize) << 16 | ICON.0 as usize;
        self.to(self.tray(), CALLBACK, at, note);
    }
    /// The icon's second and its next frame, now.
    pub fn tick(&self) {
        for timer in [1, 2] {
            self.to(self.tray(), TIMER, timer, 0);
        }
    }
    pub fn key(&self, window: isize, key: usize) {
        self.to(window, KEY, key, 0);
        pause(12);
    }
    /// The pointer down the whole window, over everything it holds.
    pub fn sweep(&self, over: &Standing) {
        let [left, top, right, bottom] = over.at;
        for (share, step) in [(4, 14), (2, 9)] {
            let x = (right - left) * (share - 1) / share;
            for y in (4..bottom - top).step_by(step) {
                self.to(over.window, MOVE, 0, point(x, y));
                pause(4);
            }
        }
        self.to(over.window, LEAVE, 0, 0);
    }
    pub fn press(&self, window: isize, at: (i32, i32)) {
        self.to(window, MOVE, 0, point(at.0, at.1));
        self.to(window, DOWN, 1, point(at.0, at.1));
        pause(30);
        // Nobody's pointer is there, so Windows says at once that it left, and what was pressed is let go: again, with
        // nothing of Windows' between the two.
        self.to(window, DOWN, 1, point(at.0, at.1));
        self.to(window, UP, 0, point(at.0, at.1));
    }
    /// The middle of the first element of `kind` in `window`, from its corner: asked of a screen reader once for a
    /// variant, as the layout is that variant's.
    pub fn place(&mut self, class: &'static str, kind: &str, i: usize) -> Option<(i32, i32)> {
        let key = (class, i % TURN);
        let standing = self.standing(class).swap_remove(0);
        if !self.places.contains_key(&key) {
            let all = self.reader().all(standing.window);
            let (_, at) = all.iter().find(|(said, _)| said.starts_with(kind))?;
            let [x, y, w, h] = at.map(|each| each as i32);
            let [left, top, ..] = standing.at;
            self.places.insert(key, (x + w / 2 - left, y + h / 2 - top));
        }
        self.places.get(&key).copied()
    }
    pub fn reader(&mut self) -> &mut Reader {
        self.reader.get_or_insert_with(|| {
            let mut reader = Reader::start("reader");
            // Answered once it is up: a card does not wait for it.
            reader.let_go();
            reader
        })
    }
    /// The host told that it is over, as a watcher that stops tells it, and everything of it gone.
    pub fn end(mut self) {
        self.event(&object([("kind", "close".into())]));
        self.until("the end", |world| world.posted("closed") == 1);
        self.ended(TRAY);
        self.event(&object([("kind", "ended".into()), ("exit_code", 7.into())]));
        assert_eq!(self.host.take().unwrap().join().unwrap(), 7);
        let _ = std::fs::remove_dir_all(&self.folder);
        elsewhere::nothing_there();
    }
}

fn stands(class: &str) -> bool {
    let all = elsewhere::windows();
    all.iter().any(|each| each.class.starts_with(class))
}
pub fn point(x: i32, y: i32) -> isize {
    (y as isize) << 16 | x as isize & 0xffff
}
pub fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
