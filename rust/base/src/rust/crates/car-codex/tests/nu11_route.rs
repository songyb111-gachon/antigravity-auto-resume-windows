//! NU11 (NU11-13-DESIGN 1.10, seat nu11a): the second send route, T1-T4, T5-T7 at the backend, T8, T10 and a part of
//! T9, against a stand-in engine.
//!
//! Its own harness (`harness = false`), as fix7_engine_checks is: run with no arguments it is the test; started as
//! `codex.exe` (a copy in a scratch bin folder under the temporary folder) it is the engine, scripted by `nu11.json`
//! beside it, and it appends what it was asked to `nu11.log` there (its arguments, CODEX_HOME, OTEL_SDK_DISABLED and
//! every line the helper was sent). It never starts the real codex.exe and reads nothing of the person's.
//! Run: `cargo test --locked -p car-codex --test nu11_route` (in src/rust/; about 90 s, one 25 s and one 20 s wait).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use car_codex::appserver::{PROTOCOL_METHODS, Protocol, ROUTE_METHODS};
use car_codex::compat::standing::{self, QUEUE_ADD_CHECK};
use car_codex::errors::{Error, Result};
use car_codex::system::System;
use car_codex::transport::{Backend, Raised, Route};
use car_machine::compat::loads;
use car_machine::json::{Map, Str, Value};

const THREAD: &str = "019a0000-0000-7000-8000-000000000001";
const QUEUED: &str = "019a0000-0000-7000-8000-0000000000aa";
const WORDS: &str =
    "Continue where you left off. [codex-auto-resume:019a0000-0000-7000-8000-0000000000ff]";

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

// ------------------------------------------------------------------------------------------------ the engine's part
fn beside() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

fn script() -> Map {
    let text = std::fs::read_to_string(beside().join("nu11.json")).unwrap_or_default();
    loads(&text)
        .ok()
        .and_then(|value| value.into_object().ok())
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
        .open(beside().join("nu11.log"))
    {
        let _ = writeln!(file, "{line}");
    }
}

fn quoted(text: &str) -> String {
    car_machine::json::to_string(&Value::from(text), &Default::default()).unwrap_or_default()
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
    let fields = if kind == "no_input" {
        "{\"threadId\": {}, \"clientUserMessageId\": {}}"
    } else {
        "{\"threadId\": {}, \"input\": {}, \"clientUserMessageId\": {}}"
    };
    format!(
        "{{\"definitions\": {{\"ClientRequest\": {{\"oneOf\": [{}]}}, \"v2\": {{\"ThreadQueueAddParams\": \
         {{\"properties\": {fields}, \"required\": [\"threadId\", \"input\", \"clientUserMessageId\"]}}}}}}}}",
        items.join(", ")
    )
}

