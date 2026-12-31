//! A weekly update check while idle (`idle_update_check`, v0.6.18): the Dashboard's Check for updates, run by the
//! watcher once a week (seat S7.2e2, `engine/updatecheck.py`).
//!
//! At most once in WEEK, only while no recovery is waiting, being sent or being watched, at P8 as an errand that starts
//! the check on a thread of its own: this installation's `scripts\bootstrap.ps1 -CheckOnly`, run by Windows PowerShell
//! from System32 by full path with no console, waited for at most CHECK_SECONDS and never killed. Its answer is read as
//! the window reads it (`offer`). An administrator's DisableUpdateCheck means no check. What it offers is kept as
//! stamps (`encode`) so a watcher that starts again shows it once in its life, until it is installed or put away. Each
//! check that ends says what it did in the watcher's log in one English line (`said`). It never downloads or installs
//! anything. It talks to GitHub through the script: a seat never runs it (P7-DESIGN 4); every diff hands `run`.

use car_platform::spawn::Child;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use car_config::Paths;
use car_machine::caught::catch;
use car_machine::json::Value;
use car_machine::vocab_gen::domain_states::{CLAIMED, IN_FLIGHT, OBSERVING, WAITING};
use car_policy::plug::{Errand, Guards, HookFailed, View};

use super::supervise::{Bound, lock, word};
use crate::capabilities::{Binding, Code, Raised, Said, Spoke};
use crate::vocabulary::OptionKey;

mod versions;
pub use versions::*;

pub const CAPABILITY: &str = crate::surfaces::UPDATE_CHECK;
pub const WEEK: i64 = 7 * 86400;
pub const CHECK_SECONDS: f64 = 120.0;
pub const LOOK_EVERY: f64 = 60.0;
/// The answers of `-CheckOnly`: the `update:` line's first word, with the exit code it comes with.
pub const ANSWERS: [(&str, i64); 4] = [
    ("current", 0),
    ("available", 10),
    ("newer-local", 11),
    ("unavailable", 12),
];
pub const HOME_VARIABLE: &str = car_config::names::ENV_PLUGIN_HOME;
pub const INSTALL_VARIABLES: [&str; 2] = [
    car_config::names::ENV_UPDATING_DASHBOARD,
    car_config::names::ENV_PROGRESS_LINES,
];
pub const MISSING: &str = "missing";
pub const NOT_STARTED: &str = "not_started";
pub const RUNNING: &str = "running";
/// The Dashboard's words for a check that did not answer: their key in the English catalog and the English beside it.
pub const COULD_NOT: [(&str, &str, &str); 4] = [
    (
        "unavailable",
        "diag.update_could_not_ask",
        "GitHub could not be asked just now. This says nothing about whether an update exists.",
    ),
    (
        MISSING,
        "diag.update_incomplete",
        "Files this installation is made of are missing, so it could not be checked. Install it again from the release archive.",
    ),
    (
        RUNNING,
        "diag.update_running",
        "It is taking longer than usual and is still working. It carries on in the background; look at this page again in a few minutes.",
    ),
    (
        "failed",
        "diag.update_failed",
        "The update check did not finish.",
    ),
];
pub const LOG_PREFIX: &str = "weekly update check: ";

/// `_last(printed, name)`: the rest of the last line of `printed` that starts with `name`, or None.
pub fn last(printed: &str, name: &str) -> Option<String> {
    let mut found = None;
    for line in printed.replace('\r', "").split('\n') {
        let line = car_machine::pytext::strip(line);
        if let Some(rest) = line.strip_prefix(name) {
            found = Some(rest.to_owned());
        }
    }
    found
}

fn answer_code(said: &str) -> Option<i64> {
    ANSWERS
        .iter()
        .find(|(word, _)| *word == said)
        .map(|(_, code)| *code)
}

