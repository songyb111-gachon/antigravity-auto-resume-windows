//! A person, and Windows, at a window of the product's own that stands on a desktop nobody sees: what the checks of the
//! Dashboard and of the setup window press, and what they wait for. Shared by path.
#![allow(dead_code)]

use std::collections::HashMap;
use std::time::{Duration, Instant};

use car_platform::ui::dpi::PerMonitor;
use car_platform::ui::elsewhere::{self, Look, Reader, Standing};

/// The class of the window itself, and of everything that stands beside it: dialogs, menus, lists, tips.
pub const MAIN: &str = "WindowsForms10.CodexAutoResume.Window";
pub const BESIDE: &str = "CodexAutoResume.Beside";
pub const MOVE: u32 = 0x200;
pub const DOWN: u32 = 0x201;
pub const UP: u32 = 0x202;
pub const WHEEL: u32 = 0x20a;
pub const LEAVE: u32 = 0x2a3;
pub const KEY: u32 = 0x100;
pub const KEY_UP: u32 = 0x101;
pub const TEXT: u32 = 0x102;
pub const CONTEXT: u32 = 0x7b;
pub const CLOSE: u32 = 0x10;
pub const COMMAND: u32 = 0x112;
pub const SETTINGS: u32 = 0x1a;

pub const TAB: usize = 9;
pub const ENTER: usize = 13;
pub const ESCAPE: usize = 27;
pub const SPACE: usize = 32;
pub const END: usize = 35;
pub const HOME: usize = 36;
pub const ARROW_RIGHT: usize = 39;
pub const ARROW_UP: usize = 38;
pub const ARROW_DOWN: usize = 40;
pub const F5: usize = 0x74;

pub const PLAIN: Look = Look {
    contrast: false,
    text: 1.0,
    day: (2026, 5, 9),
    pointer: (900, 600),
    front: true,
};

/// What a page said, a line for each thing, and where its middle stands from the window's corner.
pub type Read = Vec<(String, (i32, i32))>;
/// What stands here, and where the things in it stand.
pub struct Desk {
    reader: Option<Reader>,
    /// What was read of each page, by its name.
    pages: HashMap<String, Read>,
    _pixels: PerMonitor,
}
impl Default for Desk {
    fn default() -> Self {
        Desk::new()
    }
}
impl Desk {
    pub fn new() -> Desk {
        let pixels = PerMonitor::enter();
        elsewhere::proved();
        elsewhere::look_as(PLAIN);
        Desk {
            reader: None,
            pages: HashMap::new(),
            _pixels: pixels,
        }
    }
    pub fn standing(&self, class: &str) -> Vec<Standing> {
        standing(class)
    }
    pub fn key(&self, window: isize, key: usize) {
        elsewhere::post(window, KEY, key, 0);
        elsewhere::post(window, KEY_UP, key, 0);
        pause(20);
    }
    pub fn press(&self, window: isize, (x, y): (i32, i32)) {
        let at = point(x, y);
        elsewhere::post(window, MOVE, 0, at);
        pause(30);
        // Nobody's pointer is there, and Windows says so at once: pressed and let go with nothing between.
        elsewhere::post(window, MOVE, 0, at);
        elsewhere::post(window, DOWN, 1, at);
        elsewhere::post(window, UP, 0, at);
    }
    // ---------------------------------------------------------------- a screen reader
    pub fn reader(&mut self) -> &mut Reader {
        self.reader.get_or_insert_with(|| {
            let mut reader = Reader::start("reader");
            reader.let_go();
            reader
        })
    }
    /// Let go once everything is known where it stands: a program that listens makes Windows say more.
    pub fn no_reader(&mut self) {
        self.reader = None;
    }
    /// Everything `window` says of itself now, a line each, and where the middle of it stands from the window's corner:
    /// kept as `key`, for a reading of a whole page takes a reader some seconds.
    pub fn read(&mut self, window: isize, key: &str) -> &Read {
        let _said = Said::when("a reading");
        let all = self.reader().all(window);
        let standing = standing("");
        let own = standing.iter().find(|each| each.window == window);
        let (left, top) = own.map_or((0, 0), |own| own.inside);
        let middle = |at: i64, size: i64, from: i32| (at + size / 2) as i32 - from;
        let all = all
            .into_iter()
            .map(|(line, [x, y, w, h])| (line, (middle(x, w, left), middle(y, h, top))));
        let all = all.collect();
        self.pages.insert(key.to_owned(), all);
        &self.pages[key]
    }
    /// Where the first thing stands whose line begins with `said`, as it was when `key` was read: it stands there still, in
    /// a window of the same size and look.
    pub fn known(&self, key: &str, said: &str) -> Option<(i32, i32)> {
        let all = self.pages.get(key)?;
        let found = all.iter().find(|(line, _)| line.starts_with(said))?;
        Some(found.1)
    }
    pub fn forget(&mut self, key: &str) {
        self.pages.remove(key);
    }
    /// The same, read where it is not known.
    pub fn place(&mut self, window: isize, key: &str, said: &str) -> Option<(i32, i32)> {
        if self.known(key, said).is_none() {
            self.read(window, key);
        }
        self.known(key, said)
    }
}

pub fn point(x: i32, y: i32) -> isize {
    (y as isize) << 16 | x as isize & 0xffff
}
pub fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// The windows of ours that are shown, of a class or of any, from the top.
pub fn standing(class: &str) -> Vec<Standing> {
    let mut all = elsewhere::windows();
    all.retain(|each| {
        each.shown
            && if class.is_empty() {
                [MAIN, BESIDE].contains(&each.class.as_str())
            } else {
                each.class == class
            }
    });
    all
}
/// With `CAR_REPEAT_LATE` set, what each thing waited for took.
struct Said(String, Instant);
impl Said {
    fn when(what: &str) -> Option<Said> {
        std::env::var_os("CAR_REPEAT_LATE").map(|_| Said(what.to_owned(), Instant::now()))
    }
}
impl Drop for Said {
    fn drop(&mut self) {
        println!("  {:6.2} s {}", self.1.elapsed().as_secs_f64(), self.0);
    }
}
/// Looked at until it is so, for a minute at most; `more` says what else there is to know where it never is.
pub fn until(what: &str, more: impl Fn() -> String, mut done: impl FnMut() -> bool) {
    let began = Instant::now();
    let _said = Said::when(what);
    while !done() {
        assert!(
            began.elapsed() < Duration::from_secs(60),
            "{what} did not come; here {:?}; {}",
            standing(""),
            more()
        );
        std::thread::sleep(Duration::from_millis(4));
    }
}
/// The same, with `again` done now and every two seconds until it comes: a busy window takes no press.
pub fn insist(
    what: &str,
    more: impl Fn() -> String,
    again: impl Fn(),
    mut done: impl FnMut() -> bool,
) {
    let mut last = None;
    until(what, more, || {
        if last.is_none_or(|at: Instant| at.elapsed() > Duration::from_secs(2)) {
            again();
            last = Some(Instant::now());
        }
        done()
    });
}
