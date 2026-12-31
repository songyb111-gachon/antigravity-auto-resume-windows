//! The Dashboard as it runs: `app::run` on its own thread in an installation of the test's own, its helper process
//! answering what is recorded (helper.rs), its windows really shown on a desktop nobody sees, and driven by the messages
//! Windows sends.
use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};

use car_platform::ui::elsewhere::{self, Program};
use car_window::plug::WindowPlug;

pub use crate::desk::*;
use crate::helper::{ASKED, MODE, STARTED};
use crate::meter::{self, Seeded};

/// The moment the recorded answers are of.
pub const NOW: f64 = 1_800_000_000.;
pub const NAME: &str = "CodexAutoResumeSettings.exe";

/// The folder an action's process has to itself: an installation with this program as its window and as its core.
pub struct Installation {
    pub folder: PathBuf,
    pub program: Option<Program>,
}
impl Installation {
    pub fn new(name: &str) -> Installation {
        let this = std::env::current_exe().unwrap();
        let folder = this.with_file_name(format!("car-dash-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for part in ["app/bin", "config", "logs"] {
            std::fs::create_dir_all(folder.join(part)).unwrap();
        }
        std::fs::copy(&this, folder.join("app/bin/codex-auto-resume.exe")).unwrap();
        let icon = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../assets/codex-auto-resume.ico"
        );
        let icon = Path::new(icon);
        if icon.is_file() {
            std::fs::copy(icon, folder.join("codex-auto-resume.ico")).unwrap();
        }
        settings(&folder, "light", "soft");
        let manifest = include_bytes!("../../../car-bin/app.manifest");
        let program = Program::installed(folder.join(NAME), manifest);
        Installation {
            folder,
            program: Some(program),
        }
    }
}
/// What the watcher keeps, and the helper answers from: the look the window follows.
fn settings(root: &Path, theme: &str, design: &str) {
    let still = std::env::var_os("CAR_REPEAT_STILL").is_some();
    let text = format!(
        r#"{{"theme":"{theme}","design":"{design}","interface_language":"system","reduce_motion":{still}}}"#
    );
    std::fs::write(root.join("config/settings.json"), text).unwrap();
}
impl Drop for Installation {
    fn drop(&mut self) {
        self.program.take();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

pub struct World {
    root: PathBuf,
    plug: fn() -> Box<dyn WindowPlug>,
    window: Option<std::thread::JoinHandle<i32>>,
    main: isize,
    desk: Desk,
    pub done: BTreeMap<&'static str, usize>,
    pub order: Seeded,
    pub first: usize,
}
impl Deref for World {
    type Target = Desk;
    fn deref(&self) -> &Desk {
        &self.desk
    }
}
impl DerefMut for World {
    fn deref_mut(&mut self) -> &mut Desk {
        &mut self.desk
    }
}

impl World {
    pub fn new(plug: fn() -> Box<dyn WindowPlug>) -> World {
        let desk = Desk::new();
        elsewhere::time_is(NOW);
        let seed = meter::asked("CAR_REPEAT_SEED", 20_261_226);
        let program = std::env::current_exe().unwrap();
        World {
            root: program.parent().unwrap().to_owned(),
            plug,
            window: None,
            main: 0,
            desk,
            done: BTreeMap::new(),
            order: Seeded(seed),
            first: seed as usize % 6,
        }
    }
    pub fn did(&mut self, what: &'static str) {
        *self.done.entry(what).or_default() += 1;
    }

    // ---------------------------------------------------------------- the helper
    /// What the helper does from the next request on.
    pub fn mode(&self, words: &[&str]) {
        std::fs::write(self.root.join(MODE), words.join("\n")).unwrap();
    }
    pub fn asked(&self, command: &str) -> usize {
        let text = std::fs::read_to_string(self.root.join(ASKED)).unwrap_or_default();
        let mut all = text.lines().filter_map(|line| line.split_once(' '));
        all.find(|(name, _)| *name == command)
            .and_then(|(_, count)| count.parse().ok())
            .unwrap_or(0)
    }
    pub fn settings(&self, theme: &str, design: &str) {
        settings(&self.root, theme, design);
    }
    /// How often a program of this name was started in the window's place (a look it cannot take on itself).
    pub fn started(&self) -> usize {
        let told = std::fs::read(self.root.join(STARTED));
        told.map_or(0, |told| told.len())
    }
    /// What the window wrote down of its own faults.
    pub fn faults(&self) -> String {
        std::fs::read_to_string(self.root.join("logs/errors.log")).unwrap_or_default()
    }

    pub fn until(&self, what: &str, mut done: impl FnMut(&World) -> bool) {
        until(what, || self.told(), || done(self));
    }
    pub fn insist(&self, what: &str, again: impl Fn(&World), mut done: impl FnMut(&World) -> bool) {
        insist(what, || self.told(), || again(self), || done(self));
    }
    fn told(&self) -> String {
        format!(
            "the helper was asked {:?}; did {:?}; it wrote {:?}",
            std::fs::read_to_string(self.root.join(ASKED)),
            self.done,
            self.faults()
        )
    }

    // ---------------------------------------------------------------- the window
    pub fn open(&mut self, args: &[&str]) {
        assert!(self.window.is_none());
        let args: Vec<String> = args
            .iter()
            .chain(&["--outside"])
            .map(|arg| arg.to_string())
            .collect();
        let plug = self.plug;
        let _ = std::fs::remove_file(self.root.join(ASKED));
        self.window = Some(std::thread::spawn(move || {
            car_machine::stack::run_deep(move || car_window::app::run(&args, &*plug()))
        }));
        let mut found = 0;
        self.until("the window", |w| {
            assert!(!w.window.as_ref().unwrap().is_finished(), "it ended");
            let all = w.standing(MAIN);
            found = all.first().map_or(0, |each| each.window);
            found != 0
        });
        self.main = found;
        // The Dashboard's data, or on the page that shows none of it what the header says.
        self.until("what it shows", |w| {
            w.asked("dashboard") + w.asked("status") > 0
        });
        pause(300);
    }
    /// The person closes it, and its thread and its helper end.
    pub fn close(&mut self) {
        self.to(CLOSE, 0, 0);
        self.until("the window's end", |w| {
            w.window.as_ref().unwrap().is_finished()
        });
        let ended = self.window.take().unwrap().join();
        assert!(matches!(ended, Ok(0)), "it ended with {ended:?}");
        self.until("every window's end", |w| w.standing("").is_empty());
        self.main = 0;
    }
    /// How many windows stand over this one: all but itself and its shadow, which is larger on every side.
    pub fn over(&self) -> usize {
        let all = self.standing("");
        let Some(own) = all.iter().find(|each| each.window == self.main) else {
            return 0;
        };
        let [left, top, right, bottom] = own.at;
        let shadow = |[l, t, r, b]: [i32; 4]| l < left && t < top && r > right && b > bottom;
        all.iter()
            .filter(|each| each.window != self.main && !shadow(each.at))
            .count()
    }
    pub fn is_open(&self) -> bool {
        self.window.is_some()
    }
    /// The first page of an open window in its first look, with nothing over it; or no window, where the action closes it.
    pub fn rest(&mut self) {
        elsewhere::look_as(PLAIN);
        elsewhere::time_is(NOW);
        self.mode(&["rows 0"]);
        if self.is_open() {
            self.settings("light", "soft");
            self.to(SETTINGS, 0, 0);
            // Up to a thousand laid out lines are remembered; how many it is after another order of things says nothing.
            assert!(elsewhere::laid_out_anew(self.main), "it did not answer");
            // Each page that shows what was read is made of the same answer: one left behind keeps its last.
            crate::actions::refreshed(self);
            crate::actions::page(self, "History");
            crate::actions::first_row(self);
            crate::actions::page(self, "Overview");
            self.no_reader();
            self.until("the window alone", |w| w.over() == 0);
            // The day, the settings' file and what was asked last are each looked at within two seconds.
            pause(2300);
        }
    }

    // ---------------------------------------------------------------- what Windows sends
    pub fn to(&self, message: u32, w: usize, l: isize) {
        elsewhere::post(self.main, message, w, l);
    }
    pub fn main_key(&self, key: usize) {
        self.key(self.main, key)
    }
    /// To the window that has the keyboard: the dialog in front, or this one, which has the keys of its menus and lists.
    pub fn front_key(&self, key: usize) {
        self.key(elsewhere::keyboard(self.main).unwrap_or(self.main), key)
    }
    /// Where a place in the window is on the screen, as a message has it.
    pub fn on_screen(&self, (x, y): (i32, i32)) -> isize {
        let standing = self.standing(MAIN);
        let own = standing.iter().find(|each| each.window == self.main);
        let (left, top) = own.expect("the window").inside;
        point(left + x, top + y)
    }
    pub fn window(&self) -> isize {
        self.main
    }
}