/// `str.split(" ")` of the `update:` line, or nothing where there is none.
fn words_of(printed: &str) -> Vec<String> {
    last(printed, "update: ").map_or_else(Vec::new, |line| {
        line.split(' ').map(str::to_owned).collect()
    })
}

/// `offer(code, printed)`: (version, False) for a newer release, (version, True) for a newer pre-release, or None.
pub fn offer(code: &Value, printed: &str) -> Option<(String, bool)> {
    let words = words_of(printed);
    let said = words.first().map_or("", String::as_str);
    let expected = answer_code(said)?;
    if !car_store::value::py_eq(&Value::Int(expected.into()), code) {
        return None;
    }
    if said == "available" {
        let latest = words.get(2).map_or("", String::as_str);
        return release(latest).map(|_| (latest.to_owned(), false));
    }
    if said == "current" || said == "newer-local" {
        let pre = last(printed, "prerelease: ")?;
        let tail = pre.strip_prefix('v')?;
        if prerelease(tail).is_some() {
            return Some((tail.to_owned(), true));
        }
    }
    None
}

/// `english(why)`: the Dashboard's English words for a check that did not answer.
pub fn english(why: &str) -> String {
    let (_, key, fallback) = COULD_NOT
        .iter()
        .find(|(name, _, _)| *name == why)
        .unwrap_or(&COULD_NOT[3]);
    let mut text = car_words::l10n::text(key, "en", &[]).unwrap_or_else(|| (*fallback).to_owned());
    if why == RUNNING {
        let head = text
            .split(';')
            .next()
            .unwrap_or("")
            .trim_end_matches('.')
            .to_owned();
        text = head + ".";
    }
    text
}

/// What a check that ended answered: (exit code, what it printed), or None.
pub type Answered = Option<(Value, String)>;

/// `said(answered, why)`: the watcher's log line for a check that ended - versions only.
pub fn said(answered: &Answered, why: Option<&str>) -> String {
    let Some((code, printed)) = answered else {
        let why = why
            .filter(|why| *why == MISSING || *why == RUNNING)
            .unwrap_or("failed");
        return format!("{LOG_PREFIX}could not check: {}", english(why));
    };
    if let Some((version, prerelease)) = offer(code, printed) {
        return if prerelease {
            format!("{LOG_PREFIX}pre-release v{version} offered")
        } else {
            format!("{LOG_PREFIX}v{version} offered")
        };
    }
    let words = words_of(printed);
    let answer = words.first().and_then(|first| {
        answer_code(first)
            .filter(|expected| car_store::value::py_eq(&Value::Int((*expected).into()), code))
            .map(|_| first.as_str())
    });
    let mut shown: Vec<&str> = words
        .iter()
        .skip(1)
        .take(2)
        .map(|word| {
            if release(word).is_some() {
                word.as_str()
            } else {
                "?"
            }
        })
        .collect();
    shown.extend(["?", "?"]);
    match answer {
        Some("current") => format!(
            "{LOG_PREFIX}checked, nothing newer: v{} is the newest published release",
            shown[0]
        ),
        Some("newer-local") => format!(
            "{LOG_PREFIX}checked, nothing newer: this build is ahead of the newest published release, v{}",
            shown[1]
        ),
        Some("unavailable") => format!("{LOG_PREFIX}could not check: {}", english("unavailable")),
        _ => format!("{LOG_PREFIX}could not check: {}", english("failed")),
    }
}

/// `script_of(paths)`: `<home>\app\scripts\bootstrap.ps1`.
pub fn script_of(paths: &Paths) -> PathBuf {
    Path::new(&paths.home)
        .join(car_config::names::APP_DIR)
        .join("scripts")
        .join("bootstrap.ps1")
}

// ---------------------------------------------------------------------------------------------- the check
/// A child's exit code as Python's `returncode` (Windows' unsigned exit code).
fn returncode(status: std::process::ExitStatus) -> i64 {
    status.code().map_or(-1, |code| i64::from(code as u32))
}

