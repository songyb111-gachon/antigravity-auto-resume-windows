//! Seat bridge43 (v0.6.27-beta.3 live acceptance, V15 note 6): how many codex.exe an account card's read starts.
//!
//! While the Advanced page's account cards were opened, the Dashboard's bridge started 43 short codex.exe in 40 seconds:
//! every account read found Codex again (`codex --version` and `codex queue --help` while weighing the engine, the two
//! again for the one picked) before the App Server it asked. These checks count the starts through a stand-in engine.
//!
//! Its own harness (`harness = false`), as nu11p_mqr is: run with no arguments it is the test; started as `codex.exe`
//! (a copy in a scratch bin folder) it is the engine, which writes one line for each start in `starts.log` beside it and
//! answers `--version`, `queue --help` and the App Server's `initialize` and `account/read`. It never starts the real
//! codex.exe and reads no real home: the Codex home, the product home and the engine are scratch folders, the machine a
//! stand-in. Arguments after `--` are name prefixes: only the checks whose names start with one of them run.
//! Run: `cargo test --locked -p car-adv --test bridge43_starts` (in src/advanced/rust/).

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use car_adv_codex::codex::account;
use car_adv_codex::codex::account::{Live, Opener, Session};
use car_adv_codex::codex::authfile::Fault;
use car_adv_codex::codex::inuse::Discovery;
use car_adv_codex::codex::kept;
use car_codex::errors::{Error, Result};
use car_codex::system::System;
use car_machine::compat::loads;
use car_machine::json::Value;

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

#[derive(Debug)]
struct NoLinks;

impl car_config::Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

// ------------------------------------------------------------------------------------------------ the engine's part
fn beside() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

fn log(line: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(beside().join("starts.log"))
    {
        let _ = writeln!(file, "{line}");
    }
}

fn answer(id: &Value, result: &str) -> String {
    let id = car_machine::json::to_string(id, &Default::default()).unwrap_or_default();
    format!("{{\"id\": {id}, \"result\": {result}}}")
}

/// The App Server: `initialize` names the Codex home it was started on, `account/read` a Plus account; it ends when its
/// input does.
fn server() {
    let home = std::env::var("CODEX_HOME").unwrap_or_default();
    let home = car_machine::json::to_string(&Value::from(home.as_str()), &Default::default())
        .unwrap_or_default();
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(Value::Object(request)) = &loads(&line) else {
            continue;
        };
        let Some(id) = request.get("id") else {
            continue;
        };
        let method = match request.get("method") {
            Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
            _ => String::new(),
        };
        let reply = match method.as_str() {
            "initialize" => answer(
                id,
                &format!("{{\"codexHome\": {home}, \"userAgent\": \"stand-in\"}}"),
            ),
            "account/read" => answer(
                id,
                "{\"account\": {\"type\": \"chatgpt\", \"email\": \"person@example.com\", \"planType\": \"plus\"}, \"requiresOpenaiAuth\": true}",
            ),
            _ => answer(id, "{}"),
        };
        let _ = writeln!(stdout, "{reply}");
        let _ = stdout.flush();
    }
}

