//! The setup window opened, gone through and closed again and again, and what its process holds read: the installer's part of
//! the fast memory check (tests/fastcheck.py). The C# check had none, as a setup window lives for one installation; the
//! Dashboard's process shows this window too, over itself, for every update it makes.
//!
//! The real window on a desktop nobody sees (`car_platform::ui::elsewhere`), with work of the test's own behind it: lines and
//! progress as an installation sends them, and no installer, no archive and no installation.
//!
//! ```text
//! cargo test -p car-installer --test repeat_setup       every action, as car-tray's repeat_tray.rs is asked
//! ```
#[path = "../../car-harness/tests/repeat/desk.rs"]
mod desk;
#[path = "../../car-harness/tests/repeat/recorded.rs"]
mod meter;
#[path = "../../car-harness/tests/repeat/program.rs"]
mod program;
#[path = "../../car-harness/tests/repeat/windows.rs"]
mod windows;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use car_installer::live::{self, Updates};
use car_installer::runner::Delivery;
use car_installer::window::Window;
use car_installer::{CANCELLED, Edition, Facts, Flow, Words};
use car_platform::ui::elsewhere::{self, Look};
use desk::*;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

type Do = fn(&mut World, usize);
/// The action, N, what it does, and what it must be seen to do.
const ACTIONS: [(&str, usize, Do, &[&str]); 5] = [
    ("install", 3, install, &["went through", "finished"]),
    ("update", 3, update, &["asked", "finished"]),
    ("remove", 3, remove, &["finished"]),
    ("cancelled", 3, cancelled, &["put off", "run cancelled"]),
    ("looks", 3, looks, &["look", "device lost", "finished"]),
];

fn main() {
    let args = program::asked();
    let asked: Vec<&str> = args.iter().map(String::as_str).collect();
    let code = match asked[..] {
        ["--list"] => {
            println!("repeat_setup: test");
            0
        }
        [] => {
            let own = elsewhere::Program::with(include_bytes!("../../car-bin/app.manifest"));
            program::every("setup", ACTIONS.iter().map(|each| each.0), |name| {
                elsewhere::again(&own, &["one", name], &[("CAR_REPEAT_ONLY", name)])
            })
        }
        ["one", name] if elsewhere::here() => one(name),
        _ => {
            eprintln!("repeat_setup does not know {asked:?}");
            2
        }
    };
    std::process::exit(code)
}

/// How far the work behind the window is: 0 not begun, 1 at work, 2 ended.
#[derive(Clone, Default)]
struct Stage(Arc<AtomicUsize>);
impl Stage {
    fn at(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }
}

struct World {
    desk: Desk,
    done: BTreeMap<&'static str, usize>,
    home: std::path::PathBuf,
}
struct Shown {
    stage: Stage,
    window: isize,
    thread: std::thread::JoinHandle<Option<i32>>,
}
impl World {
    fn did(&mut self, what: &'static str) {
        *self.done.entry(what).or_default() += 1;
    }
    /// An installation that is nowhere, of the standard edition, with what `more` says of it.
    fn facts(&self, more: impl FnOnce(&mut Facts)) -> Facts {
        let mut facts = Facts {
            home: self.home.to_str().unwrap().into(),
            version: "0.6.29".into(),
            ..Facts::default()
        };
        more(&mut facts);
        facts
    }
    fn open(
        &self,
        flow: Flow,
        locale: &str,
        work: impl FnOnce(&Updates) -> i32 + Send + 'static,
    ) -> Shown {
        let stage = Stage::default();
        let (inside, words) = (stage.clone(), Words::new(locale));
        let thread = std::thread::spawn(move || {
            car_machine::stack::run_deep(move || {
                let ended = live::present(Window::new(flow, words), move |_, updates| {
                    inside.0.store(1, Ordering::Release);
                    let code = work(updates);
                    inside.0.store(2, Ordering::Release);
                    code
                });
                ended.expect("the window is drawn").code
            })
        });
        let mut window = 0;
        until("the setup window", String::new, || {
            assert!(!thread.is_finished(), "it ended");
            window = standing(MAIN).first().map_or(0, |each| each.window);
            window != 0
        });
        pause(250);
        Shown {
            stage,
            window,
            thread,
        }
    }
    /// Return until the work has come to `stage`: each page's own first button is what it presses.
    fn onwards(&self, shown: &Shown, stage: usize) {
        insist(
            "the work",
            || format!("stage {}", shown.stage.at()),
            || self.desk.key(shown.window, ENTER),
            || shown.stage.at() >= stage,
        );
    }
    /// Return until the window is closed, and what it ended with.
    fn finish(&mut self, shown: Shown) -> Option<i32> {
        until("the work's end", String::new, || shown.stage.at() == 2);
        pause(350);
        insist(
            "the setup window's end",
            String::new,
            || self.desk.key(shown.window, ENTER),
            || shown.thread.is_finished(),
        );
        let code = shown.thread.join().unwrap();
        until("no window", String::new, || standing("").is_empty());
        self.did("finished");
        code
    }
}

/// What an installation says while it works, and how far it is.
fn lines(updates: &Updates, code: i32) -> i32 {
    for part in 1..=8 {
        updates.tell(Delivery::Unpacked(f64::from(part) / 8.));
        pause(15);
    }
    for line in [
        "edition: standard",
        "[ok] Found Codex",
        "Installing program files",
        "Copying the program files into place",
        "[ok] The program files are in place",
        "Registering the Codex plugin",
        "Setting up the watcher",
        "Checking the installation",
    ] {
        updates.line(line);
        for more in 0..12 {
            updates.line(&format!("  example {more}"));
        }
        pause(45);
    }
    code
}