/// `process.communicate(timeout=seconds)`: (exit code, stdout, stderr), or the child back where it has not ended in
/// time (its pipes still drained by threads of their own, as `communicate` after a TimeoutExpired would). One limit
/// covers the output and the exit (REVIEW-adv F3): a child that exited while one it started still holds its pipes has
/// not ended.
pub(crate) fn communicate(mut child: Child, seconds: f64) -> Result<Ended, Box<Late>> {
    let reader = |stream: Option<Box<dyn Read + Send>>| {
        let kept = Arc::new(Mutex::new(Vec::new()));
        let writing = kept.clone();
        let handle = stream.map(|mut stream| {
            std::thread::spawn(move || {
                // D15: a panic ends the reading, as a read that failed does.
                let _ = catch(|| {
                    let mut buffer = [0u8; 8192];
                    while let Ok(count) = stream.read(&mut buffer) {
                        if count == 0 {
                            break;
                        }
                        lock(&writing).extend_from_slice(&buffer[..count]);
                    }
                });
            })
        });
        (kept, handle)
    };
    let out = reader(
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    );
    let err = reader(
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    );
    Late {
        child,
        back: ReadBack { out, err },
    }
    .communicate(seconds)
}

type Drain = (Arc<Mutex<Vec<u8>>>, Option<std::thread::JoinHandle<()>>);

/// A child that ended: its exit code, what it printed, and what it wrote on stderr.
pub(crate) type Ended = (i64, Vec<u8>, Vec<u8>);

/// A child that has not ended in time, and its pipes still drained.
pub(crate) struct Late {
    pub(crate) child: Child,
    pub(crate) back: ReadBack,
}

/// The pipes of a child that has not ended in time, still drained.
pub(crate) struct ReadBack {
    out: Drain,
    err: Drain,
}

impl Late {
    /// `communicate(timeout=seconds)` again (or the first time): the readers joined with the time left - stdout, then
    /// stderr - then the exit waited for with what is left; the child back where either has not come in time. Waited
    /// for outside the runtime's Gil, as `subprocess` waits with the GIL let go (seat advgil).
    pub(crate) fn communicate(self, seconds: f64) -> Result<Ended, Box<Late>> {
        car_adv_machine::outside_the_gil(move || self.waited(seconds))
    }

    fn waited(mut self, seconds: f64) -> Result<Ended, Box<Late>> {
        let started = Instant::now();
        let left = || seconds - started.elapsed().as_secs_f64();
        for which in [0, 1] {
            loop {
                let pending = match which {
                    0 => &self.back.out.1,
                    _ => &self.back.err.1,
                }
                .as_ref()
                .is_some_and(|handle| !handle.is_finished());
                if !pending {
                    break;
                }
                if left() <= 0.0 {
                    return Err(Box::new(self));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    let code = returncode(status);
                    let (stdout, stderr) = self.back.finish();
                    return Ok((code, stdout, stderr));
                }
                Ok(None) if left() > 0.0 => std::thread::sleep(Duration::from_millis(20)),
                _ => return Err(Box::new(self)),
            }
        }
    }
}

impl ReadBack {
    /// What the child printed once it ended (the readers joined).
    pub(crate) fn finish(self) -> (Vec<u8>, Vec<u8>) {
        for handle in [self.out.1, self.err.1].into_iter().flatten() {
            let _ = handle.join();
        }
        let stdout = lock(&self.out.0).clone();
        let stderr = lock(&self.err.0).clone();
        (stdout, stderr)
    }
}

/// A check started (`subprocess.Popen(...)`'s process, [`CheckHands::start`]).
pub trait Checking: Send {
    /// `process.communicate(timeout=seconds)`: (returncode, what it printed), or Err(None) where it has not ended in
    /// time (TimeoutExpired); a raise of another kind is the caller's (`Err(Some(raised))`).
    fn communicate(&mut self, seconds: f64) -> Result<(Value, Vec<u8>), Option<Raised>>;
    /// Left to finish on its own, what it prints read and dropped (the reference's daemon `communicate`).
    fn leave(self: Box<Self>);
}

