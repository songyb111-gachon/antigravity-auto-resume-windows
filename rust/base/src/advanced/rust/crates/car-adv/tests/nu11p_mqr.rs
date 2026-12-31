//! Seat nu11p (v0.6.27 beta.3, NU11-13-DESIGN 1.6): the MQR probe, end to end over a stand-in engine and scratch homes.
//!
//! Its own harness (`harness = false`), as car-codex's nu11_route is: run with no arguments it is the test; started as
//! `codex.exe` (a copy in a scratch bin folder) it is the engine, scripted by `mqr.json` beside it. The engine writes
//! the queue's database in `CODEX_HOME` as Codex does (a queued row, then the answer), and the test's own "app"
//! (what the clock's sleeps run) moves queued rows into the history as the Codex app does when it takes them. It never
//! starts the real codex.exe, never reads the person's home, and no step waits for real: the probe's clock is simulated.
//! Arguments after `--` are name prefixes: only the checks whose names start with one of them run (the mutation runs
//! use that). Run: `cargo test --locked -p car-adv --test nu11p_mqr` (in src/advanced/rust/).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use car_adv::measure::{self, BackendView, Raised, Request, Seams, Timing, World};
use car_adv_machine::vocabulary::{Measurement, Verdict};
use car_codex::errors::{Error, Result};
use car_codex::system::System;
use car_codex::transport::Backend;
use car_machine::compat::loads;
use car_machine::json::{Map, Str, Value};

const THREAD: &str = "019a0000-0000-7000-8000-000000000001";
const ABSENT: &str = car_adv::measure::MQR_ABSENT_THREAD;
const CODEX: &str = "0.999.0";

struct Stand;

