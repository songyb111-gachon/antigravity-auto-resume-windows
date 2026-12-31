//! The number line: on time by a clock of the test's own, after a restart, with a reading that fails, within its size,
//! and nothing in it but the allowed words and digits.

use super::*;
use std::cell::Cell;
use std::rc::Rc;

/// Every reading answered, unless `missing` names it (or `panics`).
#[derive(Default)]
struct Script {
    missing: Vec<&'static str>,
    panics: Rc<Cell<bool>>,
    awake: Rc<Cell<f64>>,
}

impl Script {
    fn say(&self, name: &str, value: u64) -> Option<u64> {
        assert!(!self.panics.get(), "a reading that panics");
        (!self.missing.contains(&name)).then_some(value)
    }
}

impl Readings for Script {
    fn private(&self) -> Option<u64> {
        self.say("private", 31_457_280)
    }
    fn heap(&self) -> Option<(u64, u64)> {
        self.say("heap", 6_291_456).map(|heap| (heap, 9_437_184))
    }
    fn sqlite(&self) -> Option<u64> {
        self.say("sqlite", 262_144)
    }
    fn handles(&self) -> Option<u64> {
        self.say("handles", 412)
    }
    fn gdi(&self) -> Option<u64> {
        self.say("gdi", 61)
    }
    fn user(&self) -> Option<u64> {
        self.say("user", 24)
    }
    fn threads(&self) -> Option<u64> {
        self.say("threads", 21)
    }
    fn started(&self) -> Option<u64> {
        self.say("start", 1_797_763_199)
    }
    fn awake(&self) -> Option<f64> {
        (!self.missing.contains(&"awake")).then(|| self.awake.get())
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let at = std::env::temp_dir().join(format!("car-numbers-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).expect("a scratch folder");
        Folder(at)
    }
    fn lines(&self) -> Vec<String> {
        std::fs::read_to_string(self.0.join(FILE))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn counts() -> &'static Counts {
    Box::leak(Box::default())
}

fn numbers(folder: &Folder, counts: &'static Counts, script: Script, now: f64) -> Numbers {
    Numbers::new(
        &folder.0.to_string_lossy(),
        "0.6.28-beta.1",
        false,
        counts,
        Box::new(script),
        now,
    )
}

fn host(managed: i64, collections: i64, popups: i64) -> Map {
    let mut fields = Map::new();
    for (name, value) in [
        ("managed", managed),
        ("collections", collections),
        ("popups", popups),
    ] {
        fields.insert(name.into(), Value::from(value));
    }
    fields
}

fn parsed(line: &str) -> Map {
    car_machine::compat::loads(line)
        .expect("JSON")
        .into_object()
        .unwrap_or_else(|other| panic!("no object: {other:?}"))
}

fn whole(map: &Map, name: &str) -> Option<i64> {
    match map.get(name)? {
        Value::Int(number) => number.as_i64(),
        other => panic!("{name} is {other:?}"),
    }
}

fn inner(map: &Map, name: &str) -> Map {
    match map.get(name) {
        Some(Value::Object(map)) => map.clone(),
        other => panic!("{name} is {other:?}"),
    }
}

fn keys(map: &Map) -> Vec<String> {
    map.iter()
        .map(|(key, _)| key.as_str().expect("text").to_owned())
        .collect()
}

/// Refuses anything in a line but the closed words, digits and JSON's own marks; `version` is the one text value.
fn allowed(line: &str) -> Result<(), String> {
    let mut words: Vec<&str> = vec![
        "at",
        "start",
        "version",
        "plug",
        "awake",
        "private",
        "heap",
        "committed",
        "sqlite",
        "net",
        "gc",
        "handles",
        "gdi",
        "user",
        "threads",
        "ran",
        "reached",
        "popup",
        // the words a version may hold
        "alpha",
        "beta",
        "rc",
    ];
    words.extend(WORK.iter().map(|(_, name)| *name));
    words.extend(STATES);
    let word = |c: char| c.is_ascii_lowercase() || c == '_';
    for found in line.split(|c: char| !word(c)).filter(|w| !w.is_empty()) {
        if !words.contains(&found) {
            return Err(format!("the word {found:?}"));
        }
    }
    match line
        .chars()
        .find(|c| !word(*c) && !c.is_ascii_digit() && !"{}\":, .-".contains(*c))
    {
        Some(other) => Err(format!("the character {other:?}")),
        None => Ok(()),
    }
}

#[test]
fn a_line_is_written_every_ten_minutes_and_never_between() {
    let folder = Folder::new("time");
    let mut numbers = numbers(&folder, counts(), Script::default(), 1_000.0);
    assert_eq!(numbers.look(1_000.0, 5_000.0), 600.0);
    assert_eq!(numbers.look(1_599.0, 5_599.0), 1.0);
    assert!(folder.lines().is_empty());
    assert_eq!(numbers.look(1_600.0, 5_600.0), 600.0);
    // Seen 30 s late: the one after it is still due at its own time.
    assert_eq!(numbers.look(2_230.0, 6_230.0), 570.0);
    assert_eq!(numbers.look(2_799.0, 6_799.0), 1.0);
    let at: Vec<_> = folder
        .lines()
        .iter()
        .map(|line| whole(&parsed(line), "at"))
        .collect();
    assert_eq!(at, [Some(5_600), Some(6_230)]);
    // Slept through five hours: one line, and the next ten minutes later.
    assert_eq!(numbers.look(20_000.0, 24_000.0), 600.0);
    assert_eq!(folder.lines().len(), 3);
}

#[test]
fn the_whole_line_as_it_is_written() {
    let folder = Folder::new("whole");
    let counts = counts();
    let awake = Rc::new(Cell::new(50.0));
    let script = Script {
        awake: Rc::clone(&awake),
        ..Script::default()
    };
    let mut numbers = numbers(&folder, counts, script, 0.0);
    for at in 0..20 {
        counts.tick(at != 3);
    }
    counts.ran(Work::Wake);
    for kind in [
        "surfaces", "snapshot", "snapshot", "strings", "settings", "notice", "demo", "close",
        "ended",
    ] {
        counts.event(kind);
    }
    let mut shown = Map::new();
    shown.insert("shown".into(), Value::Bool(true));
    use crate::api::Act;
    counts.acted(Act::NoticeComplete(&shown));
    counts.acted(Act::NoticeComplete(&Map::new()));
    counts.acted(Act::Popup(&Map::new()));
    counts.acted(Act::Log(&Map::new()));
    counts.acted(Act::Numbers(&Map::new()));
    counts.reached("waiting_reset");
    counts.reached("waiting_reset");
    counts.reached("submitting");
    counts.reached("skipped");
    counts.host(&host(4_194_304, 3, 2), 590.0);
    awake.set(649.9);
    numbers.look(600.0, 1_797_763_800.7);
    assert_eq!(
        folder.lines(),
        [
            r#"{"at": 1797763800, "start": 1797763199, "version": "0.6.28-beta.1", "plug": 0, "awake": 599, "private": 31457280, "heap": 6291456, "committed": 9437184, "sqlite": 262144, "net": 4194304, "gc": 3, "handles": 412, "gdi": 61, "user": 24, "threads": 21, "ran": {"tick": 20, "failed": 1, "wake": 1, "snapshot": 2, "strings": 1, "settings": 1, "notice": 1, "demo": 1, "card": 1, "action": 3, "popup": 2}, "reached": {"submitting": 1, "waiting_reset": 2}}"#
        ]
    );
    // The next line counts from this one.
    counts.tick(true);
    counts.host(&host(4_194_304, 4, 5), 1_190.0);
    numbers.look(1_200.0, 1_797_764_400.0);
    let next = parsed(&folder.lines()[1]);
    let ran = inner(&next, "ran");
    assert_eq!(whole(&ran, "tick"), Some(1));
    assert_eq!(whole(&ran, "snapshot"), Some(0));
    assert_eq!(whole(&ran, "popup"), Some(3));
    assert!(inner(&next, "reached").is_empty());
    for line in folder.lines() {
        assert_eq!(allowed(&line), Ok(()), "{line}");
    }
}

#[test]
fn the_check_of_the_words_refuses_what_a_line_must_never_hold() {
    for bad in [
        r#"{"at": 1, "title": "x"}"#,
        r#"{"at": 1, "home": "C:\\Users\\ExampleUser"}"#,
        r#"{"account": 1}"#,
        r#"{"version": "0.6.28 ExampleUser"}"#,
        r#"{"at": 1, "x": "0f3a/9"}"#,
        "{\"at\": 1, \"\u{d55c}\": 1}",
    ] {
        assert!(allowed(bad).is_err(), "{bad}");
    }
}

#[test]
fn every_state_is_counted_and_only_a_version_is_a_version() {
    let counts = counts();
    for state in STATES {
        counts.reached(state);
    }
    assert!(counts.now().reached.iter().all(|count| *count == 1));
    for (at, (work, _)) in WORK.iter().enumerate() {
        assert_eq!(*work as usize, at);
    }
    for good in ["0.6.28", "0.6.28-beta", "0.6.28-beta.12", "1.0.0-alpha.1"] {
        assert_eq!(plain_version(good).as_deref(), Some(good));
    }
    for bad in [
        "",
        "unknown",
        "0.6.28-ExampleUser",
        "0.6.28-beta.x",
        "0.6.28\n",
        "0..6",
        "C:\\x",
    ] {
        assert_eq!(plain_version(bad), None, "{bad:?}");
    }
}

#[test]
fn what_cannot_be_read_is_left_out() {
    let all = [
        "start", "private", "heap", "sqlite", "handles", "gdi", "user", "threads", "awake",
    ];
    for name in all {
        let folder = Folder::new(&format!("without-{name}"));
        let script = Script {
            missing: vec![name],
            ..Script::default()
        };
        numbers(&folder, counts(), script, 0.0).look(600.0, 9_000.0);
        let line = parsed(&folder.lines()[0]);
        assert!(!keys(&line).contains(&name.to_owned()), "{name}: {line:?}");
        assert_eq!(
            keys(&line).contains(&"committed".to_owned()),
            name != "heap"
        );
        // Every other reading is still there.
        for other in all.iter().filter(|other| **other != name) {
            assert!(keys(&line).contains(&(*other).to_owned()), "{other}");
        }
    }
}

#[test]
fn the_host_s_numbers_are_left_out_where_it_gave_none_or_old_ones() {
    let folder = Folder::new("host");
    let counts = counts();
    let mut numbers = numbers(&folder, counts, Script::default(), 0.0);
    numbers.look(600.0, 9_000.0);
    counts.host(&host(1_000, 1, 2), 1_200.0 - HOST_FRESH - 1.0);
    numbers.look(1_200.0, 9_600.0);
    for line in folder.lines() {
        let line = parsed(&line);
        for name in ["net", "gc"] {
            assert!(!keys(&line).contains(&name.to_owned()), "{name}: {line:?}");
        }
        assert!(!keys(&inner(&line, "ran")).contains(&"popup".to_owned()));
    }
    // The openings the line without them left out are in the next one that has them.
    counts.host(&host(1_000, 1, 3), 1_790.0);
    numbers.look(1_800.0, 10_200.0);
    let line = parsed(&folder.lines()[2]);
    assert_eq!(whole(&line, "net"), Some(1_000));
    assert_eq!(whole(&inner(&line, "ran"), "popup"), Some(3));
    // A host that could not say its heap: no 0.
    counts.host(&host(0, 1, 3), 2_390.0);
    numbers.look(2_400.0, 10_800.0);
    let line = parsed(&folder.lines()[3]);
    assert_eq!((whole(&line, "net"), whole(&line, "gc")), (None, Some(1)));
}

#[test]
fn a_restarted_watcher_adds_to_the_same_file_and_counts_anew() {
    let folder = Folder::new("restart");
    let first = counts();
    first.tick(true);
    numbers(&folder, first, Script::default(), 0.0).look(600.0, 9_000.0);
    let second = counts();
    let mut again = numbers(&folder, second, Script::default(), 50.0);
    second.tick(true);
    second.tick(true);
    again.look(649.0, 9_700.0);
    assert_eq!(folder.lines().len(), 1);
    again.look(650.0, 9_701.0);
    let lines = folder.lines();
    assert_eq!(lines.len(), 2, "the line from before the restart stays");
    assert_eq!(whole(&inner(&parsed(&lines[1]), "ran"), "tick"), Some(2));
}

#[test]
fn a_reading_that_panics_costs_its_line_and_loses_no_count() {
    let folder = Folder::new("panic");
    let panics = Rc::new(Cell::new(true));
    let counts = counts();
    let script = Script {
        panics: Rc::clone(&panics),
        ..Script::default()
    };
    let mut numbers = numbers(&folder, counts, script, 0.0);
    counts.tick(true);
    assert_eq!(numbers.look(600.0, 9_000.0), 600.0);
    assert!(folder.lines().is_empty());
    panics.set(false);
    counts.tick(true);
    numbers.look(1_200.0, 9_600.0);
    let line = parsed(&folder.lines()[0]);
    assert_eq!(whole(&inner(&line, "ran"), "tick"), Some(2));
}

#[test]
fn the_file_never_passes_its_limit_and_one_before_it_is_kept() {
    let folder = Folder::new("limit");
    let file = folder.0.join(FILE);
    std::fs::write(&file, vec![b'x'; LIMIT as usize - 10]).expect("a full file");
    let mut numbers = numbers(&folder, counts(), Script::default(), 0.0);
    numbers.look(600.0, 9_000.0);
    assert_eq!(folder.lines().len(), 1);
    let kept = folder.0.join("numbers.log.1");
    assert_eq!(std::fs::metadata(&kept).expect("kept").len(), LIMIT - 10);
    // Where the turn cannot be made, the line is not written: the limit holds.
    std::fs::write(&file, vec![b'x'; LIMIT as usize - 10]).expect("a full file");
    std::fs::remove_file(&kept).expect("removed");
    std::fs::create_dir_all(kept.join("in the way")).expect("a folder in its place");
    numbers.look(1_200.0, 9_600.0);
    assert_eq!(std::fs::metadata(&file).expect("there").len(), LIMIT - 10);
}

/// The product's own world: its first wait sets the clock, and when the line is due it is this process's, in the
/// installation's logs folder, with every number Windows and SQLite have for it.
#[test]
fn the_watcher_writes_its_own_line_into_its_logs_folder() {
    use crate::watchloop::World;
    car_platform::powerdown::refuse_power_actions();
    let folder = Folder::new("app");
    let home = folder.0.join("home");
    std::fs::create_dir_all(&home).expect("a scratch home");
    let root = folder.0.join("app").to_string_lossy().into_owned();
    let paths = crate::app::paths(Some(&home.to_string_lossy()), &root).expect("paths");
    let file = Path::new(&paths.logs_dir).join(FILE);
    // Held open, so that SQLite has something to count whatever else this test binary runs.
    let connection = car_store::session::connect(&folder.0.join("held.sqlite")).expect("sqlite");
    let _ = connection.execute_batch("CREATE TABLE t (x)");
    let mut app = crate::app::App::new(crate::app::Start {
        plug: std::sync::Arc::new(car_policy::plug::Guarded::null()),
        paths,
        project_root: root.clone(),
        codex_home: folder.0.join("codex").to_string_lossy().into_owned(),
        host: std::sync::Arc::new(car_control::host::SystemHost::new(&root)),
        events: std::sync::Arc::new(crate::events::Events::new()),
        maker: Box::new(crate::app::NotJoined),
        popup: crate::surface::new_popup(),
    });
    let wait = app.numbers().expect("the product keeps a line");
    assert!((599.0..=EVERY).contains(&wait), "{wait}");
    assert!(!file.exists());
    COUNTS.host(&host(4_194_304, 3, 2), crate::clock::monotonic());
    let numbers = app.numbers.as_mut().expect("made");
    assert!(!numbers.plug);
    numbers.due = crate::clock::monotonic();
    let wait = app.numbers().expect("a line");
    assert!((599.0..=EVERY).contains(&wait), "{wait}");
    let written = std::fs::read_to_string(&file).expect("the line");
    assert_eq!(written.lines().count(), 1);
    assert_eq!(allowed(written.trim_end()), Ok(()), "{written}");
    let line = parsed(written.trim_end());
    for name in [
        "private",
        "heap",
        "committed",
        "sqlite",
        "net",
        "gc",
        "handles",
        "threads",
        "start",
    ] {
        assert!(
            whole(&line, name).is_some_and(|n| n > 0),
            "{name}: {written}"
        );
    }
    let (start, at) = (whole(&line, "start"), whole(&line, "at"));
    assert!(start <= at && at.zip(start).is_some_and(|(at, start)| at - start < 3_600));
    drop(connection);
}

/// Where the work is counted: the events queued for the host, the host's actions, the engine's log.
#[test]
fn the_watcher_s_own_paths_count_their_work() {
    let before = COUNTS.now();
    crate::events::Events::new().queue_settings(&Value::Object(Map::new()));
    let folder = Folder::new("paths");
    let log = crate::join::SharedLog::new(
        car_config::logbook::Logbook::open(
            &folder.0.join("auto-resume.log").to_string_lossy(),
            "",
            STATES,
        ),
        crate::clock::LogClock::here(),
    );
    log.engine(None, "recovered", &car_machine::json::NULL);
    let after = COUNTS.now();
    let ran = |work: Work| after.ran[work as usize] - before.ran[work as usize];
    assert!(ran(Work::Settings) >= 1);
    let state = STATES.binary_search(&"recovered").expect("a state");
    assert!(after.reached[state] > before.reached[state]);
}