/// What `run_check` reaches (test seam, seat proxy5g: the advanced proxy hands the test's patched `pwsh.executable`,
/// `os.environ` and `subprocess.Popen`; the product's are [`SystemHands`]).
pub trait CheckHands {
    /// `pwsh.executable()`: Windows PowerShell's full path, or None.
    fn executable(&self) -> Result<Option<String>, Raised>;
    /// `dict(os.environ)`.
    fn environment(&self) -> Result<Vec<(OsString, OsString)>, Raised>;
    /// `subprocess.Popen(argv, stdin=DEVNULL, stdout=PIPE, stderr=PIPE, env=..., creationflags=CREATE_NO_WINDOW)`:
    /// Err(None) where it raised OSError (not started), Err(Some(raised)) for any other raise.
    fn start(
        &self,
        argv: &[String],
        environment: Vec<(OsString, OsString)>,
    ) -> Result<Box<dyn Checking>, Option<Raised>>;
}

/// The product's hands: car-platform's PowerShell, this process's environment and its starter.
pub struct SystemHands;

struct SystemChecking(Option<Child>);

impl Checking for SystemChecking {
    fn communicate(&mut self, seconds: f64) -> Result<(Value, Vec<u8>), Option<Raised>> {
        let child = self.0.take().ok_or(None)?;
        match communicate(child, seconds) {
            Ok((code, printed, _errors)) => Ok((Value::Int(code.into()), printed)),
            Err(late) => {
                let Late { child, back } = *late;
                // Left to finish, as the window leaves a check it calls "running": what it prints is read and dropped.
                std::thread::spawn(move || {
                    // D15: what it prints is dropped anyway; a panic ends the wait.
                    let _ = catch(move || {
                        let mut child = child;
                        let _ = child.wait();
                        let _ = back.finish();
                    });
                });
                Err(None)
            }
        }
    }
    fn leave(self: Box<Self>) {}
}

impl CheckHands for SystemHands {
    fn executable(&self) -> Result<Option<String>, Raised> {
        Ok(car_platform::pwsh::executable().map(|path| path.to_string_lossy().into_owned()))
    }
    fn environment(&self) -> Result<Vec<(OsString, OsString)>, Raised> {
        Ok(std::env::vars_os().collect())
    }
    fn start(
        &self,
        argv: &[String],
        environment: Vec<(OsString, OsString)>,
    ) -> Result<Box<dyn Checking>, Option<Raised>> {
        let spawn = car_platform::spawn::Spawn::new(argv.to_vec())
            .with_env(environment)
            .with_streams(
                car_platform::spawn::Stream::Null,
                car_platform::spawn::Stream::Piped,
                car_platform::spawn::Stream::Piped,
            );
        car_platform::spawn::SystemStarter
            .start_listed(&spawn)
            .map(|child| Box::new(SystemChecking(Some(child))) as Box<dyn Checking>)
            .map_err(|_| None)
    }
}

/// `run_check(script, home, seconds, said)`: the check run as the Dashboard runs it; None, with why on `said`, where
/// Windows PowerShell or the script is not there, it could not be started, or it has not finished - then it is left to
/// finish on its own, never killed.
pub fn run_check(
    script: &Path,
    home: &str,
    seconds: f64,
    said: &mut Vec<&'static str>,
) -> Answered {
    // The system's hands raise nothing.
    run_check_with(&SystemHands, script, home, seconds, said).unwrap_or(None)
}

