//! SettingsApp.cs UiFaults. An error of the window's own code is written to `logs\errors.log`, where the watcher's own
//! go, and no box is shown: what failed is lost and the rest of the window lives on. Where they keep coming, going on is
//! not safe, so the window ends, and the bridge with it.
//!
//! C# writes the exception whole. A panic's text may quote what was being shown, so only where it happened and what kind
//! it was are written here.
use car_machine::{caught, localclock::LocalClock};
use car_platform::ui::{
    Drawn,
    window::{Event, Fault},
};
use std::{
    cell::RefCell,
    fmt::Display,
    fs::OpenOptions,
    io::Write,
    panic::PanicHookInfo,
    path::{Path, PathBuf},
    sync::Once,
    time::{Duration, Instant, SystemTime},
};

const MOST_IN_A_MINUTE: u32 = 5;
const MINUTE: Duration = Duration::from_secs(60);
const MOST_WRITTEN: usize = 8000;

/// The window's thread's own: a worker's panic is its caller's to answer.
#[derive(Default)]
struct Faults {
    home: Option<PathBuf>,
    began: Option<Instant>,
    first: Option<Duration>,
    seen: u32,
    over: bool,
    last: Option<String>,
}
thread_local! {
    static HERE: RefCell<Faults> = RefCell::default();
}

impl Faults {
    /// One more, `now` after the first: whether it is one too many.
    fn count(&mut self, now: Duration) -> bool {
        if self
            .first
            .is_none_or(|first| now.saturating_sub(first) > MINUTE)
        {
            self.first = Some(now);
            self.seen = 0;
        }
        self.seen += 1;
        self.over |= self.seen >= MOST_IN_A_MINUTE;
        self.over
    }
}

/// Before anything runs: from here on a panic leaves behind what it was.
pub(crate) fn watch() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = HERE.try_with(|here| {
                if let Ok(mut here) = here.try_borrow_mut() {
                    here.last = Some(described(info))
                }
            });
            before(info)
        }));
    });
}

/// The installation errors.log is in; before this nothing is written.
pub(crate) fn follow(root: &Path) {
    HERE.with_borrow_mut(|here| here.home = Some(root.to_owned()))
}

/// `body`, or None where it panicked: that is written down and counted.
pub(crate) fn guard<T>(body: impl FnOnce() -> T) -> Option<T> {
    match caught::catch(body) {
        Ok(value) => Some(value),
        Err(_) => {
            panicked();
            None
        }
    }
}

/// A panic somebody else caught on this thread.
fn panicked() {
    let what = HERE.with_borrow_mut(|here| here.last.take());
    fault(what.as_deref().unwrap_or("a panic"))
}

pub(crate) fn fault(what: impl Display) {
    note(what);
    HERE.with_borrow_mut(|here| {
        let now = here.began.get_or_insert_with(Instant::now).elapsed();
        here.count(now);
    })
}

/// One the window has dealt with itself: written, and not counted towards its end.
pub(crate) fn note(what: impl Display) {
    if let Some(home) = HERE.with_borrow(|here| here.home.clone()) {
        let what: String = what.to_string().chars().take(MOST_WRITTEN).collect();
        append(&home, &format!("\n{what}"))
    }
}

/// What a window's own procedure caught, or could not do.
pub(crate) fn heard(event: &Event) {
    match event {
        Event::Fault(Fault::Panicked) => panicked(),
        Event::Fault(Fault::Edge(error)) => note(error),
        _ => {}
    }
}

/// They keep coming.
fn over() -> bool {
    HERE.with_borrow(|here| here.over)
}

/// The window's turns until one gives its code. One that fails ends there, and `failed` hears of it before the next.
pub(crate) fn turns(mut turn: impl FnMut() -> Drawn<Option<i32>>, failed: impl Fn()) -> i32 {
    loop {
        match guard(&mut turn) {
            Some(Ok(Some(code))) => return code,
            Some(Ok(None)) => {}
            Some(Err(error)) => {
                fault(error);
                failed()
            }
            None => failed(),
        }
        if over() {
            return 1;
        }
    }
}

/// A line under a title of its own, as UiFaults.Trace adds one. From any thread.
pub(crate) fn trace(home: &Path, title: &str) {
    append(home, &format!(": {title}"))
}

fn append(home: &Path, text: &str) {
    if !home.join(car_brand::names::LOGS_DIR).is_dir() {
        return;
    }
    let Some(file) = car_machine::pyfile::log_path(home, car_brand::names::ERRORS) else {
        return;
    };
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let Ok(t) = car_platform::localclock::Crt.localtime(now.as_secs_f64()) else {
        return;
    };
    let line = format!(
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] the window{text}\n",
        t.year, t.mon, t.mday, t.hour, t.min, t.sec
    );
    // Not written: the window goes on.
    let _ = OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .and_then(|mut file| file.write_all(line.as_bytes()));
}

fn described(info: &PanicHookInfo<'_>) -> String {
    let said = info
        .payload()
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
        .unwrap_or("a panic without words");
    let at = info.location().map_or_else(String::new, |at| {
        format!("\n   at {}:{}", source(at.file()), at.line())
    });
    format!("{}{at}", unquoted(said))
}

/// A source file as the tree names it, without the folder it was built in.
fn source(file: &str) -> String {
    let parts: Vec<_> = file.split(['\\', '/']).collect();
    let from = parts
        .iter()
        .rposition(|part| *part == "crates")
        .unwrap_or(parts.len().saturating_sub(3));
    parts[from..].join("/")
}

