//! Exercise the watcher exports with a private registry hive and a local test executable.
#![allow(dead_code)]

use std::io::{BufRead, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use car_machine::json::{self, Map, Value};
use car_watcher::api::Act;
// The watcher's loop holds its state connection, so the cache every check here takes off is SQLite's own count.
use car_store::memprobe::page_caches as held;

use crate::common;
use crate::meter::{self, Bounded, Found, Seeded, asked, plant, wanted};
use crate::world::World;

/// This program started as Codex's own (`codex.exe`): the version, the queue's help and the app server's answers.
/// None where it is the test.
pub fn as_codex() -> Option<i32> {
    let image = std::env::current_exe().ok()?;
    if !image.file_name()?.eq_ignore_ascii_case("codex.exe") {
        return None;
    }
    let mut words = std::env::args().skip(1).peekable();
    while words.peek().is_some_and(|word| word == "-c") {
        words.next();
        words.next();
    }
    let words: Vec<String> = words.collect();
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    match (word(0), word(1)) {
        ("--version", _) => println!("codex-cli 0.153.4"),
        ("queue", "--help") => println!(
            "Usage: codex queue --thread <THREAD> --message <MESSAGE>\n\nOptions:\n  --thread <THREAD>    the \
             conversation\n  --message <MESSAGE>  the text to queue"
        ),
        ("app-server", _) if words.iter().any(|each| each == "--stdio") || words.len() == 1 => {
            serve();
        }
        _ => return Some(2),
    }
    Some(0)
}

fn serve() {
    let home = std::env::var("CODEX_HOME").unwrap_or_default();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        let Ok(asked) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let (Some(id), Some(method)) = (asked.get("id"), asked["method"].as_str()) else {
            continue;
        };
        let window = |minutes: u64| serde_json::json!({"usedPercent": 12, "windowDurationMins": minutes, "resetsAt": 4_000_000_000u64});
        let answer = match method {
            "initialize" => {
                serde_json::json!({"id": id, "result": {"codexHome": home, "platformOs": "windows", "userAgent": "repeat"}})
            }
            "account/rateLimits/read" => {
                serde_json::json!({"id": id, "result": {"rateLimitsByLimitId": {"codex":
                    {"primary": window(300), "secondary": window(10080)}}}})
            }
            _ => {
                serde_json::json!({"id": id, "error": {"code": -32601, "message": "unknown"}})
            }
        };
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{answer}");
        let _ = out.flush();
    }
}

// ------------------------------------------------------------------ the exports, with the fault an export can have

/// One reply as text, handed back once - or, where the fault is planted, never.
fn taken(reply: *mut u8, length: usize) -> Option<String> {
    if reply.is_null() {
        return None;
    }
    // SAFETY: `length` bytes the core handed out.
    let text = String::from_utf8(unsafe { std::slice::from_raw_parts(reply, length) }.to_vec())
        .expect("utf-8");
    if !meter::is_planted(NEVER_FREED) {
        // SAFETY: handed back once with its own length.
        unsafe { car_core::car_free(reply, length) };
    }
    Some(text)
}

/// The fault planted for each action here: the host never hands a reply back.
const NEVER_FREED: &str = "car_free";

fn bridge(line: &str) -> String {
    let mut length = 0usize;
    // SAFETY: `line` lives for the call; `length` is ours.
    let reply = unsafe { car_core::car_bridge(line.as_ptr(), line.len(), &mut length) };
    taken(reply, length).expect("a reply")
}

pub(crate) fn post(action: &str) -> String {
    let mut length = 0usize;
    // SAFETY: as above.
    let reply = unsafe { car_core::car_post_action(action.as_ptr(), action.len(), &mut length) };
    taken(reply, length).expect("a reply")
}

fn next_event(timeout_ms: u32) -> Option<Value> {
    let mut length = 0usize;
    // SAFETY: as above.
    let reply = unsafe { car_core::car_next_event(timeout_ms, &mut length) };
    taken(reply, length).map(|text| json::from_str(&text).expect("json"))
}

/// Everything the core has to say, answered as the surfaces answer.
fn drained() {
    while let Some(event) = next_event(0) {
        answered(&event);
    }
}