/// [`run_check`] over the hands given (test seam, seat proxy5g); a raise of a hand other than the start's OSError and
/// the wait's TimeoutExpired goes out, as the reference's does.
pub fn run_check_with(
    hands: &dyn CheckHands,
    script: &Path,
    home: &str,
    seconds: f64,
    said: &mut Vec<&'static str>,
) -> Result<Answered, Raised> {
    let powershell = hands.executable()?;
    if !script.is_file() {
        said.push(MISSING);
        return Ok(None);
    }
    let Some(powershell) = powershell else {
        said.push(NOT_STARTED);
        return Ok(None);
    };
    let mut environment: Vec<(OsString, OsString)> = hands
        .environment()?
        .into_iter()
        .filter(|(name, _)| {
            let name = name.to_string_lossy().to_uppercase();
            name != HOME_VARIABLE && !INSTALL_VARIABLES.contains(&name.as_str())
        })
        .collect();
    environment.push((HOME_VARIABLE.into(), home.into()));
    let switches = car_platform::pwsh::Switches {
        no_logo: false,
        non_interactive: true,
    };
    let script = script.to_string_lossy();
    let argv = car_platform::pwsh::argv(
        &powershell,
        switches,
        car_platform::pwsh::Run::File(&script, &["-CheckOnly"]),
    );
    let mut process = match hands.start(&argv, environment) {
        Ok(process) => process,
        Err(None) => {
            said.push(NOT_STARTED);
            return Ok(None);
        }
        Err(Some(raised)) => return Err(raised),
    };
    match process.communicate(seconds) {
        Ok((code, printed)) => Ok(Some((code, String::from_utf8_lossy(&printed).into_owned()))),
        Err(None) => {
            process.leave();
            said.push(RUNNING);
            Ok(None)
        }
        Err(Some(raised)) => Err(raised),
    }
}