fn engine(args: &[String]) -> i32 {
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
    log(&format!("run {}", positional.join(" ")));
    let refused = beside().join("refuse").exists();
    match positional.as_slice() {
        ["--version", ..] if refused => 1,
        ["--version", ..] => {
            println!("codex-cli {CODEX}");
            0
        }
        ["queue", "--help", ..] => {
            println!("Usage: codex queue --thread <THREAD> --message <MESSAGE>");
            0
        }
        ["app-server", ..] => {
            server();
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
    product: PathBuf,
}

impl Rig {
    fn new(case: &str) -> Rig {
        let base =
            std::env::temp_dir().join(format!("car-v0627-bridge43-{}-{case}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (bin, home, product) = (
            base.join("bin"),
            base.join("codex-home"),
            base.join("product"),
        );
        for folder in [&bin, &home, &product] {
            std::fs::create_dir_all(folder).expect("a scratch folder");
        }
        std::fs::copy(
            std::env::current_exe().expect("this test"),
            bin.join("codex.exe"),
        )
        .expect("the engine copy");
        kept::forget();
        Rig {
            base,
            bin,
            home,
            product,
        }
    }

    fn exe(&self) -> String {
        self.bin.join("codex.exe").to_string_lossy().into_owned()
    }

    fn live(&self) -> Live {
        Live {
            installation: self.product.to_string_lossy().into_owned(),
            settings_file: self.product.join("settings.json"),
            capability: account::CAPABILITY,
            product_version: "0.6.27".to_owned(),
        }
    }

    /// The starts so far whose arguments begin with `word`, or all of them for "".
    fn starts(&self, word: &str) -> usize {
        std::fs::read_to_string(self.bin.join("starts.log"))
            .unwrap_or_default()
            .lines()
            .filter(|line| {
                line.strip_prefix("run ")
                    .is_some_and(|rest| rest.starts_with(word))
            })
            .count()
    }

    /// `act` with the discovery the product makes, on this rig's machine: the engine named by
    /// CODEX_AUTO_RESUME_CODEX_EXE, the Codex home by CODEX_HOME.
    fn discovered<T>(&self, act: impl FnOnce(&Discovery) -> T) -> T {
        let (exe, home) = (self.exe(), self.home.to_string_lossy().into_owned());
        let env = move |name: &str| match name {
            car_config::paths::ENV_CODEX_EXE => Some(exe.clone()),
            "CODEX_HOME" => Some(home.clone()),
            _ => None,
        };
        let os = car_config::Os::here(false, Arc::new(NoLinks));
        act(&Discovery {
            system: Arc::new(Stand),
            env: &env,
            os: &os,
            product_version: "0.6.27".to_owned(),
        })
    }

    /// One read of the account card (`advanced-account`'s `account_read`): `codex::account::read` through the
    /// installation's own sessions.
    fn card_read(&self) -> Value {
        let live = self.live();
        self.discovered(|discovery| {
            account::read(&Through {
                live: &live,
                discovery,
            })
        })
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        kept::forget();
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// The product's sessions (`Live::open`) through the rig's discovery.
struct Through<'a> {
    live: &'a Live,
    discovery: &'a Discovery<'a>,
}

impl Opener for Through<'_> {
    fn open(&self, home: Option<&Path>) -> std::result::Result<Box<dyn Session + '_>, Fault> {
        self.live.open_with(self.discovery, home)
    }
}

/// Whether two spellings name the same file or folder: discovery hands out the engine's final path (its long name),
/// where TEMP may spell the same folder by its 8.3 short name (the GitHub runner's `RUNNER~1`).
fn same_file(one: impl AsRef<Path>, other: impl AsRef<Path>) -> bool {
    match (std::fs::canonicalize(one), std::fs::canonicalize(other)) {
        (Ok(one), Ok(other)) => one == other,
        _ => false,
    }
}

fn present(read: &Value) -> bool {
    matches!(read, Value::Object(map) if matches!(map.get("present"), Some(Value::Bool(true))))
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

    fn check(&mut self, name: &str, holds: bool) {
        self.ran += 1;
        println!("{} {name}", if holds { "ok  " } else { "FAIL" });
        if !holds {
            self.failed.push(name.to_owned());
        }
    }
}

// ------------------------------------------------------------------------------------------------ the checks
/// The card opened and read again four times (a reopen, the 2-second polls of a sign-in): the engine is weighed and
/// checked once - `--version` and `queue --help` twice each, as one read made them before - and each read after starts
/// only the App Server it asks. Before seat bridge43 each read started five: 25 for these five reads, 9 now.
fn a_card_read_starts_one_codex_after_the_first(c: &mut Checks) {
    let rig = Rig::new("reads");
    let reads: Vec<Value> = (0..5).map(|_| rig.card_read()).collect();
    let (version, help, server) = (
        rig.starts("--version"),
        rig.starts("queue --help"),
        rig.starts("app-server"),
    );
    println!(
        "     five card reads: {} starts (--version {version}, queue --help {help}, app-server {server})",
        rig.starts("")
    );
    c.check(
        "every read answers the account as the first did",
        reads.iter().all(present) && reads.iter().all(|read| *read == reads[0]),
    );
    c.check(
        "the engine is checked once for five reads",
        version == 2 && help == 2,
    );
    c.check("each read still asks Codex itself", server == 5);
    c.check("five reads start nine codex.exe", rig.starts("") == 9);
}

/// Read usage and the switch open sessions on each saved account's home: a checked copy of the installation's own
/// Codex on that home, so no `--version` of its own.
fn a_saved_accounts_home_starts_no_check_of_its_own(c: &mut Checks) {
    let rig = Rig::new("homes");
    let other = rig.base.join("saved-home");
    std::fs::create_dir_all(&other).expect("a saved home");
    let live = rig.live();
    let made: Vec<_> = (0..3)
        .map(|_| rig.discovered(|discovery| live.backend_with(discovery, Some(&other))))
        .collect();
    c.check(
        "each saved home's Backend is made on that home with the engine's version",
        made.iter().all(|made| {
            made.as_ref().is_ok_and(|made| {
                same_file(&made.codex_home, &other)
                    && made.engine_version.as_deref() == Some(&format!("codex-cli {CODEX}"))
                    && same_file(&made.codex_exe, rig.exe())
            })
        }),
    );
    c.check(
        "three saved homes start no check beyond the installation's one",
        rig.starts("--version") == 2 && rig.starts("queue --help") == 2,
    );
}

/// A new engine file (Codex updated in place) is weighed and checked again at the next read.
fn a_new_engine_file_is_checked_again(c: &mut Checks) {
    let rig = Rig::new("stamp");
    rig.card_read();
    // The App Server the read started may still be ending (its image held open): the stamp waits for it, up to 10 s.
    let mut file = std::fs::File::options().write(true).open(rig.exe());
    for _ in 0..100 {
        if file.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        file = std::fs::File::options().write(true).open(rig.exe());
    }
    let file = file.expect("the engine copy");
    file.set_modified(std::time::SystemTime::now() + Duration::from_secs(3600))
        .expect("a new stamp");
    drop(file);
    let read = rig.card_read();
    c.check(
        "a new stamp checks the engine again",
        present(&read) && rig.starts("--version") == 4 && rig.starts("queue --help") == 4,
    );
}

/// What was found is kept for `kept::KEPT_FOR` and no longer.
fn the_kept_codex_runs_out(c: &mut Checks) {
    let rig = Rig::new("time");
    let installation = rig.product.to_string_lossy().into_owned();
    let settings = rig.product.join("settings.json");
    let now = Instant::now();
    let ask = |at: Instant| {
        rig.discovered(|discovery| {
            kept::backend(Some(&installation), Some(&settings), discovery, at).is_ok()
        })
    };
    let first = ask(now);
    let within = ask(now + kept::KEPT_FOR - Duration::from_secs(1));
    let after_within = rig.starts("--version");
    let later = ask(now + kept::KEPT_FOR + Duration::from_secs(1));
    c.check(
        "within the time no check, after it a new one",
        first && within && later && after_within == 2 && rig.starts("--version") == 4,
    );
}

/// Seat usagecache: the usage meter's read (the Dashboard's and the watcher's poll, a credit spend, the anchor's look all
/// take `engine::usage::system_backend`) finds Codex as the account cards do, kept a short while: five reads weigh and
/// check the engine once and each still starts the App Server it asks. Before, each read started `--version` and
/// `queue --help` twice: 25 starts for these five reads, 9 now.
fn a_usage_read_starts_one_codex_after_the_first(c: &mut Checks) {
    use car_adv_codex::codex::session::Channel;
    let rig = Rig::new("usage");
    let text = rig.product.to_string_lossy().into_owned();
    let paths = car_config::Paths::new(
        Some(&text),
        &text,
        &|_| None,
        car_config::Os::here(false, Arc::new(NoLinks)),
    )
    .expect("the product's paths");
    let reads: Vec<bool> = (0..5)
        .map(|_| {
            let Ok(backend) =
                rig.discovered(|discovery| car_adv::engine::usage::backend_with(&paths, discovery))
            else {
                return false;
            };
            let Ok(mut session) = car_adv_codex::codex::session::Session::new(
                backend,
                None,
                Some(car_adv_control::control::meter::METER),
                Vec::new(),
            ) else {
                return false;
            };
            let read = session.enter().is_ok()
                && session
                    .call("account/rateLimits/read", None)
                    .is_ok_and(|answer| matches!(answer, Value::Object(_)));
            session.exit();
            read
        })
        .collect();
    let (version, help, server) = (
        rig.starts("--version"),
        rig.starts("queue --help"),
        rig.starts("app-server"),
    );
    println!(
        "     five usage reads: {} starts (--version {version}, queue --help {help}, app-server {server})",
        rig.starts("")
    );
    c.check(
        "every usage read is answered",
        reads.iter().all(|read| *read),
    );
    c.check(
        "the engine is checked once for five usage reads",
        version == 2 && help == 2,
    );
    c.check("each usage read still asks Codex itself", server == 5);
}

/// An engine that fails its checks is refused at every read, as before, and asked again each time: a refusal is never
/// kept.
fn a_refusal_is_never_kept(c: &mut Checks) {
    let rig = Rig::new("refused");
    std::fs::write(rig.bin.join("refuse"), "").expect("the refusal");
    let reads: Vec<Value> = (0..3).map(|_| rig.card_read()).collect();
    c.check(
        "each read is the unknown answer and asks again",
        reads
            .iter()
            .all(|read| *read == account::parse(&Value::Null))
            && rig.starts("--version") == 3
            && rig.starts("app-server") == 0,
    );
    std::fs::remove_file(rig.bin.join("refuse")).expect("the refusal gone");
    c.check("once it passes the read answers", present(&rig.card_read()));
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
    let all: [(&str, Body); 6] = [
        (
            "a_card_read_starts_one_codex_after_the_first",
            a_card_read_starts_one_codex_after_the_first,
        ),
        (
            "a_saved_accounts_home_starts_no_check_of_its_own",
            a_saved_accounts_home_starts_no_check_of_its_own,
        ),
        (
            "a_new_engine_file_is_checked_again",
            a_new_engine_file_is_checked_again,
        ),
        ("the_kept_codex_runs_out", the_kept_codex_runs_out),
        ("a_refusal_is_never_kept", a_refusal_is_never_kept),
        (
            "a_usage_read_starts_one_codex_after_the_first",
            a_usage_read_starts_one_codex_after_the_first,
        ),
    ];
    for (name, body) in all {
        if c.wanted(name) {
            println!("-- {name}");
            body(&mut c);
        }
    }
    if c.failed.is_empty() {
        println!("bridge43_starts: every check holds ({} checks)", c.ran);
    } else {
        println!("bridge43_starts: {} failed: {:?}", c.failed.len(), c.failed);
        std::process::exit(1);
    }
}