fn answered(event: &Value) {
    match common::kind(event).as_str() {
        "surfaces" => drop(post(r#"{"action": "tray_started"}"#)),
        "close" => drop(post(r#"{"action": "closed"}"#)),
        "notice" => {
            // A notice's id is in its card, as the host reads it (src/gui/HostPump.cs).
            let id = common::get(common::get(event, "notice"), "id").clone();
            let mut done = Map::new();
            done.insert("action".into(), Value::from("notice_complete"));
            done.insert("id".into(), id);
            done.insert("shown".into(), Value::Bool(true));
            drop(post(
                &json::to_string(&Value::Object(done), &json::Options::wire()).expect("json"),
            ));
        }
        _ => {}
    }
}

fn until(kind: &str, seconds: u64) -> Option<Value> {
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        if let Some(event) = next_event(100) {
            answered(&event);
            if common::kind(&event) == kind {
                return Some(event);
            }
        }
    }
    None
}

// ------------------------------------------------------------------ the actions

/// One bridge command: what one round of it asks, each an argument (JSON) with the world's words in braces, or
/// another command's name and its argument.
pub struct Command {
    pub name: &'static str,
    pub arguments: &'static [&'static str],
}

pub const fn command(name: &'static str, arguments: &'static [&'static str]) -> Command {
    Command { name, arguments }
}

/// What both editions' bridges answer, in an order that ends where it began: what one argument turns off the next
/// turns on again.
pub const COMMANDS: &[Command] = &[
    command("status", &["{}"]),
    command("settings", &["{}"]),
    command("describe", &["{}"]),
    command("strings", &["{}"]),
    command("pending", &["{}"]),
    command("pending-all", &["{}"]),
    command("history", &["{}"]),
    command("state-access", &["{}"]),
    command("host-app", &["{}"]),
    command("dashboard", &["{}"]),
    command("power-action", &["{}"]),
    command("own-report", &["{}"]),
    command("home-suggestion", &["{}"]),
    command("detection-check", &["{}"]),
    command("failure-seen", &["{}"]),
    command("plugin-copy", &["{}"]),
    command("timeline", &[r#"{"interruption_id": "{finished}"}"#]),
    command("statistics", &["{}", r#"{"days": 7}"#]),
    command("logs", &["{}", r#"{"query": "watcher", "limit": 50}"#]),
    command(
        "check-setting",
        &[r#"{"name": "continuation_style", "value": "detailed"}"#],
    ),
    command(
        "conversation-message",
        &[
            r#"{"thread_id": "{thread}", "text": "go on with the plan"}"#,
            r#"{"thread_id": "{thread}", "text": null}"#,
        ],
    ),
    command(
        "preview-continuation",
        &[r#"{"category": "usage_limit", "changes": {}}"#],
    ),
    command(
        "once-words",
        &[
            r#"{"interruption_id": "{waiting}", "thread_id": "{thread}", "text": "only this once"}"#,
            r#"{"interruption_id": "{waiting}"}"#,
            r#"{"interruption_id": "{waiting}", "thread_id": "{thread}", "text": null}"#,
        ],
    ),
    command("compatibility", &["{}"]),
    command("diagnostics", &[r#"{"path": "{scratch}\\bundle.json"}"#]),
    command(
        "update",
        &[
            r#"{"continuation_style": "detailed"}"#,
            r#"{"continuation_style": "standard"}"#,
        ],
    ),
    command("defaults", &["{}"]),
    command(
        "startup",
        &[r#"{"enabled": true}"#, r#"{"enabled": false}"#],
    ),
    command(
        "enabled",
        &[r#"{"enabled": false}"#, r#"{"enabled": true}"#],
    ),
    command(
        "thread-enabled",
        &[
            r#"{"thread_id": "{thread}", "enabled": false}"#,
            r#"{"thread_id": "{thread}", "enabled": true}"#,
        ],
    ),
    command(
        "interruption-recovery",
        &[
            r#"{"interruption_id": "{waiting}", "thread_id": "{thread}", "enabled": false}"#,
            r#"{"interruption_id": "{waiting}", "thread_id": "{thread}", "enabled": true}"#,
        ],
    ),
    command(
        "postpone",
        &[r#"{"interruption_id": "{waiting}", "thread_id": "{thread}", "minutes": 30}"#],
    ),
    command(
        "unpostpone",
        &[
            r#"postpone {"interruption_id": "{waiting}", "thread_id": "{thread}", "until": {later}}"#,
            r#"{"interruption_id": "{waiting}", "thread_id": "{thread}"}"#,
        ],
    ),
    command(
        "thread-tier",
        &[
            r#"{"interruption_id": "{waiting}", "thread_id": "{thread}", "tier": "ask_first"}"#,
            r#"{"interruption_id": "{waiting}", "thread_id": "{thread}", "tier": null}"#,
        ],
    ),
    command("retry-now", &[r#"{"interruption_id": "{waiting}"}"#]),
    command("reset-budget", &[r#"{"interruption_id": "{waiting}"}"#]),
    command(
        "release-hold",
        &[r#"{"interruption_id": "{waiting}", "thread_id": "{thread}"}"#],
    ),
    command(
        "project-rule",
        &[
            r#"{"interruption_id": "{waiting}", "thread_id": "{thread}", "always": true}"#,
            r#"{"interruption_id": "{waiting}", "thread_id": "{thread}", "always": false}"#,
        ],
    ),
    command("home-dismiss", &[r#"{"path": "{scratch}\\other"}"#]),
    command(
        "power-arm",
        &[r#"{"action": "sleep", "after": "all_recovered", "repeat": "once", "grace_minutes": 5}"#],
    ),
    command("power-disarm", &["{}"]),
    command("rescan", &["{}"]),
    command("demo", &["{}"]),
    command("start-watcher", &["{}"]),
    command("compat-import", &[r#"{"path": "{scratch}\\none.json"}"#]),
    command("compat-refresh", &["{}"]),
    command("cancel", &[r#"{"interruption_id": "{finished}"}"#]),
    command("cancel-thread", &[r#"{"thread_id": "{finished thread}"}"#]),
];

/// Commands that end what the others need: asked last, in this order.
/// The advanced edition's commands that turn a capability off, and on again: after everything else.
const TURNS_OFF: &[&str] = &["advanced-disarm", "advanced-arm", "advanced-disarm-all"];

pub const LAST: &[Command] = &[
    command("cancel-all", &["{}"]),
    command("clear-history", &["{}"]),
];

/// What the tray, the popup and the cards post.
const POSTS: &[(&str, &[&str])] = &[
    (
        "host-popup",
        &[
            r#"{"action": "popup", "call": "get_status", "args": []}"#,
            r#"{"action": "popup", "call": "list_pending", "args": []}"#,
            r#"{"action": "popup", "call": "set_enabled", "args": [false]}"#,
            r#"{"action": "popup", "call": "set_enabled", "args": [true]}"#,
        ],
    ),
    (
        "host-seen",
        &[
            r#"{"action": "failure_seen"}"#,
            r#"{"action": "mark_seen"}"#,
        ],
    ),
    (
        "host-open",
        &[
            r#"{"action": "open_dashboard", "page": "history"}"#,
            r#"{"action": "open_chat", "thread": "00000000-0000-4000-8000-000000000001"}"#,
        ],
    ),
    (
        "host-cards",
        &[
            r#"{"action": "cards_attached"}"#,
            r#"{"action": "notice_complete", "id": 1, "shown": true}"#,
            r#"{"action": "cards_detached"}"#,
        ],
    ),
    (
        "host-menu",
        &[
            r#"{"action": "toggle", "paused": false}"#,
            r#"{"action": "toggle", "paused": true}"#,
            r#"{"action": "disarm_power"}"#,
            r#"{"action": "log", "line": "a line of the surfaces"}"#,
            r#"{"action": "numbers", "managed": 4194304, "collections": 3, "popups": 2}"#,
            r#"{"action": "notice_action", "uri": "codex-auto-resume:none"}"#,
        ],
    ),
];

/// The words of this run's world an argument may name.
struct Words {
    scratch: String,
    waiting: String,
    thread: String,
    finished: String,
    finished_thread: String,
    /// A time after the waiting one's own reset.
    later: String,
}

impl Words {
    fn fill(&self, argument: &str) -> String {
        let mut said = argument
            .replace("{scratch}", &self.scratch.replace('\\', "\\\\"))
            .replace("{waiting}", &self.waiting)
            .replace("{finished thread}", &self.finished_thread)
            .replace("{thread}", &self.thread)
            .replace("{later}", &self.later)
            .replace("{finished}", &self.finished);
        if said.contains("{generation}") {
            let listed = bridge(r#"{"id": 1, "command": "advanced-list", "argument": {}}"#);
            let reply: serde_json::Value = serde_json::from_str(&listed).expect("json");
            let generation = reply["reply"]["result"]["generation"].to_string();
            said = said.replace("\"{generation}\"", &generation);
        }
        said
    }
}

/// One round of a command: its last reply's refusal, or "".
fn ask(words: &Words, command: &Command) -> String {
    let mut refused = String::new();
    let mut made = String::new();
    for argument in command.arguments {
        // Another command's argument has its name before it.
        let (name, argument) = match argument.split_once(" {") {
            Some((name, rest)) if !name.is_empty() && !name.starts_with('{') => {
                (name, format!("{{{rest}"))
            }
            _ => (command.name, (*argument).to_owned()),
        };
        let line = format!(
            "{{\"id\": 7, \"command\": \"{name}\", \"argument\": {}}}",
            words.fill(&argument).replace("\"{made}\"", &made)
        );
        let reply = bridge(&line);
        let reply: serde_json::Value = serde_json::from_str(&reply).expect("json");
        // The number of what this round added, for the request that takes it away again.
        let result = &reply["reply"]["result"];
        let newest = result["prompts"].as_array().and_then(|all| {
            all.iter()
                .filter_map(|each| each["prompt_id"].as_u64())
                .max()
        });
        if let Some(number) = result["rule"].as_u64().or(newest) {
            made = number.to_string();
        }
        if std::env::var_os("CAR_REPEAT_SAY").is_some() {
            println!("{line:.300}\n    {:.700}", reply["reply"].to_string());
        }
        // The advanced edition's commands refuse in their result.
        if reply["reply"]["ok"] != true || result["done"] == false {
            refused = format!("{}", reply["reply"]);
        }
    }
    drained();
    refused
}

/// The wake event set, and the tick it makes waited for by the snapshot that ends it.
fn tick(wake: &car_platform::sync::WakeEvent) {
    drained();
    assert!(wake.signal(), "the watcher hears its wake event");
    let snapshot = until("snapshot", 60);
    assert!(snapshot.is_some(), "a tick ends with a snapshot");
}

/// N before an action is judged here, and for its planted fault.
const ROUNDS: u64 = 4;
const PLANTED: usize = 2;

pub(crate) struct Run<'a> {
    pub(crate) bounded: &'a Bounded,
    pub(crate) rounds: usize,
    pub(crate) wrong: Vec<String>,
}

impl Run<'_> {
    pub(crate) fn judge(&mut self, name: &str, act: &mut dyn FnMut()) {
        if !wanted(name) {
            return;
        }
        let began = Instant::now();
        let found = meter::check(name, self.rounds, self.bounded, &held, act);
        self.tell(&found);
        // Its fault: the replies of this action are never handed back.
        plant(NEVER_FREED);
        let few = PLANTED.min(self.rounds / 2);
        let mut found = meter::check(name, few, self.bounded, &held, act);
        if !found.named("car_core::abi") {
            // A queued snapshot can outlast settled() and drop 117 blocks at the next drain
            // (52173915502: +122, -94). Add small refusal replies only to the retry's counts.
            // The stacks must still name the original action alone.
            found = meter::check(name, self.rounds, self.bounded, &held, &mut || {
                act();
                if !meter::naming() {
                    for _ in 0..256 {
                        post("");
                    }
                }
            });
        }
        plant("");
        if !found.named("car_core::abi") {
            let why = "replies never handed back were not caught";
            self.wrong.push(format!("{name}: {why}: {}", found.told()));
        }
        println!("    {:.1} s", began.elapsed().as_secs_f64());
    }

    fn tell(&mut self, found: &Found) {
        println!("{}", found.told());
        if !found.kept.is_empty() {
            self.wrong.push(format!("kept: {}", found.told()));
        }
    }
}

/// One command's reply, for what an edition does before anything is judged.
pub fn said(command: &str, argument: serde_json::Value) -> serde_json::Value {
    let line = serde_json::json!({"id": 1, "command": command, "argument": argument});
    let mut reply: serde_json::Value =
        serde_json::from_str(&bridge(&line.to_string())).expect("json");
    reply["reply"].take()
}

/// The whole check of one edition's watcher. `more` are the edition's own commands; `ready` sets the edition up once
/// the watcher has had its first tick.
pub fn all(edition: &str, more: &[Command], bounded: &Bounded, ready: &dyn Fn()) {
    // The advanced edition attaches a file of its own to the state's connection.
    meter::capped(1 + i64::from(edition == "advanced"));
    let scratch = common::scratch(
        &format!("repeat-{edition}"),
        Some(r#"{"show_tray": true, "notifications": false, "notification_card": false}"#),
    );
    let hives = scratch.base.join("hives");
    // Where the official app puts its engine, under the scratch LOCALAPPDATA: discovery takes it from nowhere else.
    let engine = ["OpenAI", "Codex", "bin", "5ca1ab1e", "codex.exe"]
        .iter()
        .fold(scratch.base.clone(), |folder, name| folder.join(name));
    std::fs::create_dir_all(engine.parent().expect("bin")).expect("bin");
    std::fs::copy(std::env::current_exe().expect("this"), &engine).expect("codex.exe");
    // SAFETY: this program has one thread yet; it is its own harness.
    unsafe {
        for guard in [
            car_brand::names::ENV_CAR_NO_REAL_LAUNCH,
            car_brand::names::ENV_CAR_NO_REAL_POWER,
            car_brand::names::ENV_CAR_NO_REAL_SECRETS,
            car_brand::names::ENV_CAR_NO_REAL_NETWORK,
            car_brand::names::ENV_CAR_NO_REAL_PROCESSES,
            car_brand::names::ENV_CAR_NO_REAL_TOAST,
            car_brand::names::ENV_CAR_NO_REAL_IPC,
        ] {
            std::env::set_var(guard, "1");
        }
        std::env::set_var(car_brand::names::ENV_CAR_NO_REAL_REGISTRY, &hives);
        std::env::set_var("CODEX_AUTO_RESUME_CODEX_EXE", &engine);
    }
    assert_eq!(
        car_platform::registry::private_for_this_process(),
        Ok(true),
        "no registry of this PC is written"
    );
    let words = history(&scratch.base);
    let home = scratch.home.clone();
    // As the watcher spells it: the events' names are made of the text.
    let state = car_watcher::app::paths(Some(&home.to_string_lossy()), "")
        .expect("paths")
        .state_dir;
    assert_eq!(
        common::start(&common::start_request(&home)),
        r#"{"abi": 1, "ok": true}"#
    );
    assert!(until("snapshot", 60).is_some(), "the watcher's first tick");
    ready();
    let wake = car_platform::sync::WakeEvent::new(&state).expect("the wake event's name");

    // The loop answers a wake at most every 5 s (WAKE_COALESCE_SECONDS), so a tick here costs that long.
    let mut run = Run {
        bounded,
        rounds: 2,
        wrong: Vec::new(),
    };
    run.judge("host-tick", &mut || tick(&wake));
    run.rounds = asked("CAR_REPEAT_ROUNDS", ROUNDS) as usize;
    assert!(
        !common::log(&home).contains(concat!(
            car_config::product_text!(log_adapter, "initialising Codex adapter"),
            " failed"
        )),
        "{}",
        common::log(&home)
    );
    for (name, posts) in POSTS {
        run.judge(name, &mut || {
            for action in *posts {
                post(action);
            }
            drained();
        });
    }
    let asked_of = |name: &str| format!("bridge-{name}");
    // An edition's commands that turn its capabilities off come last, as LAST does: what is judged before runs with
    // them on.
    let (late, more): (Vec<&Command>, Vec<&Command>) = more
        .iter()
        .partition(|command| TURNS_OFF.contains(&command.name));
    let every: Vec<&Command> = COMMANDS.iter().chain(more).collect();
    for command in &every {
        let name = asked_of(command.name);
        if !wanted(&name) {
            continue;
        }
        let refused = ask(&words, command);
        if !refused.is_empty() {
            println!("    {name} answers {refused:.300}");
        }
        run.judge(&name, &mut || drop(ask(&words, command)));
    }
    mixed(&mut run, &words, &every, &wake);
    for command in LAST.iter().chain(late) {
        run.judge(&asked_of(command.name), &mut || drop(ask(&words, command)));
    }
    // SAFETY: no argument.
    assert_eq!(car_core::car_stop(), 0);
    assert!(until("ended", 60).is_some(), "the watcher ends");
    run.judge_cycle(&home);
    assert!(run.wrong.is_empty(), "{}", run.wrong.join("\n\n"));
}

/// Every action here in an order the seed gives, in one watcher.
fn mixed(
    run: &mut Run,
    words: &Words,
    commands: &[&Command],
    wake: &car_platform::sync::WakeEvent,
) {
    if !wanted("host-mixed") {
        return;
    }
    let began = Instant::now();
    let seed = asked("CAR_REPEAT_SEED", 20_261_219);
    let mut order = Seeded(seed);
    println!("host mixed: CAR_REPEAT_SEED={seed} replays this order");
    let rounds = asked("CAR_REPEAT_MIX", 2) as usize;
    let mut round = || {
        for each in order.order(commands.len() + POSTS.len() + 1) {
            if each < commands.len() {
                ask(words, commands[each]);
            } else if let Some((_, posts)) = POSTS.get(each - commands.len()) {
                for action in *posts {
                    post(action);
                }
                drained();
            } else {
                tick(wake);
            }
        }
    };
    let found = meter::check("host-mixed", rounds, run.bounded, &held, &mut round);
    run.tell(&found);
    println!("    {:.1} s", began.elapsed().as_secs_f64());
}

impl Run<'_> {
    /// A watcher started, its first tick, stopped and waited for: what a restart inside one host would leave.
    fn judge_cycle(&mut self, home: &Path) {
        if !wanted("host-watcher-cycle") {
            return;
        }
        let began = Instant::now();
        let request: Value = json::from_str(&common::start_request(home)).expect("json");
        let mut cycle = || {
            meter::passed("watcher.start");
            let watcher = car_watcher::api::Watcher::start(&request, car_watcher::api::null, "")
                .unwrap_or_else(|why| panic!("{why:?}"));
            let mut stopped = false;
            let end = Instant::now() + Duration::from_secs(60);
            while !watcher.ended() && Instant::now() < end {
                let Some(event) = watcher.next_event(Duration::from_millis(100)) else {
                    continue;
                };
                match common::kind(&event).as_str() {
                    "surfaces" => drop(watcher.act(Act::TrayStarted(&Map::new()))),
                    "close" => drop(watcher.act(Act::Closed)),
                    "snapshot" if !stopped => {
                        stopped = true;
                        watcher.stop();
                    }
                    _ => {}
                }
            }
            assert!(watcher.ended(), "the watcher ends");
            watcher.join();
        };
        let found = meter::check("host-watcher-cycle", 3, self.bounded, &held, &mut cycle);
        self.tell(&found);
        plant("watcher.start");
        let found = meter::check("host-watcher-cycle", 2, self.bounded, &held, &mut cycle);
        plant("");
        if !found.named("planted_leak") {
            self.wrong.push(format!(
                "host-watcher-cycle: the fault planted at its start was not caught: {}",
                found.told()
            ));
        }
        println!("    {:.1} s", began.elapsed().as_secs_f64());
    }
}

/// A finished recovery and one that waits, written by the product's own engine before the watcher starts.
fn history(base: &Path) -> Words {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("now")
        .as_secs_f64();
    let mut world = World::at(base, now - 7200.0, &|_, _, _| {
        std::sync::Arc::new(car_policy::plug::Guarded::null())
    });
    let finished_thread = world.conversation();
    let failed = world.clock.now();
    world.codex(|codex| codex.fail_usage(&finished_thread, failed, failed + 600.0));
    world.tick(1.0);
    world.clock.turn(700.0);
    for _ in 0..6 {
        world.tick(65.0);
    }
    let thread = world.conversation();
    let failed = world.clock.now();
    world.codex(|codex| codex.fail_usage(&thread, failed, now + 360_000.0));
    world.tick(1.0);
    let words = Words {
        scratch: base.to_string_lossy().into_owned(),
        waiting: world.record(&thread),
        finished: world.record(&finished_thread),
        thread,
        finished_thread,
        later: format!("{}", (now + 400_000.0) as i64),
    };
    assert!(
        !words.waiting.is_empty() && !words.finished.is_empty(),
        "both records are there"
    );
    words
}