fn schema(args: &[String], script: &Map) -> i32 {
    let kind = said(script, "schema");
    let experimental = args.iter().any(|each| each == "--experimental");
    let kind = match kind.as_str() {
        "" | "none" => return 2,
        "plain_only" if experimental => return 2,
        "plain_only" => "pass".to_owned(),
        // NU11R-3 (seat nu11r): an engine whose schema command never ends within the cap, in either form.
        "slow" => {
            std::thread::sleep(std::time::Duration::from_secs(75));
            "pass".to_owned()
        }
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
    let text = if kind == "garbage" {
        "{not json".to_owned()
    } else {
        document(&kind)
    };
    let _ = std::fs::write(file, text);
    0
}

fn server(script: &Map) {
    let open = said(script, "open");
    if open == "fail" {
        return;
    }
    let home = std::env::var("CODEX_HOME").unwrap_or_default();
    let add = said(script, "add");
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
        let id = car_machine::json::to_string(id, &Default::default()).unwrap_or_default();
        let answer = match method.as_str().unwrap_or_default() {
            "initialize" => format!(
                "{{\"id\": {id}, \"result\": {{\"codexHome\": {}, \"platformOs\": \"windows\"}}}}",
                quoted(&home)
            ),
            "thread/queue/delete" => {
                let deleted = said(script, "delete") != "refused";
                format!("{{\"id\": {id}, \"result\": {{\"deleted\": {deleted}}}}}")
            }
            "account/rateLimits/read" => format!(
                "{{\"id\": {id}, \"result\": {{\"rateLimits\": {{\"primary\": {{\"usedPercent\": 10, \
                 \"windowDurationMins\": 300, \"resetsAt\": 1900000000}}}}}}}}"
            ),
            "thread/queue/add" => match add.as_str() {
                "accept" | "" => {
                    format!(
                        "{{\"id\": {id}, \"result\": {{\"queuedSubmissionId\": \"{QUEUED}\"}}}}"
                    )
                }
                "accept_nested" => {
                    format!("{{\"id\": {id}, \"result\": {{\"item\": {{\"id\": \"{QUEUED}\"}}}}}}")
                }
                "noid" => format!("{{\"id\": {id}, \"result\": {{\"ok\": true}}}}"),
                "oversize" => format!(
                    "{{\"id\": {id}, \"result\": {{\"queuedSubmissionId\": \"{QUEUED}\", \"pad\": \"{}\"}}}}",
                    "x".repeat(1_100_000)
                ),
                "silent" => continue,
                "die" => return,
                other => match other.strip_prefix("error:") {
                    Some(code) => format!(
                        "{{\"error\": {{\"code\": {code}, \"message\": \"no\"}}, \"id\": {id}}}"
                    ),
                    None => continue,
                },
            },
            _ => format!(
                "{{\"error\": {{\"code\": -32601, \"message\": \"unknown\"}}, \"id\": {id}}}"
            ),
        };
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
    for name in ["CODEX_HOME", "OTEL_SDK_DISABLED"] {
        line.insert(
            Str::from(name),
            std::env::var(name).map_or(Value::Null, |value| Value::from(value.as_str())),
        );
    }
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
            println!("codex-cli 0.999.0-nu11");
            0
        }
        ["queue", "--help", ..] => match said(&script, "help").as_str() {
            "flags" => {
                println!("Usage: codex queue --thread <THREAD> --message <MESSAGE>");
                0
            }
            "fail" => 1,
            "hang" => {
                std::thread::sleep(std::time::Duration::from_secs(30));
                0
            }
            _ => {
                println!("Usage: codex queue [OPTIONS] <PROMPT>");
                0
            }
        },
        ["queue", ..] => {
            println!("Queued message {QUEUED} for thread {THREAD}.");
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
struct World {
    scratch: PathBuf,
    bin: PathBuf,
    home: PathBuf,
}

impl World {
    fn new(case: &str, script: &str) -> World {
        let scratch =
            std::env::temp_dir().join(format!("car-v0627-nu11a-{}-{case}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let bin = scratch.join("bin");
        let home = scratch.join("home");
        std::fs::create_dir_all(&bin).expect("a scratch bin");
        std::fs::create_dir_all(&home).expect("a scratch home");
        std::fs::copy(
            std::env::current_exe().expect("this test"),
            bin.join("codex.exe"),
        )
        .expect("the engine copy");
        std::fs::write(bin.join("nu11.json"), script).expect("the script");
        World { scratch, bin, home }
    }

    fn backend(&self, second: bool) -> Backend {
        let mut backend = Backend::new(
            Arc::new(Stand),
            &self.home.to_string_lossy(),
            &self.bin.join("codex.exe").to_string_lossy(),
            false,
            "0.6.27-beta.3",
        );
        backend.second_route = second;
        backend
    }

    /// A Backend exactly as `Backend::new` makes it: nothing of it set after (seat nufix2, NU11R-6).
    fn fresh(&self) -> Backend {
        Backend::new(
            Arc::new(Stand),
            &self.home.to_string_lossy(),
            &self.bin.join("codex.exe").to_string_lossy(),
            false,
            "0.6.27-beta.3",
        )
    }

    fn log(&self) -> Vec<String> {
        std::fs::read_to_string(self.bin.join("nu11.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn runs(&self, word: &str) -> usize {
        self.log()
            .iter()
            .filter(|line| line.starts_with("run ") && line.contains(&format!("\"{word}\"")))
            .count()
    }

    fn adds(&self) -> Vec<Map> {
        self.log()
            .iter()
            .filter_map(|line| line.strip_prefix("stdin "))
            .filter_map(|line| {
                let map = loads(line).ok()?.into_object().ok()?;
                (map.get("method") == Some(&Value::from("thread/queue/add"))).then_some(map)
            })
            .collect()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

fn plan(help: &str, schema: &str, add: &str) -> String {
    format!("{{\"help\": \"{help}\", \"schema\": \"{schema}\", \"add\": \"{add}\"}}")
}

fn word(map: &Map, key: &str) -> String {
    match map.get(key) {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

fn compatible(backend: &mut Backend) -> std::result::Result<(), String> {
    backend.compatible().map_err(|error| error.message())
}

struct Checks {
    failed: Vec<String>,
}

impl Checks {
    fn check(&mut self, name: &str, holds: bool) {
        println!("{} {name}", if holds { "ok  " } else { "FAIL" });
        if !holds {
            self.failed.push(name.to_owned());
        }
    }
}

/// A launch guard of the engine's shape: it permits (or not), runs the body, and may raise leaving.
fn send(backend: &mut Backend, permit: bool, raise_after: bool) -> Map {
    let mut scope = |body: &mut dyn FnMut(bool)| -> std::result::Result<(), Raised> {
        body(permit);
        if raise_after { Err(Raised) } else { Ok(()) }
    };
    backend.send_within(THREAD, &Value::from(WORDS), &mut scope)
}

fn t1_schema(c: &mut Checks) {
    car_codex::transport::forget_schemas();
    let world = World::new("t1-pass", &plan("gone", "pass", "accept"));
    let backend = world.backend(true);
    let asked = car_codex::schema::ask_schema(&backend);
    c.check(
        "T1 a schema that lists the add and the delete is PASS",
        asked.verdict == "PASS" && asked.experimental,
    );
    let runs: Vec<String> = world
        .log()
        .into_iter()
        .filter(|line| line.contains("generate-json-schema"))
        .collect();
    // The folder Python's `gettempdir` names (TMPDIR, TEMP, TMP...), which the scratch home is made under.
    let temp = car_codex::schema::gettempdir()
        .unwrap_or_else(|_| std::env::temp_dir())
        .to_string_lossy()
        .to_lowercase();
    let home = world.home.to_string_lossy().to_lowercase();
    let scratch_home = runs.first().and_then(|line| {
        let value = loads(line.strip_prefix("run ")?).ok()?;
        let Value::Object(map) = &value else {
            return None;
        };
        Some(word(map, "CODEX_HOME"))
    });
    c.check(
        "T1 the schema is asked on a scratch home under the temporary folder, never the backend's home",
        scratch_home.as_ref().is_some_and(|found| {
            let lower = found.to_lowercase();
            lower.starts_with(temp.trim_end_matches('\\')) && lower != home && lower.ends_with("codex-home")
        }),
    );
    c.check(
        "T1 the scratch home is removed after",
        scratch_home.is_some_and(|found| !Path::new(&found).exists()),
    );
    c.check(
        "T1 C10: the schema child runs with OTEL_SDK_DISABLED and analytics off",
        runs.iter().all(|line| {
            line.contains("\"OTEL_SDK_DISABLED\": \"true\"")
                && line.contains("analytics.enabled=false")
        }),
    );
    for (kind, wanted) in [
        ("no_add", "FAIL"),
        ("no_delete", "FAIL"),
        ("no_input", "FAIL"),
        ("none", "UNAVAILABLE"),
        ("garbage", "UNAVAILABLE"),
    ] {
        let world = World::new(&format!("t1-{kind}"), &plan("gone", kind, "accept"));
        let verdict = car_codex::schema::ask_schema(&world.backend(true)).verdict;
        c.check(&format!("T1 schema {kind} is {wanted}"), verdict == wanted);
    }
    let world = World::new("t1-plain", &plan("gone", "plain_only", "accept"));
    let asked = car_codex::schema::ask_schema(&world.backend(true));
    c.check(
        "T1 a refused --experimental form is asked again without it",
        asked.verdict == "PASS" && !asked.experimental && world.runs("generate-json-schema") == 2,
    );
}

fn t2_routes(c: &mut Checks) {
    car_codex::transport::forget_schemas();
    let world = World::new("t2-flags", &plan("flags", "pass", "accept"));
    let mut backend = world.backend(true);
    let ok = compatible(&mut backend).is_ok();
    c.check(
        "T2 help PASS: the CLI route, no schema child",
        ok && backend.last_route() == Some(Route::Cli)
            && world.runs("generate-json-schema") == 0
            && backend.queue_add_check().is_none(),
    );
    let world = World::new("t2-fail-pass", &plan("gone", "pass", "accept"));
    let mut backend = world.backend(true);
    let ok = compatible(&mut backend).is_ok();
    c.check(
        "T2 help FAIL + schema PASS: the App Server route",
        ok && backend.last_route() == Some(Route::AppServer)
            && backend.queue_add_check() == Some("PASS"),
    );
    let checks = backend.engine_checks();
    c.check(
        "T2 the engine_checks map keeps the tag's keys (queue_flags FAIL beside the route)",
        word(&checks, "queue_flags") == "FAIL" && checks.len() == 5,
    );
    let world = World::new("t2-exitfail", &plan("fail", "pass", "accept"));
    let mut backend = world.backend(true);
    c.check(
        "T2 help exit != 0 + schema PASS: the App Server route",
        compatible(&mut backend).is_ok(),
    );
    let world = World::new("t2-fail-fail", &plan("gone", "no_add", "accept"));
    let mut backend = world.backend(true);
    c.check(
        "T2 help FAIL + schema FAIL: unsupported_codex_version",
        compatible(&mut backend) == Err("unsupported_codex_version".into()),
    );
    for _ in 0..9 {
        let mut again = world.backend(true);
        let _ = compatible(&mut again);
    }
    c.check(
        "T2 a FAIL verdict is kept per stamp: one schema child for ten checks",
        world.runs("generate-json-schema") == 1,
    );
    let exe = world.bin.join("codex.exe");
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&exe)
        .expect("the engine copy");
    file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
        .expect("a new stamp");
    drop(file);
    let mut again = world.backend(true);
    let _ = compatible(&mut again);
    c.check(
        "T2 a new stamp asks again",
        world.runs("generate-json-schema") == 2,
    );
    let world = World::new("t2-unavailable", &plan("gone", "none", "accept"));
    let mut backend = world.backend(true);
    c.check(
        "T2 help FAIL + schema UNAVAILABLE: unsupported_codex_version",
        compatible(&mut backend) == Err("unsupported_codex_version".into()),
    );
    c.check(
        "T2 an UNAVAILABLE schema never switches the route, asked again on the same backend",
        compatible(&mut backend) == Err("unsupported_codex_version".into())
            && backend.last_route().is_none()
            && backend.queue_add_check() == Some("UNAVAILABLE"),
    );
    let world = World::new("t2-off", &plan("gone", "pass", "accept"));
    let mut backend = world.backend(false);
    c.check(
        "T2 SECOND_ROUTE off: v0.6.26's unsupported_codex_version and no schema child",
        compatible(&mut backend) == Err("unsupported_codex_version".into())
            && world.runs("generate-json-schema") == 0,
    );
    c.check(
        "T2 SECOND_ROUTE is off in this build, and a new Backend starts off",
        !car_codex::transport::SECOND_ROUTE
            && !world.backend(false).second_route
            && !car_codex::transport::second_route(),
    );
    // Seat nufix2 (REVIEW-nu11 NU11R-6): the default itself, on a Backend no helper touched - the route off and MQR's
    // force off - and what it answers on a flags-gone engine whose schema offers the add: v0.6.26's refusal, no child.
    car_codex::transport::forget_schemas();
    let world = World::new("nufix2-default", &plan("gone", "pass", "accept"));
    let mut fresh = world.fresh();
    let (second, forced) = (fresh.second_route, fresh.force_app_server);
    c.check(
        "NU11R-6 Backend::new starts with the second route off and force_app_server off",
        !second && !forced,
    );
    c.check(
        "NU11R-6 a default Backend on a flags-gone engine with the add in its schema: unsupported_codex_version, no schema child",
        compatible(&mut fresh) == Err("unsupported_codex_version".into())
            && world.runs("generate-json-schema") == 0,
    );
    let world = World::new("t2-hang", &plan("hang", "pass", "accept"));
    let mut backend = world.backend(true);
    c.check(
        "T2 a help that cannot run (timed out) never switches the route",
        compatible(&mut backend) == Err("codex_binary_unavailable".into())
            && world.runs("generate-json-schema") == 0,
    );
}

fn t3_t4_t5_t7_answers(c: &mut Checks) {
    car_codex::transport::forget_schemas();
    let rows: [(&str, &str, &str, &str); 9] = [
        ("accept", "accepted", "", ""),
        ("accept_nested", "accepted", "", ""),
        (
            "noid",
            "unknown",
            "queue_response_unconfirmed",
            "unrecognized_result",
        ),
        (
            "oversize",
            "unknown",
            "queue_response_unconfirmed",
            "unrecognized_result",
        ),
        ("error:-32600", "unknown", "queue_result_unknown", ""),
        ("error:-32601", "not_started", "queue_add_refused", ""),
        ("error:-32602", "not_started", "queue_add_refused", ""),
        ("error:-32000", "unknown", "queue_result_unknown", ""),
        ("die", "unknown", "queue_result_unknown", ""),
    ];
    for (add, outcome, code, detail) in rows {
        let world = World::new(
            &format!("t3-{}", add.replace(':', "")),
            &plan("gone", "pass", add),
        );
        let mut backend = world.backend(true);
        let answer = send(&mut backend, true, false);
        let holds = word(&answer, "outcome") == outcome
            && (code.is_empty() || word(&answer, "error_code") == code)
            && (detail.is_empty() || word(&answer, "receipt_detail") == detail)
            && (outcome != "accepted" || word(&answer, "queue_id") == QUEUED)
            && world.adds().len() == 1;
        c.check(
            &format!("T3 add answered {add}: {outcome} {code} {detail} (one add)"),
            holds,
        );
        if add == "accept" {
            let adds = world.adds();
            let line = &adds[0];
            let params = match line.get("params") {
                Some(Value::Object(params)) => params.clone(),
                _ => Map::new(),
            };
            let keys: Vec<String> = params
                .keys()
                .map(|key| key.as_str().unwrap_or_default().to_owned())
                .collect();
            let client = word(&params, "clientUserMessageId");
            let text = match params.get("input") {
                Some(Value::Array(items)) if items.len() == 1 => match &items[0] {
                    Value::Object(item) if item.len() == 2 && word(item, "type") == "text" => {
                        word(item, "text")
                    }
                    _ => String::new(),
                },
                _ => String::new(),
            };
            c.check(
                "T4 the add's bytes: canonical id, the words with the marker, a uuid4 client id, nothing else",
                keys == ["threadId", "input", "clientUserMessageId"]
                    && word(&params, "threadId") == THREAD
                    && text == WORDS
                    && client.len() == 36
                    && client.as_bytes()[14] == b'4'
                    && client != QUEUED
                    && matches!(line.get("id"), Some(Value::Int(_)))
                    && line.len() == 3,
            );
            c.check(
                "T5 one add and no codex queue process on the route",
                world.runs("queue") == 1
                    && world
                        .log()
                        .iter()
                        .filter(|l| l.contains("\"--message"))
                        .count()
                        == 0,
            );
        }
    }
    let world = World::new("t3-silent", &plan("gone", "pass", "silent"));
    let mut backend = world.backend(true);
    let answer = send(&mut backend, true, false);
    c.check(
        "T3 no answer in 25 s: unknown queue_timeout (one add, never resent)",
        word(&answer, "outcome") == "unknown"
            && word(&answer, "error_code") == "queue_timeout"
            && world.adds().len() == 1,
    );
    let world = World::new("t3-refused", &plan("gone", "pass", "accept"));
    let mut backend = world.backend(true);
    let answer = send(&mut backend, false, false);
    c.check(
        "T3 a guard that refuses: queue_consent_refused, nothing written",
        word(&answer, "error_code") == "queue_consent_refused" && world.adds().is_empty(),
    );
    let world = World::new("t3-raise", &plan("gone", "pass", "accept"));
    let mut backend = world.backend(true);
    let answer = send(&mut backend, true, true);
    c.check(
        "T3 a guard raising after the write: the answer is still read",
        word(&answer, "outcome") == "accepted" && world.adds().len() == 1,
    );
    let world = World::new(
        "t3-open",
        "{\"help\": \"gone\", \"schema\": \"pass\", \"open\": \"fail\"}",
    );
    let mut backend = world.backend(true);
    let answer = send(&mut backend, true, false);
    c.check(
        "T3 the helper's open failing: not_started queue_spawn_failed, no add written",
        word(&answer, "outcome") == "not_started"
            && word(&answer, "error_code") == "queue_spawn_failed"
            && world.adds().is_empty(),
    );
    let world = World::new("t7-shared", &plan("gone", "pass", "die"));
    let shared = std::sync::Mutex::new(world.backend(true));
    let mut scope = |body: &mut dyn FnMut(bool)| -> std::result::Result<(), Raised> {
        body(true);
        Ok(())
    };
    let answer = Backend::send_shared(&shared, THREAD, &Value::from(WORDS), &mut scope);
    c.check(
        "T7 an add whose helper ends after the write is unknown and is never written again",
        word(&answer, "outcome") == "unknown" && world.adds().len() == 1,
    );
}

fn t4_allow_list(c: &mut Checks) {
    c.check(
        "T4 PROTOCOL_METHODS unchanged; the add is ROUTE_METHODS' alone",
        PROTOCOL_METHODS
            == [
                "initialize",
                "account/rateLimits/read",
                "thread/queue/delete",
            ]
            && ROUTE_METHODS == ["thread/queue/add"],
    );
    let world = World::new("t4-call", &plan("gone", "pass", "accept"));
    let mut backend = world.backend(true);
    let refused = match Protocol::open(&mut backend) {
        Ok(mut client) => {
            let answer = client.call("thread/queue/add", None);
            client.close();
            matches!(answer, Err(Error::Adapter("protocol_method_not_allowed")))
        }
        Err(_) => false,
    };
    c.check(
        "T4 call(\"thread/queue/add\") is protocol_method_not_allowed",
        refused && world.adds().is_empty(),
    );
}

fn t6_t9_helper(c: &mut Checks) {
    let world = World::new("t6-delete", &plan("gone", "pass", "accept"));
    let mut backend = world.backend(true);
    let deleted = backend.delete_queue(THREAD, QUEUED);
    c.check(
        "T6 delete_queue on the route deletes",
        matches!(deleted, Ok(true)),
    );
    let usage = backend.usage().unwrap_or_default();
    c.check(
        "T6 usage() reads on the route",
        word(&usage, "reason") != "usage_probe_unavailable",
    );
    let world = World::new(
        "t6-refused",
        "{\"help\": \"gone\", \"schema\": \"pass\", \"delete\": \"refused\"}",
    );
    let mut backend = world.backend(true);
    c.check(
        "T6 a delete Codex refuses is false (A7 then: submission_unknown)",
        matches!(backend.delete_queue(THREAD, QUEUED), Ok(false)),
    );
    let world = World::new("t9-open", &plan("gone", "pass", "accept"));
    let mut backend = world.backend(true);
    let opened = Protocol::open(&mut backend)
        .map(|mut client| client.close())
        .is_ok();
    c.check(
        "T9 the helper the advanced channels open passes compatible() on the route",
        opened,
    );
}

fn t8_report(c: &mut Checks) {
    use car_codex::compat::report::build_report;
    let mut checks = Map::new();
    for (name, result) in standing::ACCEPTED_CHECKS {
        checks.insert(Str::from(name), Value::from(result));
    }
    let engine = |checks: &Map| {
        let version = Value::from("0.999.0");
        let capabilities = standing::evaluate(checks, &version, &[]);
        let mut found = Map::new();
        for (key, value) in [
            ("found", Value::Bool(true)),
            ("version", version),
            ("signature", Value::Null),
            ("path_digest", Value::Null),
            ("candidates", Value::from(1)),
        ] {
            found.insert(Str::from(key), value);
        }
        let mut data = Map::new();
        for (key, value) in [
            ("bundled", Value::from("ok")),
            ("bundled_sequence", Value::Null),
            ("cache", Value::from("absent")),
            ("cache_sequence", Value::Null),
            ("cache_origin", Value::Null),
            ("fetched_at", Value::Null),
            ("source", Value::from("none")),
            ("expired", Value::Bool(false)),
        ] {
            data.insert(Str::from(key), value);
        }
        build_report(
            1.9e9,
            "0.6.27",
            Value::Object(found),
            Value::Object(data),
            checks,
            Value::Object(capabilities),
            None,
        )
    };
    let mut on_pass = checks.clone();
    on_pass.insert(Str::from(QUEUE_ADD_CHECK), Value::from("PASS"));
    let report = engine(&on_pass).unwrap_or(Value::Null);
    let keys = |report: &Value| match report {
        Value::Object(map) => match map.get("checks") {
            Some(Value::Object(checks)) => checks
                .keys()
                .map(|key| key.as_str().unwrap_or_default().to_owned())
                .collect(),
            _ => Vec::new(),
        },
        _ => Vec::<String>::new(),
    };
    c.check(
        "T8 a report on a queue-check PASS engine carries no new key (the tag's 14 checks)",
        !keys(&report).contains(&QUEUE_ADD_CHECK.to_owned()) && keys(&report).len() == 14,
    );
    let mut routed = checks.clone();
    routed.insert(Str::from("queue_flags"), Value::from("FAIL"));
    routed.insert(Str::from(QUEUE_ADD_CHECK), Value::from("PASS"));
    let report = engine(&routed).unwrap_or(Value::Null);
    let get = |value: &Value, path: &[&str]| {
        let mut at = value.clone();
        for key in path {
            at = match &at {
                Value::Object(map) => map.get(*key).cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            };
        }
        at
    };
    c.check(
        "T8 on a queue-check FAIL engine the report carries protocol_queue_add_method, exact_thread_recovery COMPATIBLE",
        keys(&report).contains(&QUEUE_ADD_CHECK.to_owned())
            && get(&report, &["capabilities", "exact_thread_recovery", "state"]) == Value::from("COMPATIBLE")
            && get(&report, &["overall"]) == Value::from("structurally_compatible"),
    );
    let mut failed = checks.clone();
    failed.insert(Str::from("queue_flags"), Value::from("FAIL"));
    failed.insert(Str::from(QUEUE_ADD_CHECK), Value::from("FAIL"));
    let report = engine(&failed).unwrap_or(Value::Null);
    c.check(
        "T8 queue check FAIL + schema FAIL: exact_thread_recovery INCOMPATIBLE as v0.6.26",
        get(&report, &["capabilities", "exact_thread_recovery", "state"])
            == Value::from("INCOMPATIBLE"),
    );
    // Data in force (the bundled registry, and the same with its claim made INCOMPATIBLE): VERIFIED does not lift the
    // route above COMPATIBLE, INCOMPATIBLE still wins.
    let bundled = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../codex_auto_resume/data/codex_compat.json");
    let raw = std::fs::read(&bundled).unwrap_or_default();
    let limit = car_machine::compat::model::MAX_DOCUMENT_BYTES;
    let verified = car_machine::compat::model::parse_document(&raw, limit).ok();
    let incompatible = loads(&String::from_utf8_lossy(&raw))
        .ok()
        .and_then(|mut whole| {
            if let Value::Object(top) = &mut whole
                && let Some(Value::Array(engines)) = top.get_mut("engines")
                && let Some(Value::Object(first)) = engines.first_mut()
                && let Some(Value::Object(claims)) = first.get_mut("capabilities")
            {
                let mut claim = Map::new();
                claim.insert(Str::from("state"), Value::from("INCOMPATIBLE"));
                claim.insert(Str::from("reason"), Value::from("queue_interface_changed"));
                claim.insert(
                    Str::from("evidence"),
                    Value::Array(vec![Value::from(
                        "docs/evidence/compat/codex-cli-0.153.4.json",
                    )]),
                );
                claims.insert(Str::from("exact_thread_recovery"), Value::Object(claim));
            }
            let text = car_machine::json::to_string(&whole, &Default::default()).ok()?;
            car_machine::compat::model::parse_document(text.as_bytes(), limit).ok()
        });
    if let (Some(verified), Some(incompatible)) = (verified, incompatible) {
        let version = Value::from("codex-cli 0.153.4");
        let lifted = standing::evaluate(&routed, &version, &[("bundled", Some(&verified), true)]);
        let blocked =
            standing::evaluate(&routed, &version, &[("bundled", Some(&incompatible), true)]);
        let plain = standing::evaluate(&checks, &version, &[("bundled", Some(&verified), true)]);
        let state = |map: &Map| {
            get(
                &Value::Object(map.clone()),
                &["exact_thread_recovery", "state"],
            )
        };
        c.check(
            "T8 data VERIFIED does not lift the route above COMPATIBLE",
            state(&lifted) == Value::from("COMPATIBLE"),
        );
        c.check(
            "T8 data VERIFIED still verifies a queue-check PASS engine",
            state(&plain) == Value::from("VERIFIED"),
        );
        c.check(
            "T8 data INCOMPATIBLE still blocks the route",
            state(&blocked) == Value::from("INCOMPATIBLE"),
        );
        c.check(
            "T8 the gate's word on the route is at most structurally_compatible",
            standing::accepted_word_on(&version, &[("bundled", Some(&verified), true)], true)
                == "structurally_compatible"
                && standing::accepted_word_on(
                    &version,
                    &[("bundled", Some(&incompatible), true)],
                    true,
                ) == "incompatible",
        );
    } else {
        c.check("T8 the data documents parse", false);
    }
    let world = World::new("t8-backend", &plan("gone", "pass", "accept"));
    let mut backend = world.backend(true);
    let (found, _) = car_codex::compat::probes::engine_from_backend(&mut backend);
    c.check(
        "T8 engine_from_backend carries the check beside queue_flags FAIL",
        word(&found, "queue_flags") == "FAIL" && word(&found, QUEUE_ADD_CHECK) == "PASS",
    );
    let world = World::new("t8-flags", &plan("flags", "pass", "accept"));
    let mut backend = world.backend(true);
    let (found, _) = car_codex::compat::probes::engine_from_backend(&mut backend);
    c.check(
        "T8 engine_from_backend on a queue-check PASS engine has no new key",
        !found.contains_key(QUEUE_ADD_CHECK),
    );
}

fn t10_structure(c: &mut Checks) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    let mut stack = vec![src.clone()];
    while let Some(next) = stack.pop() {
        for entry in std::fs::read_dir(&next).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    let holding = |needle: &str| -> Vec<String> {
        let mut found: Vec<String> = files
            .iter()
            .filter(|path| {
                std::fs::read_to_string(path)
                    .unwrap_or_default()
                    .contains(needle)
            })
            .map(|path| {
                path.strip_prefix(&src)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        found.sort();
        found
    };
    c.check(
        "T10 only transport/mod.rs builds `codex queue --thread`",
        holding("\"--thread\".to_owned()") == ["transport/mod.rs"],
    );
    c.check(
        "T10 only appserver/ (the typed add) and schema/mod.rs (the judging) name thread/queue/add",
        holding("\"thread/queue/add\"")
            == ["appserver/helper.rs", "appserver/mod.rs", "schema/mod.rs"],
    );
    c.check(
        "T10 only schema/mod.rs starts the schema child",
        holding("\"generate-json-schema\"") == ["schema/mod.rs"],
    );
    c.check(
        "T10 every child core starts goes through car-platform's starter (CREATE_NO_WINDOW)",
        holding("std::process::Command").is_empty(),
    );
}

/// NU11R-3 (seat nu11r, plans/v0627-rust/REVIEW-nu11.md): design 1.2 caps the schema request at 60 s and asks the form
/// without `--experimental` again only "if that form is refused"; 1.11: "A tick blocked by the schema child: at most
/// 60 s". `schema::ask_schema` gives each form its own CHILD_SECONDS and takes a timed-out first form as a refusal, so
/// an engine whose schema command hangs holds the check (and the tick that asked) for two caps. Fails on 6e0f51082
/// (about 120 s); holds in about 60 s once the cap covers the whole request.
fn nu11r_3_schema_cap(c: &mut Checks) {
    car_codex::transport::forget_schemas();
    let world = World::new("nu11r-3-slow", &plan("gone", "slow", "accept"));
    let backend = world.backend(true);
    let began = Instant::now();
    let asked = car_codex::schema::ask_schema(&backend);
    let took = began.elapsed().as_secs_f64();
    c.check(
        &format!(
            "NU11R-3 a schema request that never ends is UNAVAILABLE within one 60 s cap (took {took:.0} s, {} forms)",
            world.runs("generate-json-schema")
        ),
        asked.verdict == "UNAVAILABLE" && took <= car_codex::schema::CHILD_SECONDS + 10.0,
    );
}

#[path = "app_codex/process.rs"]
mod app_scene;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .iter()
        .any(|each| ["--version", "--help", "queue", "app-server"].contains(&each.as_str()))
    {
        std::process::exit(engine(&args));
    }
    let mut c = Checks { failed: Vec::new() };
    t1_schema(&mut c);
    t2_routes(&mut c);
    t3_t4_t5_t7_answers(&mut c);
    t4_allow_list(&mut c);
    t6_t9_helper(&mut c);
    t8_report(&mut c);
    t10_structure(&mut c);
    nu11r_3_schema_cap(&mut c);
    app_scene::compare();
    if c.failed.is_empty() {
        println!("nu11_route: every check holds");
    } else {
        println!("nu11_route: {} failed: {:?}", c.failed.len(), c.failed);
        std::process::exit(1);
    }
}