const LOCALES: [&str; 6] = ["en", "ko", "ar", "ja", "de", "zh-CN"];

/// A first installation from its welcome to its last page.
fn install(w: &mut World, i: usize) {
    let flow = Flow::setup(w.facts(|_| {}), &[]);
    let shown = w.open(flow, LOCALES[i % 6], |updates| lines(updates, 9));
    w.onwards(&shown, 1);
    w.did("went through");
    // The window is asked to close while it works, and says that it is still working.
    elsewhere::post(shown.window, CLOSE, 0, 0);
    assert_eq!(w.finish(shown), Some(9));
}

/// An update, which begins by itself and asks what is new before it goes on.
fn update(w: &mut World, i: usize) {
    let facts = w.facts(|facts| {
        facts.installed = Some(Edition::Standard);
        facts.from = "0.6.28".into();
    });
    let asked = Stage::default();
    let answered = asked.clone();
    let shown = w.open(Flow::update(facts, false), LOCALES[i % 6], move |updates| {
        updates.line("Asking github.com which release is newest");
        pause(60);
        answered.0.store(1, Ordering::Release);
        let yes = updates.ask(Some("# Example\n\n- One thing.\n- Another.\n".into()));
        answered.0.store(2 + usize::from(yes), Ordering::Release);
        lines(updates, 9)
    });
    until("the question", String::new, || asked.at() == 1);
    pause(300);
    insist(
        "its answer",
        String::new,
        || w.desk.key(shown.window, ENTER),
        || asked.at() > 1,
    );
    w.did("asked");
    assert_eq!(w.finish(shown), Some(9));
}

/// A removal, asked once more before it begins.
fn remove(w: &mut World, i: usize) {
    let facts = w.facts(|facts| facts.installed = Some(Edition::Standard));
    let flow = Flow::setup(facts, &["-Uninstall"]);
    let shown = w.open(flow, LOCALES[i % 6], |updates| {
        for line in [
            "Closing the Dashboard",
            "Removing the watcher, autostart",
            "Removing program files",
        ] {
            updates.line(line);
            pause(60);
        }
        9
    });
    w.onwards(&shown, 1);
    assert_eq!(w.finish(shown), Some(9));
}

/// Put off on the first page; and a run that was cancelled where it was asked for.
fn cancelled(w: &mut World, i: usize) {
    let flow = Flow::setup(w.facts(|_| {}), &[]);
    let shown = w.open(flow, LOCALES[i % 6], |_| 0);
    insist(
        "the setup window's end",
        String::new,
        || {
            elsewhere::post(shown.window, CLOSE, 0, 0);
        },
        || shown.thread.is_finished(),
    );
    assert_eq!(shown.thread.join().unwrap(), None);
    w.did("put off");
    let flow = Flow::setup(w.facts(|_| {}), &[]);
    let shown = w.open(flow, LOCALES[i % 6], |updates| {
        updates.tell(Delivery::Unpacked(0.4));
        pause(120);
        CANCELLED
    });
    w.onwards(&shown, 1);
    assert_eq!(w.finish(shown), Some(CANCELLED));
    w.did("run cancelled");
}

/// Everything that is drawn otherwise, under a window that stands, and its device lost.
fn looks(w: &mut World, i: usize) {
    let flow = Flow::setup(w.facts(|_| {}), &[]);
    let shown = w.open(flow, LOCALES[i % 6], |updates| lines(updates, 9));
    for look in [
        Look {
            contrast: true,
            ..PLAIN
        },
        Look { text: 1.5, ..PLAIN },
        Look {
            day: (2026, 12, 25),
            ..PLAIN
        },
        PLAIN,
    ] {
        elsewhere::look_as(look);
        elsewhere::post(shown.window, SETTINGS, 0, 0);
        pause(160);
        w.did("look");
    }
    elsewhere::lose_device();
    w.did("device lost");
    w.onwards(&shown, 1);
    assert_eq!(w.finish(shown), Some(9));
}

const ICON: &[u8] = include_bytes!("../../../../../assets/codex-auto-resume.ico");

fn one(name: &str) -> i32 {
    let mut all = ACTIONS.into_iter();
    let (_, times, act, must) = all.find(|each| each.0 == name).expect("an action");
    let times = meter::asked("CAR_REPEAT_TIMES", times as u64) as usize;
    let first = meter::asked("CAR_REPEAT_SEED", 20_261_226) as usize % 6;
    // A home with the icon in it and nothing else, now and after.
    let home = std::env::temp_dir().join(format!("car-repeat-setup-{}", std::process::id()));
    std::fs::create_dir(&home).unwrap();
    std::fs::write(home.join("codex-auto-resume.ico"), ICON).unwrap();
    let mut world = World {
        desk: Desk::new(),
        done: BTreeMap::new(),
        home,
    };
    let found = windows::check(
        name,
        times,
        &windows::drawn(false),
        &[],
        &mut |i| act(&mut world, i + first),
        &mut || {
            elsewhere::look_as(PLAIN);
            assert!(standing("").is_empty());
        },
    );
    let mut wrong = Vec::new();
    for each in must {
        if !world.done.contains_key(each) {
            wrong.push(format!("never did: {each}"));
        }
    }
    let there = std::fs::read_dir(&world.home).unwrap().count();
    std::fs::remove_dir_all(&world.home).unwrap();
    assert_eq!(there, 1, "something was written");
    elsewhere::nothing_there();
    program::verdict(&found, wrong)
}
