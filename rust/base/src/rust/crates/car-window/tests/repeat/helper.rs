//! The installed core as the Dashboard starts it - `bridge serve`, or `bridge <command>` once - answering what
//! tests/golden/bridge has, as tests/repeat/world.rs says: this same program under the core's name.
use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use car_machine::json::{self, Options, Str, Value};

/// What it is to do with the next request, written by the test beside the installation, one word a line.
pub const MODE: &str = "mode.txt";
/// How often each command was asked, written by it.
pub const ASKED: &str = "asked.txt";
/// A letter for each time this program was started as the window again.
pub const STARTED: &str = "started.txt";

/// The window's program started for another look in this one's place: it never stands, and the first one goes on.
pub fn replacement() -> i32 {
    use std::fs::OpenOptions;
    let program = std::env::current_exe().expect("this program");
    let told = program.with_file_name(STARTED);
    let told = OpenOptions::new().create(true).append(true).open(told);
    i32::from(told.and_then(|mut told| told.write_all(b"x")).is_err()) + 3
}

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(&Str::new(key)),
        _ => None,
    }
}
fn text(value: &Value) -> String {
    json::to_string(value, &Options::wire()).expect("JSON")
}

/// An edition's own answer to a command, whether what it waits for is still to come (the word `waits`), or None for what is
/// recorded for both.
pub type More = fn(&str, bool) -> Option<String>;

pub struct Helper {
    root: PathBuf,
    golden: PathBuf,
    more: More,
    kept: BTreeMap<String, String>,
    dashboards: Vec<String>,
    asked: BTreeMap<String, usize>,
}
impl Helper {
    pub fn new(more: More) -> Helper {
        let program = std::env::current_exe().expect("this program");
        let golden = Path::new(env!("CARGO_MANIFEST_DIR"));
        let golden = golden.ancestors().find_map(|each| {
            let folder = each.join("tests/golden/bridge");
            folder.is_dir().then_some(folder)
        });
        let mut helper = Helper {
            // <root>\app\bin\codex-auto-resume.exe
            root: program.ancestors().nth(3).expect("a root").to_owned(),
            golden: golden.expect("the recorded answers"),
            more,
            kept: BTreeMap::new(),
            dashboards: Vec::new(),
            asked: BTreeMap::new(),
        };
        helper.dashboards = helper.changed();
        helper
    }
    fn golden(&self, command: &str) -> Option<Value> {
        let text = std::fs::read_to_string(self.golden.join(format!("{command}.json"))).ok()?;
        let file = json::from_str(&text).ok()?;
        let Some(Value::Array(cases)) = get(&file, "cases") else {
            return None;
        };
        get(cases.first()?, "reply").cloned()
    }
    /// Three Dashboards after one another, as repeatwindow.py has them: as it is, with the first recovery gone to History,
    /// and with none waiting.
    fn changed(&self) -> Vec<String> {
        let own = (self.more)("dashboard", false).and_then(|text| json::from_str(&text).ok());
        let whole = own.or_else(|| self.golden("dashboard"));
        let whole = whole.expect("a Dashboard");
        let rows = |value: &Value, key| match get(value, key) {
            Some(Value::Array(rows)) => rows.clone(),
            _ => Vec::new(),
        };
        let with = |changes: Vec<(&str, Vec<Value>)>| {
            let mut one = whole.clone();
            if let Value::Object(map) = &mut one {
                for (key, rows) in changes {
                    map.insert(Str::new(key), Value::Array(rows));
                }
            }
            text(&one)
        };
        let (mut pending, mut history) = (rows(&whole, "pending"), rows(&whole, "history"));
        let gone = pending.remove(0);
        history.insert(0, gone);
        vec![
            text(&whole),
            with(vec![("pending", pending), ("history", history)]),
            with(vec![("pending", Vec::new())]),
        ]
    }
    /// What is recorded, with the look the installation's own file has.
    fn settings(&self) -> String {
        let mut reply = self.golden("settings").expect("settings");
        let file = std::fs::read_to_string(self.root.join("config/settings.json"));
        let own = json::from_str(&file.unwrap_or_default()).unwrap_or(Value::Null);
        for part in ["result", "settings"] {
            let Value::Object(map) = &mut reply else {
                break;
            };
            if let Some(Value::Object(settings)) = map.get_mut(&Str::new(part)) {
                for key in ["theme", "design", "reduce_motion"] {
                    if let Some(value) = get(&own, key) {
                        settings.insert(Str::new(key), value.clone());
                    }
                }
            }
        }
        text(&reply)
    }
    fn mode(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.root.join(MODE)).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }
    fn answer(&mut self, command: &str) -> String {
        *self.asked.entry(command.to_owned()).or_default() += 1;
        let told: String = self
            .asked
            .iter()
            .map(|(command, count)| format!("{command} {count}\n"))
            .collect();
        let _ = std::fs::write(self.root.join(ASKED), told);
        let mode = self.mode();
        let is = |word: &str| mode.iter().any(|line| line == word);
        if is("late") {
            std::thread::sleep(Duration::from_millis(700));
        }
        if is("dies") && command == "dashboard" {
            std::process::exit(1);
        }
        if is("fails") && !matches!(command, "strings" | "describe" | "settings") {
            return r#"{"ok":false,"error":"Example","error_code":"example"}"#.into();
        }
        if command == "dashboard" {
            let at = mode.iter().find_map(|line| line.strip_prefix("rows "));
            let at: usize = at.and_then(|at| at.parse().ok()).unwrap_or(0);
            return self.dashboards[at % 3].clone();
        }
        if command == "settings" {
            return self.settings();
        }
        if is("waits")
            && let Some(reply) = (self.more)(command, true)
        {
            return reply;
        }
        if let Some(found) = self.kept.get(command) {
            return found.clone();
        }
        let golden = self.golden(command).map(|reply| text(&reply));
        let reply = (self.more)(command, false).or(golden);
        let reply = reply.unwrap_or_else(|| r#"{"ok":true,"result":{}}"#.into());
        self.kept.insert(command.to_owned(), reply.clone());
        reply
    }
    /// `args` after `bridge`.
    pub fn run(mut self, args: &[String]) -> i32 {
        let mut out = std::io::stdout();
        if args.first().map(String::as_str) != Some("serve") {
            let _ = std::io::stdin().read_to_end(&mut Vec::new());
            let reply = self.answer(args.first().map_or("", String::as_str));
            return i32::from(writeln!(out, "{reply}").is_err());
        }
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let Ok(asked) = json::from_str(&line) else {
                return 1;
            };
            let id = get(&asked, "id").map(text).unwrap_or_default();
            let command = match get(&asked, "command") {
                Some(Value::Str(name)) => name.as_str().unwrap_or_default().to_owned(),
                _ => return 1,
            };
            let reply = self.answer(&command);
            if writeln!(out, r#"{{"id":{id},"reply":{reply}}}"#).is_err() || out.flush().is_err() {
                return 1;
            }
        }
        0
    }
}