impl System for Stand {
    fn env(&self, _name: &str) -> Option<String> {
        None
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> Result<Value> {
        Err(Error::Os)
    }
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        Ok("OpenAI OpCo, LLC".to_owned())
    }
    fn own_pid(&self) -> i64 {
        i64::from(std::process::id())
    }
    fn monotonic(&self) -> f64 {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64()
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

// ------------------------------------------------------------------------------------------------ the homes' databases
fn quoted(text: &str) -> String {
    car_machine::json::to_string(&Value::from(text), &Default::default()).unwrap_or_default()
}

fn open(home: &Path, name: &str) -> rusqlite::Connection {
    rusqlite::Connection::open(home.join(name)).expect("a database")
}

fn make_home(home: &Path) {
    open(home, "state_5.sqlite")
        .execute_batch(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, source TEXT, thread_source TEXT, archived INTEGER, history_mode TEXT)",
        )
        .expect("state");
    let history = open(home, "thread_history_1.sqlite");
    history
        .execute_batch(
            "CREATE TABLE thread_turns (thread_id TEXT, turn_id TEXT, status TEXT, error_json TEXT, started_at INTEGER, \
             completed_at INTEGER, rollout_ordinal INTEGER, rollout_end_byte_offset INTEGER, first_user_item_id TEXT, \
             final_agent_item_id TEXT)",
        )
        .expect("turns");
    history
        .execute_batch(
            "CREATE TABLE thread_items (thread_id TEXT, turn_id TEXT, item_id TEXT, item_type TEXT, item_json TEXT, \
             rollout_ordinal INTEGER)",
        )
        .expect("items");
    open(home, "queue_1.sqlite")
        .execute_batch("CREATE TABLE queued_items (id TEXT, thread_id TEXT, payload_json TEXT)")
        .expect("queue");
}

/// What the engine writes where Codex queues an item: a row of the shape core reads.
fn queue_row(home: &Path, id: &str, thread: &str, words: &str, client: &str) {
    let payload = format!(
        "{{\"UserInput\": {{\"content\": [{{\"type\": \"text\", \"text\": {}}}], \"client_id\": \"{client}\"}}}}",
        quoted(words)
    );
    open(home, "queue_1.sqlite")
        .execute(
            "INSERT INTO queued_items VALUES (?1, ?2, ?3)",
            rusqlite::params![id, thread, payload],
        )
        .expect("a queued row");
}

/// One delivery: a turn of its own that the user message started, in the history.
fn deliver(home: &Path, thread: &str, words: &str, client: Option<&str>) {
    let history = open(home, "thread_history_1.sqlite");
    let n: i64 = history
        .query_row("SELECT count(*) FROM thread_turns", [], |row| row.get(0))
        .expect("a count");
    let turn = format!("019b0000-0000-7000-8000-{:012x}", n + 1);
    let item = format!("019d0000-0000-7000-8000-{:012x}", n + 1);
    let who = client.map_or(String::new(), |id| format!(", \"clientId\": \"{id}\""));
    let json = format!(
        "{{\"type\": \"userMessage\", \"id\": \"{item}\", \"content\": [{{\"type\": \"text\", \"text\": {}}}]{who}}}",
        quoted(words)
    );
    history
        .execute(
            "INSERT INTO thread_turns VALUES (?1, ?2, 'completed', NULL, 1790000000, 1790000100, ?3, 0, ?4, 'final')",
            rusqlite::params![thread, turn, n + 1, item],
        )
        .expect("a turn");
    history
        .execute(
            "INSERT INTO thread_items VALUES (?1, ?2, ?3, 'userMessage', ?4, ?5)",
            rusqlite::params![thread, turn, item, json, n + 1],
        )
        .expect("an item");
}

/// A turn of the person's that is still running (the latest one).
fn running_turn(home: &Path, thread: &str) {
    let history = open(home, "thread_history_1.sqlite");
    history
        .execute(
            "INSERT INTO thread_turns VALUES (?1, '019b0000-0000-7000-8000-0000000000f0', 'inProgress', NULL, 1790000000, NULL, 100, 0, NULL, NULL)",
            rusqlite::params![thread],
        )
        .expect("a running turn");
}

/// Where a hidden queue waits: the engine wrote the row and moved the database aside, so core's readers find no queue.
fn hidden(home: &Path) -> PathBuf {
    home.join("queue_1.sqlite.hidden")
}

fn hide_queue(home: &Path) {
    let _ = std::fs::rename(home.join("queue_1.sqlite"), hidden(home));
}

/// The queue back where core reads it (any empty database made in its place is dropped first).
fn unhide_queue(home: &Path) {
    if hidden(home).exists() {
        let _ = std::fs::remove_file(home.join("queue_1.sqlite"));
        let _ = std::fs::rename(hidden(home), home.join("queue_1.sqlite"));
    }
}

fn without_marker(words: &str) -> String {
    match (words.find("[codex-auto-resume:"), words.rfind(']')) {
        (Some(from), Some(to)) if to > from => format!("{}{}", &words[..from], &words[to + 1..]),
        _ => words.to_owned(),
    }
}

/// How the test's app takes what is queued.
#[derive(Clone, Copy, PartialEq)]
enum Take {
    Once,
    Twice,
    NoMarker,
    NoClient,
    Never,
}

fn app_takes(home: &Path, take: Take) {
    if take == Take::Never {
        return;
    }
    let queue = open(home, "queue_1.sqlite");
    let rows: Vec<(String, String, String)> = {
        let mut statement = queue
            .prepare("SELECT id, thread_id, payload_json FROM queued_items")
            .expect("a query");
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("rows")
            .filter_map(std::result::Result::ok)
            .collect()
    };
    for (id, thread, payload) in rows {
        queue
            .execute(
                "DELETE FROM queued_items WHERE id = ?1",
                rusqlite::params![id],
            )
            .expect("taken");
        let Ok(Value::Object(map)) = &loads(&payload) else {
            continue;
        };
        let Some(Value::Object(input)) = map.get("UserInput") else {
            continue;
        };
        let words = match input.get("content") {
            Some(Value::Array(items)) => match items.first() {
                Some(Value::Object(item)) => match item.get("text") {
                    Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
                    _ => String::new(),
                },
                _ => String::new(),
            },
            _ => String::new(),
        };
        let client = match input.get("client_id") {
            Some(Value::Str(text)) => text.as_str().map(str::to_owned),
            _ => None,
        };
        let client = client.as_deref().filter(|_| take != Take::NoClient);
        let words = if take == Take::NoMarker {
            without_marker(&words)
        } else {
            words
        };
        deliver(home, &thread, &words, client);
        if take == Take::Twice {
            deliver(home, &thread, &words, client);
        }
    }
}

// ------------------------------------------------------------------------------------------------ the engine's part
fn beside() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

fn script() -> Map {
    let text = std::fs::read_to_string(beside().join("mqr.json")).unwrap_or_default();
    loads(&text)
        .ok()
        .and_then(|v| v.into_object().ok())
        .unwrap_or_default()
}

fn said(script: &Map, key: &str) -> String {
    match script.get(key) {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

fn log(line: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(beside().join("mqr.log"))
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Codex's whole schema, small: the three sane methods, filler to fifty, and the queue's methods as `kind` says.
fn document(kind: &str) -> String {
    let method = |name: &str, params: Option<&str>| match params {
        Some(params) => format!(
            "{{\"properties\": {{\"method\": {{\"enum\": [{}]}}, \"params\": {params}}}}}",
            quoted(name)
        ),
        None => format!(
            "{{\"properties\": {{\"method\": {{\"enum\": [{}]}}}}}}",
            quoted(name)
        ),
    };
    let mut items = vec![
        method("initialize", None),
        method("thread/resume", None),
        method("turn/start", None),
    ];
    for n in 0..60 {
        items.push(method(&format!("filler/{n}"), None));
    }
    let add = "{\"$ref\": \"#/definitions/v2/ThreadQueueAddParams\"}";
    if kind != "no_add" {
        items.push(method("thread/queue/add", Some(add)));
    }
    if kind != "no_delete" {
        items.push(method("thread/queue/delete", None));
    }
    let fields = match kind {
        "no_input" => "{\"threadId\": {}, \"clientUserMessageId\": {}}",
        "no_client" => "{\"threadId\": {}, \"input\": {}}",
        _ => "{\"threadId\": {}, \"input\": {}, \"clientUserMessageId\": {}}",
    };
    format!(
        "{{\"definitions\": {{\"ClientRequest\": {{\"oneOf\": [{}]}}, \"v2\": {{\"ThreadQueueAddParams\": \
         {{\"properties\": {fields}}}}}}}}}",
        items.join(", ")
    )
}

fn schema(args: &[String], script: &Map) -> i32 {
    let kind = said(script, "schema");
    let experimental = args.iter().any(|each| each == "--experimental");
    let kind = match kind.as_str() {
        "" => "pass".to_owned(),
        "none" => return 2,
        "plain_only" if experimental => return 2,
        "plain_only" => "pass".to_owned(),
        _ => kind,
    };
    let Some(out) = args
        .iter()
        .position(|each| each == "--out")
        .and_then(|at| args.get(at + 1))
    else {
        return 2;
    };
    let file = Path::new(out).join("codex_app_server_protocol.schemas.json");
    let _ = std::fs::write(file, document(&kind));
    0
}

fn text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

fn error_line(id: &str, code: &str) -> String {
    format!("{{\"error\": {{\"code\": {code}, \"message\": \"no\"}}, \"id\": {id}}}")
}

/// The engine's answer to one `thread/queue/add`.
fn on_add(script: &Map, home: &Path, params: &Value, id: &str) -> String {
    let Value::Object(params) = params else {
        return error_line(id, "-32602");
    };
    let thread = text_of(params.get("threadId"));
    let client = text_of(params.get("clientUserMessageId"));
    let words = match params.get("input") {
        Some(Value::Array(items)) => match items.first() {
            Some(Value::Object(item)) => text_of(item.get("text")),
            _ => String::new(),
        },
        _ => String::new(),
    };
    let logged = std::fs::read_to_string(beside().join("mqr.log")).unwrap_or_default();
    let adds: Vec<&str> = logged
        .lines()
        .filter(|line| line.contains("thread/queue/add"))
        .collect();
    let n = adds.len();
    // This add's place among the adds to the conversation, and whether its client id was added before (R4b's second).
    let in_thread = adds.iter().filter(|line| line.contains(THREAD)).count();
    let repeated = adds
        .iter()
        .filter(|line| !client.is_empty() && line.contains(&client))
        .count()
        > 1;
    let from = match script.get("add_from") {
        Some(Value::Int(from)) => from.as_i64().unwrap_or(1),
        _ => 1,
    };
    let queued = format!("019e0000-0000-7000-8000-{:012x}", n + 0xa0);
    let other = format!("019f0000-0000-7000-8000-{:012x}", n + 0xa0);
    let result = |shown: &str| {
        format!("{{\"id\": {id}, \"result\": {{\"queuedSubmissionId\": \"{shown}\"}}}}")
    };
    let mode = if thread == ABSENT {
        let mode = said(script, "r4");
        if mode.is_empty() {
            "refuse".to_owned()
        } else {
            mode
        }
    } else if repeated {
        let mode = said(script, "r4b");
        if mode.is_empty() {
            "refuse".to_owned()
        } else {
            mode
        }
    } else if i64::try_from(in_thread).unwrap_or(i64::MAX) < from {
        "accept".to_owned()
    } else {
        let mode = said(script, "add");
        if mode.is_empty() {
            "accept".to_owned()
        } else {
            mode
        }
    };
    match mode.as_str() {
        "accept" => {
            queue_row(home, &queued, &thread, &words, &client);
            result(&queued)
        }
        "wrong_id" => {
            queue_row(home, &queued, &thread, &words, &client);
            result(&other)
        }
        "no_marker" => {
            queue_row(home, &queued, &thread, &without_marker(&words), &client);
            result(&queued)
        }
        "hidden" => {
            queue_row(home, &queued, &thread, &words, &client);
            hide_queue(home);
            result(&queued)
        }
        "taken_at_once" => {
            deliver(home, &thread, &words, Some(&client));
            result(&queued)
        }
        "refuse" => error_line(id, "-32600"),
        "queued" => {
            queue_row(home, &queued, &thread, &words, &client);
            error_line(id, "-32600")
        }
        "silent" => String::new(),
        other => match other.strip_prefix("code:") {
            Some(code) => error_line(id, code),
            None => error_line(id, "-32600"),
        },
    }
}

fn on_delete(script: &Map, home: &Path, params: &Value, id: &str) -> String {
    let Value::Object(params) = params else {
        return error_line(id, "-32602");
    };
    let (thread, queued) = (
        text_of(params.get("threadId")),
        text_of(params.get("queuedSubmissionId")),
    );
    unhide_queue(home);
    // R4b's own items (a client id added twice) follow `r4b_delete`; the step's follow `delete`.
    let client: Option<String> = open(home, "queue_1.sqlite")
        .query_row(
            "SELECT payload_json FROM queued_items WHERE id = ?1",
            rusqlite::params![queued],
            |row| row.get(0),
        )
        .ok()
        .and_then(|payload: String| match &loads(&payload) {
            Ok(Value::Object(map)) => match map.get("UserInput") {
                Some(Value::Object(input)) => Some(text_of(input.get("client_id"))),
                _ => None,
            },
            _ => None,
        });
    let r4b = client.is_some_and(|client| {
        !client.is_empty()
            && std::fs::read_to_string(beside().join("mqr.log"))
                .unwrap_or_default()
                .lines()
                .filter(|line| line.contains("thread/queue/add") && line.contains(&client))
                .count()
                > 1
    });
    let mode = said(script, if r4b { "r4b_delete" } else { "delete" });
    let remove = || {
        let queue = open(home, "queue_1.sqlite");
        let words: Option<String> = queue
            .query_row(
                "SELECT payload_json FROM queued_items WHERE id = ?1",
                rusqlite::params![queued],
                |row| row.get(0),
            )
            .ok();
        let _ = queue.execute(
            "DELETE FROM queued_items WHERE id = ?1",
            rusqlite::params![queued],
        );
        words
    };
    let deleted = |yes: bool| format!("{{\"id\": {id}, \"result\": {{\"deleted\": {yes}}}}}");
    match mode.as_str() {
        "refused" => deleted(false),
        "lie" => deleted(true),
        "gone" => {
            let _ = remove();
            deleted(false)
        }
        "ghost" => {
            // Confirmed, gone from the queue - and delivered all the same.
            if let Some(payload) = remove()
                && let Ok(Value::Object(map)) = &loads(&payload)
                && let Some(Value::Object(input)) = map.get("UserInput")
                && let Some(Value::Array(items)) = input.get("content")
                && let Some(Value::Object(item)) = items.first()
            {
                deliver(home, &thread, &text_of(item.get("text")), None);
            }
            deleted(true)
        }
        _ => {
            let _ = remove();
            deleted(true)
        }
    }
}

fn server(script: &Map) {
    if said(script, "open") == "fail" {
        return;
    }
    let home_text = std::env::var("CODEX_HOME").unwrap_or_default();
    let home = PathBuf::from(&home_text);
    let mut stdout = std::io::stdout().lock();
    for line in std::io::stdin().lines() {
        let Ok(line) = line else { break };
        log(&format!("stdin {line}"));
        let Ok(Value::Object(message)) = &loads(&line) else {
            continue;
        };
        let (Some(Value::Str(method)), Some(id)) = (message.get("method"), message.get("id"))
        else {
            continue;
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let id = car_machine::json::to_string(id, &Default::default()).unwrap_or_default();
        let answer = match method.as_str().unwrap_or_default() {
            "initialize" => format!(
                "{{\"id\": {id}, \"result\": {{\"codexHome\": {}, \"platformOs\": \"windows\"}}}}",
                quoted(&home_text)
            ),
            "thread/queue/add" => on_add(script, &home, &params, &id),
            "thread/queue/delete" => on_delete(script, &home, &params, &id),
            _ => error_line(&id, "-32601"),
        };
        if answer.is_empty() {
            continue;
        }
        let _ = writeln!(stdout, "{answer}");
        let _ = stdout.flush();
    }
}

fn engine(args: &[String]) -> i32 {
    let script = script();
    let mut line = Map::new();
    line.insert(
        Str::from("args"),
        Value::Array(args.iter().map(|each| Value::from(each.as_str())).collect()),
    );
    log(&format!(
        "run {}",
        car_machine::json::to_string(&Value::Object(line), &Default::default()).unwrap_or_default()
    ));
    let positional: Vec<&str> = {
        let mut kept = Vec::new();
        let mut rest = args.iter();
        while let Some(each) = rest.next() {
            if each == "-c" {
                rest.next();
                continue;
            }
            kept.push(each.as_str());
        }
        kept
    };
    match positional.as_slice() {
        ["--version", ..] => {
            println!("codex-cli {CODEX}");
            0
        }
        ["queue", "--help", ..] => match said(&script, "help").as_str() {
            "flags" => {
                println!("Usage: codex queue --thread <THREAD> --message <MESSAGE>");
                0
            }
            _ => {
                println!("Usage: codex queue [OPTIONS] <PROMPT>");
                0
            }
        },
        ["queue", ..] => {
            println!("Queued message 019e0000-0000-7000-8000-000000000999 for thread {THREAD}.");
            0
        }
        ["app-server", "generate-json-schema", ..] => schema(args, &script),
        ["app-server", ..] => {
            server(&script);
            0
        }
        _ => 2,
    }
}

// ------------------------------------------------------------------------------------------------ the test's part
struct Rig {
    base: PathBuf,
    bin: PathBuf,
    home: PathBuf,
    evidence: PathBuf,
}

impl Rig {
    fn new(case: &str, script: &str) -> Rig {
        let case: String = case
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let base =
            std::env::temp_dir().join(format!("car-v0627-nu11p-{}-{case}", std::process::id()));
        Rig::at(base, script)
    }

    fn at(base: PathBuf, script: &str) -> Rig {
        let _ = std::fs::remove_dir_all(&base);
        let (bin, home, evidence) = (base.join("bin"), base.join("home"), base.join("evidence"));
        for folder in [&bin, &home, &evidence] {
            std::fs::create_dir_all(folder).expect("a scratch folder");
        }
        std::fs::copy(
            std::env::current_exe().expect("this test"),
            bin.join("codex.exe"),
        )
        .expect("the engine copy");
        make_home(&home);
        let rig = Rig {
            base,
            bin,
            home,
            evidence,
        };
        rig.script(script);
        rig
    }

    fn script(&self, script: &str) {
        std::fs::write(self.bin.join("mqr.json"), script).expect("the script");
    }

    fn exe(&self) -> String {
        self.bin.join("codex.exe").to_string_lossy().into_owned()
    }

    fn log(&self) -> Vec<String> {
        std::fs::read_to_string(self.bin.join("mqr.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The requests the helper was sent for `method`.
    fn sent(&self, method: &str) -> usize {
        self.log()
            .iter()
            .filter(|line| line.starts_with("stdin ") && line.contains(&format!("\"{method}\"")))
            .count()
    }

    /// The runs of the engine with this word among their arguments.
    fn runs(&self, word: &str) -> usize {
        self.log()
            .iter()
            .filter(|line| line.starts_with("run ") && line.contains(&format!("\"{word}\"")))
            .count()
    }

    fn record(&self) -> String {
        std::fs::read_to_string(self.evidence.join("measurement-mqr.json")).unwrap_or_default()
    }

    fn queued(&self) -> i64 {
        unhide_queue(&self.home);
        open(&self.home, "queue_1.sqlite")
            .query_row("SELECT count(*) FROM queued_items", [], |row| row.get(0))
            .expect("a count")
    }

    fn delivered(&self) -> i64 {
        open(&self.home, "thread_history_1.sqlite")
            .query_row("SELECT count(*) FROM thread_items", [], |row| row.get(0))
            .expect("a count")
    }

    /// A record of an earlier run of the same Codex that held these steps (what a run carries).
    fn seed(&self, version: &str, flags: [bool; 3]) {
        let record = format!(
            "{{\"format\": \"codex-auto-resume-measurement/1\", \"step\": \"mqr\", \"verdict\": \"blocked\", \
             \"codex_version\": \"{version}\", \"observed\": {{\"r1_ok\": {}, \"r2_ok\": {}, \"r3_ok\": {}}}, \
             \"note\": \"still to run\"}}",
            flags[0], flags[1], flags[2]
        );
        std::fs::write(self.evidence.join("measurement-mqr.json"), record).expect("a record");
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// The ids the runs draw (never the same twice in this process, as random ids are not).
static IDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The run's clock: simulated, and every sleep runs the app.
struct Clock {
    now: f64,
    app: Box<dyn FnMut(f64)>,
}

impl World for Clock {
    fn time(&mut self) -> f64 {
        1_790_000_000.0 + self.now
    }
    fn monotonic(&mut self) -> f64 {
        1000.0 + self.now
    }
    fn sleep(&mut self, seconds: f64) {
        self.now += seconds;
        (self.app)(self.now);
    }
    fn uuid4(&mut self) -> String {
        let next = IDS.fetch_add(1, Ordering::SeqCst) + 1;
        format!("{:08x}-0000-4000-8000-000000000001", 0x019c_0000u32 + next)
    }
}

#[derive(Clone)]
struct Opts {
    /// Something holds the conversation (the app).
    held: bool,
    /// A turn of the person's is running in it.
    running: bool,
    thread: bool,
    yes: bool,
    take: Take,
    /// The simulated second the app takes what is queued from (0: at once).
    opens_at: f64,
    version: &'static str,
    route: bool,
    /// The simulated second a hidden queue comes back (never by default).
    unhide_at: f64,
}

impl Opts {
    /// R2: nothing holds the conversation; the person opens it after 30 seconds.
    fn not_held() -> Opts {
        Opts {
            held: false,
            running: false,
            thread: true,
            yes: false,
            take: Take::Once,
            opens_at: 30.0,
            version: CODEX,
            route: true,
            unhide_at: f64::INFINITY,
        }
    }

    /// R1: the app holds the idle conversation and takes at once.
    fn held() -> Opts {
        Opts {
            held: true,
            opens_at: 0.0,
            ..Opts::not_held()
        }
    }

    /// R3: the app holds it while a turn of the person's runs.
    fn running() -> Opts {
        Opts {
            running: true,
            ..Opts::held()
        }
    }
}

struct Ran {
    answer: std::result::Result<Map, Raised>,
    made: usize,
}

impl Ran {
    fn ok(&self) -> &Map {
        self.answer.as_ref().expect("a run")
    }

    fn verdict(&self) -> String {
        text_of(self.ok().get("verdict"))
    }

    fn seen(&self) -> Map {
        match self.ok().get("observed") {
            Some(Value::Object(map)) => map.clone(),
            _ => Map::new(),
        }
    }

    fn flag(&self, name: &str) -> Option<bool> {
        match self.seen().get(name) {
            Some(Value::Bool(found)) => Some(*found),
            _ => None,
        }
    }

    fn number(&self, name: &str) -> Option<i64> {
        match self.seen().get(name) {
            Some(Value::Int(found)) => found.as_i64(),
            _ => None,
        }
    }

    fn word(&self, name: &str) -> String {
        text_of(self.seen().get(name))
    }

    /// What the run said, for a check that did not hold.
    fn show(&self) -> String {
        match &self.answer {
            Ok(map) => {
                car_machine::json::to_string(&Value::Object(map.clone()), &Default::default())
                    .unwrap_or_default()
            }
            Err(raised) => format!("raised {raised:?}"),
        }
    }
}

fn backend_of(home: &Path, exe: &str) -> Backend {
    Backend::new(
        Arc::new(Stand),
        &home.to_string_lossy(),
        exe,
        false,
        "0.6.27-beta.3",
    )
}

/// One run of `measure mqr` over the rig, as the harness's `run` does it.
fn run(rig: &Rig, opts: &Opts) -> Ran {
    car_codex::transport::forget_schemas();
    if opts.running {
        running_turn(&rig.home, THREAD);
    }
    let made = Arc::new(AtomicUsize::new(0));
    let mut seams = Seams {
        backend: Some(BackendView {
            engine_version: Value::from(opts.version),
            codex_home: Some(rig.home.clone()),
            ..BackendView::default()
        }),
        ..Seams::default()
    };
    let users = if opts.held {
        vec![Value::from(1_i64)]
    } else {
        Vec::new()
    };
    seams.resource_users = Some(Box::new(move |_| Ok(users.clone())));
    if opts.route {
        let (home, exe, counted) = (rig.home.clone(), rig.exe(), Arc::clone(&made));
        seams.route = Some(Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(backend_of(&home, &exe))
        }));
    }
    let (home, take, opens_at, unhide_at) =
        (rig.home.clone(), opts.take, opts.opens_at, opts.unhide_at);
    let mut clock = Clock {
        now: 0.0,
        app: Box::new(move |now| {
            if now >= unhide_at {
                unhide_queue(&home);
            }
            if now >= opens_at {
                app_takes(&home, take);
            }
        }),
    };
    let thread = Value::from(THREAD);
    let request = Request {
        versions: None,
        product_version: "0.6.27-beta.3",
        windows_build: Some("10.0.26100"),
        thread: opts.thread.then_some(&thread),
        may_spend: opts.yes,
        directory: Some(&rig.evidence),
        timing: Timing::default(),
    };
    let answer = measure::run(Measurement::Mqr, &mut seams, request, &mut clock);
    Ran {
        answer,
        made: made.load(Ordering::SeqCst),
    }
}

fn plan(extra: &str) -> String {
    format!("{{{extra}}}")
}

struct Checks {
    only: Vec<String>,
    failed: Vec<String>,
    ran: usize,
}

impl Checks {
    fn wanted(&self, name: &str) -> bool {
        self.only.is_empty() || self.only.iter().any(|prefix| name.starts_with(prefix))
    }

    /// What a run said, printed beside a check that does not hold.
    fn shows(&self, ran: &Ran) {
        if std::env::var_os("NU11P_SHOW").is_some() {
            println!("     {}", ran.show());
        }
    }

    fn check(&mut self, name: &str, holds: bool) {
        self.ran += 1;
        println!("{} {name}", if holds { "ok  " } else { "FAIL" });

        if !holds {
            self.failed.push(name.to_owned());
        }
    }
}

// ------------------------------------------------------------------------------------------------ the checks
/// R2, R1 and R3 on one evidence directory: the first two are blocked with what is left, the third is the PASS.
fn pass_after_each_step_held(c: &mut Checks) {
    let rig = Rig::new("pass", &plan(""));
    let r2 = run(&rig, &Opts::not_held());
    c.check(
        "pass_after_each_step_held: R2 (not held) holds and leaves R1 and R3",
        r2.verdict() == "blocked"
            && r2.number("ran_step") == Some(2)
            && r2.flag("add_accepted") == Some(true)
            && r2.flag("queue_id_canonical") == Some(true)
            && r2.flag("queue_row_found") == Some(true)
            && r2.flag("queued_while_not_held") == Some(true)
            && r2.flag("taken") == Some(true)
            && r2.word("taken_seconds") == "under_60s"
            && r2.number("marker_rows") == Some(1)
            && r2.flag("turn_started") == Some(true)
            && r2.flag("client_id_on_user_item") == Some(true)
            && r2.flag("r2_ok") == Some(true)
            && r2.flag("r1_ok") == Some(false)
            && r2.flag("r3_ok") == Some(false)
            && r2.flag("schema_ok") == Some(true)
            && r2.flag("thread_given") == Some(true),
    );
    let r1 = run(&rig, &Opts::held());
    c.shows(&r1);
    c.check(
        "pass_after_each_step_held: R1 (held, idle) carries R2 and leaves R3",
        r1.verdict() == "blocked"
            && r1.number("ran_step") == Some(1)
            && r1.flag("held_before") == Some(true)
            && r1.word("taken_seconds") == "under_10s"
            && r1.number("marker_rows") == Some(1)
            && r1.flag("r1_ok") == Some(true)
            && r1.flag("r2_ok") == Some(true)
            && r1.flag("r3_ok") == Some(false),
    );
    let r3 = run(&rig, &Opts::running());
    c.shows(&r3);
    c.check(
        "pass_after_each_step_held: R3 (withdraw) completes the set and is the PASS",
        r3.verdict() == "pass"
            && r3.number("ran_step") == Some(3)
            && r3.flag("deleted") == Some(true)
            && r3.flag("queue_row_gone") == Some(true)
            && r3.number("marker_rows_after") == Some(0)
            && r3.flag("turn_of_ours") == Some(false)
            && r3.flag("r1_ok") == Some(true)
            && r3.flag("r2_ok") == Some(true)
            && r3.flag("r3_ok") == Some(true)
            && r3.seen().get("note").is_none(),
    );
    // Core's own route did the sending: one add and one delete reached the helper per step, never `codex queue`.
    let queue_sends = rig
        .log()
        .iter()
        .filter(|line| line.starts_with("run ") && line.contains("\"--thread\""))
        .count();
    c.check(
        "pass_after_each_step_held: every add went through the helper (App Server), none through codex queue",
        // R4's and the step's add in each run, R4b's two in R2's and R3's; R3's delete and R4b's withdrawal in each.
        rig.sent("thread/queue/add") == 3 * 2 + 2 * 2 && rig.sent("thread/queue/delete") == 1 + 2 && queue_sends == 0,
    );
    let record = rig.record();
    let lowered = record.to_lowercase();
    let home_text = rig
        .home
        .to_string_lossy()
        .to_lowercase()
        .replace('\\', "\\\\");
    c.check(
        "pass_after_each_step_held: the record is content-free (no conversation, id, marker, path or words)",
        record.contains("\"verdict\": \"pass\"")
            && record.contains("\"thread_given\": true")
            && !lowered.contains(THREAD)
            && !lowered.contains("codex-auto-resume:")
            && !lowered.contains("019e0000")
            && !lowered.contains(&home_text)
            && !lowered.contains("reply with"),
    );
}

/// One run, the carry empty: what it ended in.
fn alone(case: &str, script: &str, opts: &Opts) -> (Rig, Ran) {
    let rig = Rig::new(case, script);
    let ran = run(&rig, opts);
    (rig, ran)
}

fn fails_for_each_condition(c: &mut Checks) {
    let (rig, ran) = alone(
        "double",
        &plan(""),
        &Opts {
            take: Take::Twice,
            ..Opts::held()
        },
    );
    c.check(
        "fails_for_each_condition: a double delivery is FAIL",
        ran.verdict() == "fail"
            && ran.number("marker_rows") == Some(2)
            && ran.flag("r1_ok") == Some(false),
    );
    drop(rig);
    let (_rig, ran) = alone(
        "nomarker",
        &plan(""),
        &Opts {
            take: Take::NoMarker,
            ..Opts::held()
        },
    );
    c.check(
        "fails_for_each_condition: an item delivered with no marker is FAIL (it left the queue, no history row holds it)",
        ran.verdict() == "fail" && ran.number("marker_rows") == Some(0) && ran.flag("taken") == Some(true),
    );
    let (_rig, ran) = alone("nomarkerq", "{\"add\": \"no_marker\"}", &Opts::not_held());
    c.check(
        "fails_for_each_condition: a queued item without the marker is FAIL",
        ran.verdict() == "fail" && ran.flag("queue_row_found") == Some(false),
    );
    let (rig, ran) = alone("wrongid", "{\"add\": \"wrong_id\"}", &Opts::not_held());
    c.check(
        "fails_for_each_condition: a queue id that is not the row's is FAIL, nothing waited for",
        ran.verdict() == "fail"
            && ran.flag("queue_row_found") == Some(false)
            && ran.flag("taken").is_none()
            && rig.delivered() == 0,
    );
    let (_rig, ran) = alone("wrongidheld", "{\"add\": \"wrong_id\"}", &Opts::held());
    c.check(
        "fails_for_each_condition: a queue id that is not the row's is FAIL on a holding app too (R1), whatever the app then does",
        ran.verdict() == "fail" && ran.flag("queue_row_found") == Some(false) && ran.flag("r1_ok") != Some(true),
    );
    let (_rig, ran) = alone("nodelete", "{\"delete\": \"refused\"}", &Opts::running());
    c.check(
        "fails_for_each_condition: a delete not confirmed with the item still queued is FAIL",
        ran.verdict() == "fail"
            && ran.flag("deleted") == Some(false)
            && ran.flag("r3_ok") == Some(false),
    );
    let (_rig, ran) = alone("lie", "{\"delete\": \"lie\"}", &Opts::running());
    c.check(
        "fails_for_each_condition: a delete confirmed while the item is still queued is FAIL",
        ran.verdict() == "fail"
            && ran.flag("deleted") == Some(true)
            && ran.flag("queue_row_gone") == Some(false),
    );
    let (_rig, ran) = alone("ghost", "{\"delete\": \"ghost\"}", &Opts::running());
    c.check(
        "fails_for_each_condition: an item that ran after its delete was confirmed is FAIL",
        ran.verdict() == "fail"
            && ran.number("marker_rows_after") == Some(1)
            && ran.flag("turn_of_ours") == Some(true),
    );
    let (_rig, ran) = alone("taken", "{\"delete\": \"gone\"}", &Opts::running());
    c.check(
        "fails_for_each_condition: an item taken before its delete answers is blocked, not a FAIL",
        ran.verdict() == "blocked" && ran.flag("deleted") == Some(false),
    );
    let (_rig, ran) = alone(
        "never",
        &plan(""),
        &Opts {
            take: Take::Never,
            ..Opts::not_held()
        },
    );
    c.check(
        "fails_for_each_condition: an item the app never takes is blocked with taken false",
        ran.verdict() == "blocked" && ran.flag("taken") == Some(false),
    );
    let (_rig, ran) = alone("addrefused", "{\"add\": \"error:-32600\"}", &Opts::held());
    c.check(
        "fails_for_each_condition: an add not accepted is blocked, not a FAIL",
        ran.verdict() == "blocked" && ran.flag("add_accepted") == Some(false),
    );
}

/// Where a step ends early after its add, the probe's own item is not left queued: left there, Codex would deliver it
/// into the throwaway conversation later and spend a real turn. (R4b's two adds come first in R2's and R3's states, so
/// the step's own add is the conversation's third: `add_from`.)
fn no_item_of_its_own_is_left_queued(c: &mut Checks) {
    let hidden = "{\"add\": \"hidden\", \"add_from\": 3}";
    let (rig, ran) = alone(
        "unreadable",
        hidden,
        &Opts {
            take: Take::Never,
            ..Opts::running()
        },
    );
    c.shows(&ran);
    c.check(
        "no_item_of_its_own_is_left_queued: R3, the queue unreadable after the add: read again a bounded number of times, then withdrawn by its id, not proven",
        ran.verdict() == "blocked"
            && ran.number("queue_reads") == Some(3)
            && ran.flag("withdrawn") == Some(true)
            && ran.flag("r3_ok") == Some(false)
            && rig.queued() == 0
            && rig.delivered() == 0,
    );
    let rig = Rig::new("unreadable-once", hidden);
    rig.seed(CODEX, [true, true, false]);
    let ran = run(
        &rig,
        &Opts {
            take: Take::Never,
            unhide_at: 1.0,
            ..Opts::running()
        },
    );
    c.shows(&ran);
    c.check(
        "no_item_of_its_own_is_left_queued: R3, the queue unreadable once: the read again finds it, and R3 holds",
        ran.verdict() == "pass"
            && ran.number("queue_reads") == Some(2)
            && ran.flag("deleted") == Some(true)
            && ran.flag("r3_ok") == Some(true)
            && rig.queued() == 0,
    );
    let (rig, ran) = alone(
        "r3-nomarker",
        "{\"add\": \"no_marker\", \"add_from\": 3}",
        &Opts::running(),
    );
    c.check(
        "no_item_of_its_own_is_left_queued: R3, the queued item without the marker: FAIL, and the item withdrawn by its id",
        ran.verdict() == "fail"
            && ran.flag("queue_row_found") == Some(false)
            && ran.flag("withdrawn") == Some(true)
            && rig.queued() == 0
            && rig.delivered() == 0,
    );
    let (rig, ran) = alone(
        "r3-wrongid",
        "{\"add\": \"wrong_id\", \"add_from\": 3}",
        &Opts::running(),
    );
    c.check(
        "no_item_of_its_own_is_left_queued: R3, the item queued under another id: FAIL, and the item withdrawn by its marker",
        ran.verdict() == "fail"
            && ran.flag("withdrawn") == Some(true)
            && rig.queued() == 0
            && rig.delivered() == 0,
    );
    for (case, opts) in [("r3", Opts::running()), ("r1", Opts::held())] {
        let from = if case == "r3" { 3 } else { 1 };
        let (rig, ran) = alone(
            &format!("{case}-refused-queued"),
            &format!("{{\"add\": \"queued\", \"add_from\": {from}}}"),
            &opts,
        );
        c.check(
            &format!("no_item_of_its_own_is_left_queued: {case}, the step's add refused with a row left queued: blocked, the row withdrawn"),
            ran.verdict() == "blocked"
                && ran.flag("add_accepted") == Some(false)
                && ran.flag("withdrawn") == Some(true)
                && rig.queued() == 0
                && rig.delivered() == 0,
        );
    }
}

fn r5_decides_before_anything_is_sent(c: &mut Checks) {
    for kind in ["no_add", "no_delete", "no_input", "no_client"] {
        let (rig, ran) = alone(
            &format!("r5-{kind}"),
            &format!("{{\"schema\": \"{kind}\"}}"),
            &Opts::not_held(),
        );
        c.check(
            &format!("r5_decides_before_anything_is_sent: a schema with {kind} is FAIL and nothing is sent"),
            ran.verdict() == "fail"
                && ran.flag("schema_ok") == Some(false)
                && rig.sent("thread/queue/add") == 0
                && rig.sent("thread/queue/delete") == 0
                && rig.runs("app-server") == rig.runs("generate-json-schema")
                && rig.queued() == 0
                && rig.delivered() == 0,
        );
    }
    let (rig, ran) = alone("r5-none", "{\"schema\": \"none\"}", &Opts::not_held());
    c.check(
        "r5_decides_before_anything_is_sent: a schema that cannot be read is blocked and nothing is sent",
        ran.verdict() == "blocked" && ran.flag("schema_read") == Some(false) && rig.sent("thread/queue/add") == 0,
    );
    let (_rig, ran) = alone("r5-plain", "{\"schema\": \"plain_only\"}", &Opts::held());
    c.check(
        "r5_decides_before_anything_is_sent: the form without --experimental is recorded as such",
        ran.flag("form_experimental") == Some(false)
            && ran.flag("add_listed") == Some(true)
            && ran.flag("delete_listed") == Some(true)
            && ran.flag("add_params_listed") == Some(true),
    );
}

fn the_route_is_forced(c: &mut Checks) {
    // `codex queue` still offers its flags, yet the probe drives the App Server route (core's own, forced).
    let (rig, ran) = alone("forced", "{\"help\": \"flags\"}", &Opts::held());
    c.check(
        "the_route_is_forced: with codex queue's flags still offered the add goes through the helper all the same",
        ran.flag("route_taken") == Some(true)
            && ran.flag("add_accepted") == Some(true)
            && rig.sent("thread/queue/add") == 2
            && rig
                .log()
                .iter()
                .all(|line| !(line.starts_with("run ") && line.contains("\"--thread\""))),
    );
}

fn r4_touches_only_the_error_row(c: &mut Checks) {
    for (mode, code) in [
        ("refuse", -32600),
        ("code:-32601", -32601),
        ("code:-32602", -32602),
    ] {
        let (rig, ran) = alone(
            &format!("r4-{code}"),
            &format!("{{\"r4\": \"{mode}\"}}"),
            &Opts::held(),
        );
        c.check(
            &format!("r4_touches_only_the_error_row: {code} answered, nothing queued, the error row holds"),
            ran.number("refusal_code") == Some(code)
                && ran.flag("refused_before_acting") == Some(code != -32600)
                && ran.flag("refusal_checked") == Some(true)
                && ran.flag("queued_after_refusal") == Some(false)
                && ran.flag("error_row_holds") == Some(true)
                && rig.sent("thread/queue/add") == 2,
        );
    }
    // Whatever R4 saw, the verdict is the steps': a full set with R4 odd still PASSES.
    for (mode, holds, queued) in [
        ("code:-32000", false, Some(false)),
        ("queued", false, Some(true)),
        ("accept", false, Some(false)),
    ] {
        let rig = Rig::new(
            &format!("r4-odd-{mode}"),
            &format!("{{\"r4\": \"{mode}\"}}"),
        );
        rig.seed(CODEX, [true, true, false]);
        let ran = run(&rig, &Opts::running());
        c.check(
            &format!("r4_touches_only_the_error_row: R4 saw {mode}: the error row does not hold, the verdict is the steps' (pass)"),
            ran.verdict() == "pass"
                && ran.flag("error_row_holds") == Some(holds)
                && ran.flag("queued_after_refusal") == queued
                && ran.flag("r3_ok") == Some(true),
        );
        if mode == "code:-32000" {
            c.check(
                "r4_touches_only_the_error_row: another code is recorded as the number it is",
                ran.number("refusal_code") == Some(-32000)
                    && ran.flag("refused_before_acting") == Some(false),
            );
        }
        if mode == "accept" {
            c.check(
                "r4_touches_only_the_error_row: an add accepted for nobody's conversation is withdrawn again",
                ran.flag("accepted_for_absent") == Some(true) && rig.queued() == 0,
            );
        }
    }
    let _ = ABSENT;
}

/// R4b: an add the handler refuses in the throwaway conversation itself (a repeated client id), in R2's and R3's states;
/// what it leaves queued is read, then withdrawn, so no turn is spent - and it never decides the verdict.
fn r4b_reads_a_refusal_in_the_conversation(c: &mut Checks) {
    let (rig, ran) = alone("r4b-refuse", &plan(""), &Opts::not_held());
    c.shows(&ran);
    c.check(
        "r4b_reads_a_refusal_in_the_conversation: a repeated add refused with -32600 and nothing queued: the row holds, all withdrawn",
        ran.flag("r4b_ran") == Some(true)
            && ran.flag("r4b_first_accepted") == Some(true)
            && ran.number("r4b_refusal_code") == Some(-32600)
            && ran.flag("r4b_refused_by_core") == Some(false)
            && ran.flag("r4b_checked") == Some(true)
            && ran.flag("r4b_queued_after_refusal") == Some(false)
            && ran.flag("r4b_error_row_holds") == Some(true)
            && ran.flag("r4b_withdrawn") == Some(true)
            && ran.flag("r2_ok") == Some(true)
            && rig.sent("thread/queue/add") == 4
            && rig.queued() == 0
            && rig.delivered() == 1,
    );
    let (rig, ran) = alone("r4b-queued", "{\"r4b\": \"queued\"}", &Opts::running());
    c.shows(&ran);
    c.check(
        "r4b_reads_a_refusal_in_the_conversation: a -32600 that left a row is seen, the row does not hold, the row is withdrawn and never runs",
        ran.flag("r4b_refused_by_core") == Some(false)
            && ran.flag("r4b_queued_after_refusal") == Some(true)
            && ran.flag("r4b_error_row_holds") == Some(false)
            && ran.flag("r4b_withdrawn") == Some(true)
            && ran.flag("r3_ok") == Some(true)
            && rig.queued() == 0
            && rig.delivered() == 0,
    );
    let (rig, ran) = alone("r4b-accept", "{\"r4b\": \"accept\"}", &Opts::running());
    c.check(
        "r4b_reads_a_refusal_in_the_conversation: a repeated add accepted is no refusal: both are withdrawn, nothing concluded of the row",
        ran.flag("r4b_duplicate_accepted") == Some(true)
            && ran.flag("r4b_refused_by_core") == Some(false)
            && ran.flag("r4b_queued_after_refusal").is_none()
            && ran.flag("r4b_error_row_holds") == Some(false)
            && ran.flag("r4b_withdrawn") == Some(true)
            && rig.queued() == 0
            && rig.delivered() == 0,
    );
    let (rig, ran) = alone(
        "r4b-stuck",
        "{\"r4b_delete\": \"refused\"}",
        &Opts::not_held(),
    );
    c.check(
        "r4b_reads_a_refusal_in_the_conversation: an R4b item core's delete cannot withdraw is FAIL, and the step is not run",
        ran.verdict() == "fail"
            && ran.flag("r4b_withdrawal_checked") == Some(true)
            && ran.flag("r4b_withdrawn") == Some(false)
            && ran.flag("add_accepted").is_none()
            && ran.flag("r2_ok") == Some(false)
            && rig.sent("thread/queue/add") == 3,
    );
    let (rig, ran) = alone("r4b-held", &plan(""), &Opts::held());
    c.check(
        "r4b_reads_a_refusal_in_the_conversation: not where the app holds the idle conversation (R1 would take the item at once)",
        ran.flag("r4b_ran") == Some(false)
            && ran.flag("r4b_first_accepted").is_none()
            && rig.sent("thread/queue/add") == 2,
    );
}

/// A folder that is not under the temporary folder: a real-looking home.
fn real_looking_base(case: &str) -> Option<PathBuf> {
    let temp = std::fs::canonicalize(std::env::temp_dir()).ok()?;
    let candidates = [
        beside(),
        std::env::current_dir().unwrap_or_default(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")),
    ];
    candidates
        .into_iter()
        .filter(|folder| folder.is_dir())
        .find(|folder| std::fs::canonicalize(folder).is_ok_and(|real| !real.starts_with(&temp)))
        .map(|folder| {
            folder.join(format!(
                "car-v0627-nu11p-real-looking-{}-{case}",
                std::process::id()
            ))
        })
}

fn a_real_looking_home_needs_the_yes(c: &mut Checks) {
    let Some(base) = real_looking_base("yes") else {
        c.check(
            "a_real_looking_home_needs_the_yes: a folder outside the temporary folder exists",
            false,
        );
        return;
    };
    let rig = Rig::at(base, &plan(""));
    let refused = run(
        &rig,
        &Opts {
            yes: false,
            ..Opts::held()
        },
    );
    c.check(
        "a_real_looking_home_needs_the_yes: without the yes the run is blocked, no backend made, no process started, nothing sent",
        refused.verdict() == "blocked"
            && refused.flag("owner_yes") == Some(false)
            && refused.made == 0
            && rig.log().is_empty()
            && rig.queued() == 0
            && rig.delivered() == 0,
    );
    let driven = run(
        &rig,
        &Opts {
            yes: true,
            ..Opts::held()
        },
    );
    c.check(
        "a_real_looking_home_needs_the_yes: with the yes the same home is driven",
        driven.made == 1
            && driven.flag("add_accepted") == Some(true)
            && driven.flag("owner_yes").is_none(),
    );
    drop(rig);
    // A scratch home needs no yes.
    let (_rig, ran) = alone(
        "scratch-no-yes",
        &plan(""),
        &Opts {
            yes: false,
            ..Opts::held()
        },
    );
    c.check(
        "a_real_looking_home_needs_the_yes: a scratch home under the temporary folder is driven without it",
        ran.made == 1 && ran.flag("add_accepted") == Some(true),
    );
}

fn nothing_without_a_thread_or_a_route(c: &mut Checks) {
    let (rig, ran) = alone(
        "nothread",
        &plan(""),
        &Opts {
            thread: false,
            ..Opts::held()
        },
    );
    c.check(
        "nothing_without_a_thread_or_a_route: no throwaway conversation named is blocked and starts nothing",
        ran.verdict() == "blocked" && ran.flag("thread_named") == Some(false) && ran.made == 0 && rig.log().is_empty(),
    );
    let (rig, ran) = alone(
        "noroute",
        &plan(""),
        &Opts {
            route: false,
            ..Opts::held()
        },
    );
    c.check(
        "nothing_without_a_thread_or_a_route: no route seam is blocked (not reached) and starts nothing",
        ran.verdict() == "blocked" && rig.log().is_empty(),
    );
}

fn the_carry_is_of_the_same_codex_only(c: &mut Checks) {
    let rig = Rig::new("carry", &plan(""));
    rig.seed("0.998.0", [true, true, false]);
    let ran = run(&rig, &Opts::held());
    c.check(
        "the_carry_is_of_the_same_codex_only: passes recorded on another Codex are not carried",
        ran.verdict() == "blocked"
            && ran.flag("r1_ok") == Some(true)
            && ran.flag("r2_ok") == Some(false)
            && ran.flag("r3_ok") == Some(false),
    );
    let rig = Rig::new("carry-same", &plan(""));
    rig.seed(CODEX, [false, true, true]);
    let ran = run(&rig, &Opts::held());
    c.check(
        "the_carry_is_of_the_same_codex_only: passes recorded on this Codex are carried, and R1 completes them",
        ran.verdict() == "pass" && ran.flag("r1_ok") == Some(true) && ran.flag("r2_ok") == Some(true) && ran.flag("r3_ok") == Some(true),
    );
    // R1 taken before it was read: the id mapping is proven in R2 and R3, so R1 holds without the row.
    let rig = Rig::new("taken-at-once", "{\"add\": \"taken_at_once\"}");
    let ran = run(&rig, &Opts::held());
    c.check(
        "the_carry_is_of_the_same_codex_only: R1 holds where the holding app took the item before it was read",
        ran.flag("queue_row_found") == Some(false) && ran.flag("taken") == Some(true) && ran.flag("r1_ok") == Some(true),
    );
}

// ------------------------------------------------------------------------------------------------ the statement checks
/// MQR is release evidence made once: no capability rests on it, so no warning of any capability's statement can come
/// of it - whatever the measured table says of it.
fn no_capability_rests_on_it(c: &mut Checks) {
    use car_adv_codex::autocheck;
    use car_adv_policy::{arming, measured, registry};
    let definitions = registry::definitions();
    let all_but = |extra: Option<Verdict>| {
        let mut table = measured::Table::new();
        for measurement in Measurement::ALL {
            if *measurement != Measurement::Mqr {
                table.insert(*measurement, (Verdict::Pass, CODEX.to_owned()));
            }
        }
        if let Some(verdict) = extra {
            table.insert(Measurement::Mqr, (verdict, CODEX.to_owned()));
        }
        table
    };
    let view = {
        let mut engine = Map::new();
        engine.insert(Str::from("version"), Value::from(CODEX));
        let mut view = Map::new();
        view.insert(Str::from("engine"), Value::Object(engine));
        Value::Object(view)
    };
    let results = autocheck::Results::new();
    let mut tried = 0;
    let mut rests = false;
    let mut moved = false;
    let mut warned = false;
    for definition in &definitions {
        for parts in [false, true] {
            for beta in [false, true] {
                tried += 1;
                rests |= arming::rests_on_beta(definition, parts, beta).contains(&Measurement::Mqr);
                let warnings = |table: &measured::Table| {
                    arming::warnings_for_beta(definition, &view, table, parts, &results, beta)
                };
                let (absent, failed, passed) = (
                    warnings(&all_but(None)),
                    warnings(&all_but(Some(Verdict::Fail))),
                    warnings(&all_but(Some(Verdict::Pass))),
                );
                moved |= absent != failed || absent != passed;
                warned |= absent.iter().any(|warning| {
                    matches!(
                        warning.as_str(),
                        "unmeasured" | "measurement_failed" | "UNMEASURED" | "MEASUREMENT_FAILED"
                    )
                });
            }
        }
    }
    c.check(
        "no_capability_rests_on_it: every capability, every reading of its statement: no measurement of it is rested on",
        tried >= 4 * definitions.len() && !rests,
    );
    c.check(
        "no_capability_rests_on_it: whatever the table says of MQR (absent, FAIL, PASS) no statement's warnings change",
        !moved,
    );
    c.check(
        "no_capability_rests_on_it: with every other measurement settled no statement shows UNMEASURED or MEASUREMENT_FAILED",
        !warned,
    );
    c.check(
        "no_capability_rests_on_it: the automatic check, the tag's measured table and the waiting capabilities name none",
        autocheck::CHECKS.iter().all(|(measurement, _)| *measurement != Measurement::Mqr)
            && measured::order().iter().all(|measurement| *measurement != Measurement::Mqr)
            && registry::waiting()
                .iter()
                .all(|(_, needs)| !needs.contains(&Measurement::Mqr))
            && registry::BETA_NARROWED_BY.iter().all(|(_, measurement)| *measurement != Measurement::Mqr),
    );
    // Nothing at run time reads it: no source file but the probe, the vocabulary and the evidence rows names it.
    let allowed = [
        "measure.rs",
        // measure.rs's own tests, which seat a1b17 moved to a test-only file: `Measurement::BETA` lists it
        "measure_try_tests.rs",
        "measure_route.rs",
        "vocabulary.rs",
        "evidence.rs",
        "evidence_o3.rs",
        "protocol.rs",
    ];
    let mut named = Vec::new();
    let mut folders = roots::libraries();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("a folder") {
            let path = entry.expect("source entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && std::fs::read_to_string(&path)
                    .expect("source")
                    .contains("Mqr")
            {
                named.push(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    c.check(
        "no_capability_rests_on_it: nothing but the probe, the vocabulary, the methods row and the evidence rows names Mqr",
        !named.is_empty() && named.iter().all(|name| allowed.contains(&name.as_str())),
    );
}

#[path = "../../../tests/roots.rs"]
mod roots;

fn the_methods_row(c: &mut Checks) {
    let allowed = car_adv_codex::codex::protocol::methods_for(Measurement::Mqr);
    let wanted = [
        "thread/queue/add",
        "thread/queue/list",
        "thread/queue/delete",
    ];
    c.check(
        "the_methods_row: MQR may call the queue's add, list and delete - and nothing of an account or a goal",
        wanted.iter().all(|method| allowed.contains(method))
            && !allowed.iter().any(|method| method.starts_with("account/") || method.starts_with("thread/goal/"))
            && car_adv_codex::codex::protocol::MEASUREMENT_METHODS
                .iter()
                .filter(|(measurement, _)| *measurement == Measurement::Mqr)
                .count()
                == 1,
    );
    c.check(
        "the_methods_row: mqr is a measurement of its own after the tag's and m2b-try, parsed and listed",
        Measurement::parse("mqr") == Some(Measurement::Mqr)
            && Measurement::BETA.contains(&Measurement::Mqr)
            && Measurement::ALL.last() == Some(&Measurement::Mqr)
            && measure::ported().contains(&Measurement::Mqr),
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .iter()
        .any(|each| ["--version", "--help", "queue", "app-server"].contains(&each.as_str()))
    {
        std::process::exit(engine(&args));
    }
    let only: Vec<String> = args
        .into_iter()
        .filter(|each| !each.starts_with('-'))
        .collect();
    let mut c = Checks {
        only,
        failed: Vec::new(),
        ran: 0,
    };
    type Body = fn(&mut Checks);
    let all: [(&str, Body); 12] = [
        ("pass_after_each_step_held", pass_after_each_step_held),
        ("fails_for_each_condition", fails_for_each_condition),
        (
            "no_item_of_its_own_is_left_queued",
            no_item_of_its_own_is_left_queued,
        ),
        (
            "r5_decides_before_anything_is_sent",
            r5_decides_before_anything_is_sent,
        ),
        ("the_route_is_forced", the_route_is_forced),
        (
            "r4_touches_only_the_error_row",
            r4_touches_only_the_error_row,
        ),
        (
            "r4b_reads_a_refusal_in_the_conversation",
            r4b_reads_a_refusal_in_the_conversation,
        ),
        (
            "a_real_looking_home_needs_the_yes",
            a_real_looking_home_needs_the_yes,
        ),
        (
            "nothing_without_a_thread_or_a_route",
            nothing_without_a_thread_or_a_route,
        ),
        (
            "the_carry_is_of_the_same_codex_only",
            the_carry_is_of_the_same_codex_only,
        ),
        ("no_capability_rests_on_it", no_capability_rests_on_it),
        ("the_methods_row", the_methods_row),
    ];
    for (name, body) in all {
        if c.wanted(name) {
            body(&mut c);
        }
    }
    if c.ran == 0 {
        println!("nu11p_mqr: no check matched");
        std::process::exit(1);
    }
    if c.failed.is_empty() {
        println!("nu11p_mqr: every check holds ({} checks)", c.ran);
    } else {
        println!("nu11p_mqr: {} failed: {:?}", c.failed.len(), c.failed);
        std::process::exit(1);
    }
}