/// The words of a panic without what they quote - the text a slice was cut in, the value an error held - and without a
/// path.
fn unquoted(said: &str) -> String {
    let mut text = said.to_owned();
    for mark in ['`', '"'] {
        if let (Some(from), Some(to)) = (text.find(mark), text.rfind(mark)) {
            text.replace_range(from..=to, "...")
        }
    }
    text.split_whitespace()
        .map(|word| {
            if word.contains(['\\', '/']) {
                "..."
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use car_platform::ui::DrawError;
    use std::cell::Cell;

    /// An installation of this test's own, with its logs folder; what stands in errors.log without its times.
    pub(crate) struct Home(pub PathBuf);
    impl Home {
        pub(crate) fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "car-v0629-gaps-{}",
                car_platform::random::token_hex(8).unwrap()
            ));
            std::fs::create_dir_all(root.join("logs")).unwrap();
            Self(root)
        }
        pub(crate) fn written(&self) -> String {
            let text = std::fs::read_to_string(self.0.join("logs/errors.log")).unwrap_or_default();
            text.split_inclusive('\n')
                .map(|line| {
                    let time = line
                        .strip_prefix('[')
                        .and_then(|rest| rest.split_once("] the window"));
                    time.map_or_else(
                        || line.to_owned(),
                        |(time, rest)| {
                            assert_eq!(time.len(), "2026-12-26 08:00:00".len(), "{line}");
                            format!("the window{rest}")
                        },
                    )
                })
                .collect()
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_fault_is_written_and_the_window_goes_on_until_the_fifth_in_a_minute() {
        let home = Home::new();
        watch();
        follow(&home.0);
        let (turn, told) = (Cell::new(0), Cell::new(0));
        let code = turns(
            || {
                turn.set(turn.get() + 1);
                match turn.get() {
                    2 => panic!("the page's own"),
                    4 => Err(DrawError {
                        step: "a step",
                        code: 5,
                    }),
                    9 => Ok(Some(7)),
                    _ => Ok(None),
                }
            },
            || told.set(told.get() + 1),
        );
        assert_eq!((code, turn.get(), told.get()), (7, 9, 2));
        let text = home.written();
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("the window"));
        assert_eq!(lines.next(), Some("the page's own"));
        let at = lines.next().unwrap();
        assert!(
            at.starts_with("   at crates/car-window/src/faults.rs:"),
            "{at}"
        );
        assert_eq!(lines.next(), Some("the window"));
        assert_eq!(lines.next(), Some("a step: 0x00000005"));
        assert_eq!(lines.next(), None);
        // Three more make five.
        turn.set(0);
        let code = turns(
            || {
                turn.set(turn.get() + 1);
                panic!("again")
            },
            || {},
        );
        assert_eq!((code, turn.get()), (1, 3));
    }

    #[test]
    fn five_in_a_minute_are_too_many_and_five_in_more_are_not() {
        let at = Duration::from_secs;
        let mut faults = Faults::default();
        for second in [0, 10, 20, 60, 61, 70, 80, 90] {
            assert!(!faults.count(at(second)), "{second}");
        }
        assert!(faults.count(at(121)));
        assert!(faults.count(at(1000)), "it does not come back");
    }

    #[test]
    fn nothing_is_written_before_there_is_an_installation_with_a_logs_folder() {
        let home = Home::new();
        fault("before");
        assert_eq!(home.written(), "");
        std::fs::remove_dir(home.0.join("logs")).unwrap();
        follow(&home.0);
        fault("no folder");
        assert!(!home.0.join("logs").exists());
        std::fs::create_dir(home.0.join("logs")).unwrap();
        note("x".repeat(MOST_WRITTEN + 9));
        assert_eq!(home.written().len(), "the window\n\n".len() + MOST_WRITTEN);
    }

    #[test]
    fn what_a_panic_quotes_and_where_it_was_built_stay_out() {
        for (said, written) in [
            ("a plain one", "a plain one"),
            (
                "byte index 3 is not a char boundary; it is inside 'x' (bytes 2..4) of `Pay ``Example`` now`",
                "byte index 3 is not a char boundary; it is inside 'x' (bytes 2..4) of ...",
            ),
            (
                r#"called `Result::unwrap()` on an `Err` value: Os { message: "C:\\Users\\ExampleUser is gone" }"#,
                "called ... value: Os { message: ... }",
            ),
            (r"no C:\Users\ExampleUser\notes.txt here", "no ... here"),
        ] {
            assert_eq!(unquoted(said), written);
        }
        for (file, named) in [
            (
                r"D:\work\src\rust\crates\car-ui\src\tree.rs",
                "crates/car-ui/src/tree.rs",
            ),
            (
                r"C:\Users\ExampleUser\.cargo\registry\windows-1\src\core.rs",
                "windows-1/src/core.rs",
            ),
            ("a.rs", "a.rs"),
        ] {
            assert_eq!(source(file), named);
        }
    }

    #[test]
    fn a_window_that_lost_only_its_own_corner_is_not_a_step_nearer_its_end() {
        let home = Home::new();
        follow(&home.0);
        let edge = Event::Fault(Fault::Edge(DrawError {
            step: "the edge",
            code: 1,
        }));
        for _ in 0..9 {
            heard(&edge);
        }
        heard(&Event::Close);
        assert!(!over());
        for left in (0..MOST_IN_A_MINUTE).rev() {
            assert!(!over(), "{left}");
            heard(&Event::Fault(Fault::Panicked));
        }
        assert!(over());
        assert_eq!(home.written().matches("the edge: 0x00000001").count(), 9);
        assert_eq!(home.written().matches("a panic\n").count(), 5);
    }
}