// ---------------------------------------------------------------------------------------------- the seams
/// `run(script, home)`: a check, as `run_check` answers; the stand-in a test hands. `None` uses `run_check` itself.
pub type Run = Box<dyn Fn(&Path, &str) -> Result<Answered, Raised> + Send + Sync>;
/// `managed()`: whether an administrator's DisableUpdateCheck is set (`False` lets a check start).
pub type Managed = Box<dyn Fn() -> Result<Value, Raised> + Send + Sync>;
/// How the check's thread is started.
pub type Start = Box<dyn Fn(Box<dyn FnOnce() + Send>) -> Result<(), Raised> + Send + Sync>;
/// The version installed here (`config.version`), or None.
pub type Installed = Box<dyn Fn() -> Result<Value, Raised> + Send + Sync>;
/// One line in the watcher's log.
pub type Log = Box<dyn Fn(&str) -> Result<(), Raised> + Send + Sync>;
/// The whole check as `_check` makes it, `said` given (test seam, seat proxy5g): the advanced proxy asks the test's
/// `_run`, else the module's `run_check` as the test has it (patched, or car-adv's over the test's hands).
pub type CheckWith =
    Box<dyn Fn(&Path, &str, &mut Vec<&'static str>) -> Result<Answered, Raised> + Send + Sync>;

/// The product's administrator switch: core's managed policy, as an installed copy reads it.
pub fn managed_policy() -> Result<Value, Raised> {
    let registry = car_platform::registry::WinRegistry::current_user();
    let managed = car_policy::settings::managed::parse(&Value::Array(
        car_platform::registry_reads::policy_places(&registry),
    ));
    Ok(Value::Bool(managed.disable_update_check))
}

/// The product's start: a daemon thread.
pub fn thread_start(target: Box<dyn FnOnce() + Send>) -> Result<(), Raised> {
    car_machine::stack::try_spawn_deep("car-update-check", target)
        .map(|_| ())
        .map_err(|_| Raised::new("RuntimeError"))
}

// ---------------------------------------------------------------------------------------------- the code
#[derive(Default)]
struct Held {
    offered: Option<(String, bool)>,
    offered_at: Option<i64>,
    found: Option<(String, bool)>,
    said: Option<&'static str>,
    line: Option<String>,
    running: bool,
}

struct Inner {
    paths: Paths,
    bound: Mutex<Option<Bound>>,
    run: Option<Run>,
    check_with: Option<CheckWith>,
    managed: Managed,
    start: Start,
    installed: Installed,
    log: Log,
    held: Mutex<Held>,
    looked: Mutex<Option<f64>>,
    loaded: Mutex<bool>,
}

/// `IdleUpdateCheck(paths, run=..., managed=..., start=..., installed=..., log=...)`.
#[derive(Clone)]
pub struct IdleUpdateCheck {
    inner: Arc<Inner>,
}

type Answer<T> = Result<T, Raised>;

impl IdleUpdateCheck {
    pub fn new(
        paths: Paths,
        run: Option<Run>,
        managed: Managed,
        start: Start,
        installed: Installed,
        log: Log,
    ) -> IdleUpdateCheck {
        IdleUpdateCheck {
            inner: Arc::new(Inner {
                paths,
                bound: Mutex::new(None),
                run,
                check_with: None,
                managed,
                start,
                installed,
                log,
                held: Mutex::new(Held::default()),
                looked: Mutex::new(None),
                loaded: Mutex::new(false),
            }),
        }
    }

    /// The code with the whole check handed (test seam, seat proxy5g): `check_with` is asked where `run` would be.
    pub fn with_check(
        paths: Paths,
        check_with: CheckWith,
        managed: Managed,
        start: Start,
        installed: Installed,
        log: Log,
    ) -> IdleUpdateCheck {
        let mut made = IdleUpdateCheck::new(paths, None, managed, start, installed, log);
        if let Some(inner) = Arc::get_mut(&mut made.inner) {
            inner.check_with = Some(check_with);
        }
        made
    }

    /// `bind(scoped)` with a harness's own state.
    pub fn bind_to(&self, bound: Bound) {
        *lock(&self.inner.bound) = Some(bound);
    }

    fn bound(&self) -> Answer<Bound> {
        lock(&self.inner.bound)
            .clone()
            .ok_or_else(|| Raised::new("AttributeError"))
    }

    /// `_line`: the log line of a check that ended, not yet written (test seam, seat proxy5g).
    pub fn line(&self) -> Option<String> {
        lock(&self.inner.held).line.clone()
    }

    /// P8: settle what a check came to, then - looked at every LOOK_EVERY - an errand where a check is due.
    pub fn ticked(&self, view: &dyn View) -> Spoke {
        let Ok(bound) = self.bound() else {
            return Ok(Said::Defer);
        };
        // `try: self._settle() except Exception: pass` - a panic too (D15).
        let _ = catch(|| self.settle(&bound));
        // `try: ... except Exception: return DEFER`.
        catch(|| {
            let Ok(now) = bound.now() else {
                return Ok(Said::Defer);
            };
            let looked = *lock(&self.inner.looked);
            if let Some(looked) = looked
                && 0.0 <= now - looked
                && now - looked < LOOK_EVERY
            {
                return Ok(Said::Defer);
            }
            *lock(&self.inner.looked) = Some(now);
            match self.due(&bound, view, now) {
                Ok(true) => Ok(Said::Errand(Box::new(CheckErrand(self.clone(), now)))),
                _ => Ok(Said::Defer),
            }
        })
        .unwrap_or(Ok(Said::Defer))
    }

    /// `_due(view, now)`.
    fn due(&self, bound: &Bound, view: &dyn View, now: f64) -> Answer<bool> {
        if lock(&self.inner.held).running {
            return Ok(false);
        }
        let last = bound.read(|scoped| scoped.stamped(&word(OptionKey::LastCheck.as_str())))?;
        if let Value::Int(last) = &last
            && let Some(last) = last.as_i64()
            // One ahead of the clock (it was set back) by less than a week holds its week, by more nothing (PROM-8).
            && (now - last as f64).abs() < WEEK as f64
        {
            return Ok(false);
        }
        if busy(view) {
            return Ok(false);
        }
        if (self.inner.managed)()? != Value::Bool(false) {
            return Ok(false);
        }
        Ok(script_of(&self.inner.paths).is_file())
    }

    /// The errand: the time of this check kept first, then the check started on a thread of its own.
    pub fn start(&self, now: f64) -> Answer<()> {
        let bound = self.bound()?;
        let whole = super::anchor::whole(now).map_err(Raised::new)?;
        let kept = bound.read(|scoped| {
            scoped.stamp(
                &word(OptionKey::LastCheck.as_str()),
                &Value::Int(whole.into()),
            )
        })?;
        if !kept {
            return Ok(());
        }
        {
            let mut held = lock(&self.inner.held);
            if held.running {
                return Ok(());
            }
            held.running = true;
        }
        let checking = self.clone();
        // `except Exception: running = False` - a start that panicked too (D15).
        let started = catch(|| (self.inner.start)(Box::new(move || checking.check())));
        if !matches!(started, Ok(Ok(()))) {
            lock(&self.inner.held).running = false;
        }
        Ok(())
    }

    /// `_check()`: the check, on its own thread - what it offers, kept at once, and its word for the next tick.
    pub fn check(&self) {
        let paths = &self.inner.paths;
        // The reference's `try` spans the check and what is read of it; a panic there is its `except Exception` arm
        // (D15), so `running` is cleared below whatever happened.
        let ended = catch(|| {
            let mut why: Vec<&'static str> = Vec::new();
            let answered = match (&self.inner.check_with, &self.inner.run) {
                (Some(check), _) => check(&script_of(paths), &paths.home, &mut why),
                (None, None) => Ok(run_check(
                    &script_of(paths),
                    &paths.home,
                    CHECK_SECONDS,
                    &mut why,
                )),
                (None, Some(run)) => run(&script_of(paths), &paths.home),
            };
            answered.map(|answered| {
                let found = answered
                    .as_ref()
                    .and_then(|(code, printed)| offer(code, printed));
                let word_said = if answered.is_none() {
                    "unanswered"
                } else if found.is_some() {
                    "offered"
                } else {
                    "checked"
                };
                let line = said(&answered, why.first().copied());
                (found, word_said, line)
            })
        });
        let (found, word_said, line) = match ended {
            Ok(Ok(ended)) => ended,
            Ok(Err(_)) | Err(_) => (
                None,
                "unanswered",
                format!("{LOG_PREFIX}could not check: {}", english("failed")),
            ),
        };
        let mut held = lock(&self.inner.held);
        if found.is_some() {
            held.offered = found.clone();
        }
        held.found = found;
        held.said = Some(word_said);
        held.line = Some(line);
        held.running = false;
    }

    /// `_settle()`: a check that ended counted and what it found kept; the kept offer read once; dropped where the
    /// version installed reached it or it was found before the capability last stood on.
    fn settle(&self, bound: &Bound) -> Answer<()> {
        let (said_word, found, line) = {
            let mut held = lock(&self.inner.held);
            (held.said.take(), held.found.take(), held.line.take())
        };
        // Each `except Exception: pass`, a panic too (D15).
        if let Some(line) = line {
            let _ = catch(|| (self.inner.log)(&line));
        }
        if let Some(said_word) = said_word {
            let _ = catch(|| bound.with(|scoped| scoped.count(&word(said_word))));
        }
        if said_word == Some("offered") {
            if let Some(found) = found {
                let now = bound.now()?;
                self.keep(
                    bound,
                    found,
                    super::anchor::whole(now).map_err(Raised::new)?,
                )?;
            }
        } else if said_word == Some("checked") {
            self.drop_offer(bound)?;
        }
        let first = {
            let mut loaded = lock(&self.inner.loaded);
            let first = !*loaded;
            *loaded = true;
            first
        };
        if first {
            let kept = decode(
                &bound.read(|scoped| scoped.stamped(&word(OptionKey::OfferedVersion.as_str())))?,
            );
            let at = bound.read(|scoped| scoped.stamped(&word(OptionKey::OfferedAt.as_str())))?;
            if let (Some(kept), Value::Int(at)) = (kept, &at)
                && let Some(at) = at.as_i64()
            {
                let mut held = lock(&self.inner.held);
                held.offered = Some(kept);
                held.offered_at = Some(at);
            }
        }
        let (offered, at) = {
            let held = lock(&self.inner.held);
            (held.offered.clone(), held.offered_at)
        };
        let Some(offered) = offered else {
            return Ok(());
        };
        let installed = encode(&(self.inner.installed)()?);
        let reached =
            installed.is_some_and(|installed| installed >= encode(&word(&offered.0)).unwrap_or(0));
        let since = bound.read(|scoped| scoped.since())?;
        let put_away = match (crate::control::meter::number(&since), at) {
            (Some(since), Some(at)) => (at as f64) < since,
            _ => false,
        };
        if reached || put_away {
            self.drop_offer(bound)?;
        }
        Ok(())
    }

    fn keep(&self, bound: &Bound, found: (String, bool), now: i64) -> Answer<()> {
        let code = encode(&word(&found.0));
        {
            let mut held = lock(&self.inner.held);
            held.offered = Some(found);
            held.offered_at = Some(now);
        }
        if let Some(code) = code {
            bound.read(|scoped| {
                scoped.stamp(
                    &word(OptionKey::OfferedVersion.as_str()),
                    &Value::Int(code.into()),
                )
            })?;
            bound.read(|scoped| {
                scoped.stamp(
                    &word(OptionKey::OfferedAt.as_str()),
                    &Value::Int(now.into()),
                )
            })?;
        }
        Ok(())
    }

    fn drop_offer(&self, bound: &Bound) -> Answer<()> {
        {
            let mut held = lock(&self.inner.held);
            held.offered = None;
            held.offered_at = None;
        }
        for key in [OptionKey::OfferedVersion, OptionKey::OfferedAt] {
            bound.read(|scoped| scoped.unstamp(&word(key.as_str())))?;
        }
        Ok(())
    }

    /// `offered()`: (version, prerelease) offered and not put away, or None.
    pub fn offered(&self) -> Option<(String, bool)> {
        lock(&self.inner.held).offered.clone()
    }
}

/// `_busy(view)`: whether core holds a recovery that is waiting, being sent or watched - or its records cannot be read.
fn busy(view: &dyn View) -> bool {
    let wanted: Vec<&str> = WAITING
        .iter()
        .chain(CLAIMED)
        .chain(IN_FLIGHT)
        .chain(OBSERVING)
        .copied()
        .collect();
    // `except Exception: return True` - a panic too (D15).
    match catch(|| view.records_in(&wanted)) {
        Ok(Ok(rows)) => !rows.is_empty(),
        _ => true,
    }
}

struct CheckErrand(IdleUpdateCheck, f64);

impl Errand for CheckErrand {
    fn run(&self, _view: &dyn View, _guards: &mut Guards<'_>) -> Result<Value, HookFailed> {
        self.0
            .start(self.1)
            .map(|()| Value::Null)
            .map_err(crate::capabilities::errand_failed)
    }
}

impl Code for IdleUpdateCheck {
    /// The surfaces (S7.3a) read the code's own view through this downcast.
    fn as_any(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn bind(&mut self, binding: Binding) -> Option<Result<(), Raised>> {
        self.bind_to(Bound::of(binding));
        Some(Ok(()))
    }

    fn tick(&mut self, view: &dyn View) -> Spoke {
        self.ticked(view)
    }
}

/// `make(paths)`: the real check, core's policy, a daemon thread, the version and the log the entry points hand
/// (S6.1/S7.3d: `config.version()` and core's logbook; until then none and nothing written).
pub fn make(paths: &Paths) -> Option<Box<dyn Code>> {
    Some(Box::new(IdleUpdateCheck::new(
        paths.clone(),
        None,
        Box::new(managed_policy),
        Box::new(thread_start),
        Box::new(|| Ok(Value::Null)),
        Box::new(|_line: &str| Ok(())),
    )))
}
