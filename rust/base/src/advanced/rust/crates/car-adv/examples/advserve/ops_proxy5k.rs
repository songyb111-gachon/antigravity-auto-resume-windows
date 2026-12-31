//! advserve's calls of seat proxy5k (proxy completion part 5, test_advanced_fleet): call `p5k`, `method` what is
//! asked, `session` the runtime it is of (or the test's own asker for a function a test calls by name), `replaced` the
//! names of engine.fleet's functions the test has replaced (`patch.object(fleet, "_read_one", ...)`).
//!
//! **fleet_view's world** ([`fleet_world`]): car-adv's `FleetView` whose every hand is asked of the test - its status
//! (`code._status(now)`, else the reference's `_status_now`), how a pass is run (`code._spawn(run)`, the test's
//! thread or `inline`), whether that pass still runs (its `is_alive()`), the clock an access is timed by
//! (`code._clock`), and the folders it guards (the home, `inuse.home` and `config.codex_home` as the test patched
//! them). Every file call of engine::fleet goes through an [`Asked`] folder (car-adv's test seam `fleet::with_folder`):
//! each `os.lstat`, `os.stat`, `os.path.realpath`, `os.scandir`, `open`, `tempfile.mkstemp`, `os.replace`,
//! `os.unlink` and `os.makedirs` is the test's process's own call, patched as the test patched it, so no file call of
//! advserve reaches a folder (a share a test names reaches no network: its `os` stand-ins answer).
//!
//! **A pass on a thread of the test's own.** The reference runs a pass on the thread its spawn hands it to - inline, in
//! the tick (`inline`), or a thread of its own (`fleet._thread`), whose blocked `os.scandir` must hold that thread and
//! never the watcher's tick. Inline, the pass is run here, on the pipe's thread (`job.run`), asking on the pipe. On a
//! thread of the test's, the pass runs on a thread of advserve's (`job.start`) whose every question goes through a
//! side channel - two named pipes of the test's process (`side.open`), never the pipe of stdin and stdout - to that
//! very thread of the test's, which answers it there (advproxy proxy5k_side.py). The Dashboard's save looks at the
//! folder the same way, on an access of its own (car-adv's test seam `control::fleet::with_access`): a thread of the
//! test's named `car-fleet-access` answers it, as the reference's `bounded` names its thread.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use car_adv::capabilities::{Code, Raised};
use car_adv::engine::fleet::{self, Access, Folder, Stat, Temporary, Worker, Wrote};
use car_adv_control::control::fleet as card;
use car_config::Paths;
use car_machine::json::{Map, Str, Value, from_str, to_string};

use crate::proxied::int;
use crate::wire::{self, field, text, word};
use crate::{Fault, Kind, float, list, session};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

fn lock<T>(held: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

fn number(value: &Value) -> i64 {
    match value {
        Value::Int(whole) => whole.as_i64().unwrap_or(0),
        Value::Float(each) => *each as i64,
        _ => 0,
    }
}

fn words(value: &Value) -> Vec<String> {
    list(value)
        .iter()
        .filter_map(|each| word(each).map(str::to_owned))
        .collect()
}

// ------------------------------------------------------------------ asking

thread_local! {
    /// The job whose thread this is: its questions go through the side channel.
    static SIDE: Cell<Option<u64>> = const { Cell::new(None) };
    /// The class the test's side raised last on this thread (a forwarder raises it again, by class).
    static RAISED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Who the test's side of a question is: a runtime of the test's (its `world` seams see the runtime and the code) or
/// the test's own asker for a function it called by name; and which of engine.fleet's functions it has replaced.
#[derive(Clone)]
pub struct Asker {
    session: i64,
    replaced: Arc<Vec<String>>,
}

impl Asker {
    fn ask(&self, seam: &str, args: Vec<Value>) -> Result<Value, Raised> {
        if let Some(job) = SIDE.with(Cell::get) {
            return side_ask(job, self.session, seam, args);
        }
        wire::ask(
            "world",
            vec![
                ("session", int(self.session)),
                ("capability", text(fleet::CAPABILITY)),
                ("seam", text(seam)),
                ("args", Value::Array(args)),
            ],
        )
    }

    /// A seam's answer: `{"ok": value}`, or `{"raised": class, "os": bool}` (what the test's call raised, said by
    /// class: FileNotFoundError, another OSError, or anything else).
    fn call(&self, seam: &str, args: Vec<Value>) -> Result<Value, Access> {
        let found = match self.ask(seam, args) {
            Ok(found) => found,
            Err(raised) => return Err(note(&raised.class, false)),
        };
        if let Value::Object(map) = &found
            && let Some(value) = map.get("ok")
        {
            return Ok(value.clone());
        }
        let class = word(field(&found, "raised")).unwrap_or("Exception");
        Err(note(
            class,
            matches!(field(&found, "os"), Value::Bool(true)),
        ))
    }
}

fn note(class: &str, os: bool) -> Access {
    RAISED.with(|held| *held.borrow_mut() = Some(class.to_owned()));
    if class == "FileNotFoundError" {
        Access::NotFound
    } else if os {
        Access::Os
    } else {
        Access::Other
    }
}

/// What the test's side raised last on this thread, by class - else `default`.
fn raised_class(default: &str) -> Fault {
    let class = RAISED
        .with(|held| held.borrow_mut().take())
        .unwrap_or_else(|| default.to_owned());
    Fault::class(&class)
}

fn forget_raised() {
    RAISED.with(|held| *held.borrow_mut() = None);
}

/// The class an access error is raised by where the test's side said none.
fn access_fault(found: Access) -> Fault {
    raised_class(match found {
        Access::NotFound => "FileNotFoundError",
        Access::Os => "OSError",
        Access::Other => "Exception",
    })
}

// ------------------------------------------------------------------ the asked file calls

/// engine::fleet's file calls, each asked of the test (seam `p5k_fs`), and its replaced functions (`p5k_helper`).
pub struct Asked {
    asker: Asker,
}

fn latin(bytes: &[u8]) -> Value {
    text(
        &bytes
            .iter()
            .map(|byte| char::from(*byte))
            .collect::<String>(),
    )
}

fn bytes_of(value: &Value) -> Vec<u8> {
    match value {
        Value::Str(found) => found
            .as_str()
            .unwrap_or_default()
            .chars()
            .map(|each| u32::from(each).min(255) as u8)
            .collect(),
        _ => Vec::new(),
    }
}

fn whole<T: std::str::FromStr>(value: &Value) -> Option<T> {
    match value {
        Value::Str(found) => found.as_str()?.parse().ok(),
        Value::Int(found) => found.as_u64()?.to_string().parse().ok(),
        _ => None,
    }
}

fn stat_of(found: &Value) -> Stat {
    let small = |name: &str| whole::<u64>(field(found, name));
    Stat {
        mode: small("mode").unwrap_or(0) as u32,
        size: small("size"),
        attributes: small("attributes").unwrap_or(0) as u32,
        tag: small("tag").unwrap_or(0) as u32,
        identity: match (small("dev"), whole::<u128>(field(found, "ino"))) {
            (Some(dev), Some(ino)) => Some((dev, ino)),
            _ => None,
        },
    }
}

fn stat_value(found: &Stat) -> Value {
    let (dev, ino) = match found.identity {
        Some((dev, ino)) => (text(&dev.to_string()), text(&ino.to_string())),
        None => (Value::Null, Value::Null),
    };
    let mut map = Map::new();
    map.insert(Str::new("dev"), dev);
    map.insert(Str::new("ino"), ino);
    Value::Object(map)
}

impl Asked {
    fn fs(&self, op: &str, mut args: Vec<Value>) -> Result<Value, Access> {
        args.insert(0, text(op));
        self.asker.call("p5k_fs", args)
    }
}

impl Folder for Asked {
    fn lstat(&self, path: &str) -> Result<Stat, Access> {
        self.fs("lstat", vec![text(path)])
            .map(|found| stat_of(&found))
    }
    fn stat(&self, path: &str) -> Result<Stat, Access> {
        self.fs("stat", vec![text(path)])
            .map(|found| stat_of(&found))
    }
    fn islink(&self, path: &str) -> bool {
        self.fs("islink", vec![text(path)])
            .is_ok_and(|found| car_machine::pyval::truthy(&found))
    }
    fn isjunction(&self, path: &str) -> bool {
        self.fs("isjunction", vec![text(path)])
            .is_ok_and(|found| car_machine::pyval::truthy(&found))
    }
    fn realpath(&self, path: &str) -> Result<String, Access> {
        self.fs("realpath", vec![text(path)])
            .map(|found| word(&found).unwrap_or_default().to_owned())
    }
    fn scandir(&self, folder: &str, most: usize) -> Result<Vec<String>, Access> {
        self.fs("scandir", vec![text(folder), int(most as i64)])
            .map(|found| words(&found))
    }
    fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, Access> {
        self.fs("read", vec![text(path), int(limit as i64)])
            .map(|found| bytes_of(&found))
    }
    fn read_checked(
        &self,
        path: &str,
        limit: u64,
        before: &Stat,
    ) -> Result<Option<Vec<u8>>, Access> {
        let found = self.fs(
            "read_checked",
            vec![text(path), int(limit as i64), stat_value(before)],
        )?;
        Ok(matches!(field(&found, "same"), Value::Bool(true))
            .then(|| bytes_of(field(&found, "bytes"))))
    }
    fn temporary(
        &self,
        folder: &str,
        prefix: &str,
        suffix: &str,
        bytes: &[u8],
        sync: bool,
    ) -> Result<Temporary, Access> {
        let found = self.fs(
            "temporary",
            vec![
                text(folder),
                text(prefix),
                text(suffix),
                latin(bytes),
                Value::Bool(sync),
            ],
        )?;
        let path = word(field(&found, "path")).unwrap_or_default().to_owned();
        let written = match field(&found, "written") {
            Value::Null => Ok(()),
            raised => Err(note(
                word(field(raised, "raised")).unwrap_or("Exception"),
                matches!(field(raised, "os"), Value::Bool(true)),
            )),
        };
        Ok((path, written))
    }
    fn replace(&self, from: &str, to: &str) -> Result<(), Access> {
        self.fs("replace", vec![text(from), text(to)]).map(|_| ())
    }
    fn unlink(&self, path: &str) -> Result<(), Access> {
        self.fs("unlink", vec![text(path)]).map(|_| ())
    }
    fn makedirs(&self, path: &str) -> Result<(), Access> {
        self.fs("makedirs", vec![text(path)]).map(|_| ())
    }
    fn guarded(&self, _paths: &Paths) -> Vec<String> {
        self.asker
            .call("p5k_guarded", Vec::new())
            .map(|found| words(&found))
            .unwrap_or_default()
    }
    fn replaced(&self, name: &str, args: &[Value]) -> Option<Result<Value, Access>> {
        if !self.asker.replaced.iter().any(|each| each == name) {
            return None;
        }
        let mut asked = vec![text(name)];
        asked.extend(args.iter().cloned());
        Some(self.asker.call("p5k_helper", asked))
    }
}

fn asked(asker: &Asker) -> Arc<dyn Folder> {
    Arc::new(Asked {
        asker: asker.clone(),
    })
}

// ------------------------------------------------------------------ the side channel

/// The two named pipes of the test's process: questions out, answers in, each one JSON line.
struct Side {
    questions: Mutex<std::fs::File>,
    waiting: Mutex<HashMap<u64, mpsc::Sender<Value>>>,
    next: AtomicU64,
}

static CHANNEL: Mutex<Option<Arc<Side>>> = Mutex::new(None);

fn side_line(side: &Side, value: &Value) -> std::io::Result<()> {
    let line = to_string(value, &car_machine::json::Options::new())
        .map_err(|_| std::io::Error::other("not JSON"))?;
    let mut out = lock(&side.questions);
    out.write_all(line.as_bytes())?;
    out.write_all(b"\n")?;
    out.flush()
}

/// `side.open`: the test's two pipes, opened as their client; a thread of advserve's hands each answer to the job that
/// waits for it.
fn side_open(questions: &str, answers: &str) -> Result<Value, Fault> {
    let out = std::fs::OpenOptions::new()
        .write(true)
        .open(questions)
        .map_err(|_| Fault::new("OSError", "the side channel's questions"))?;
    let back = std::fs::OpenOptions::new()
        .read(true)
        .open(answers)
        .map_err(|_| Fault::new("OSError", "the side channel's answers"))?;
    let side = Arc::new(Side {
        questions: Mutex::new(out),
        waiting: Mutex::new(HashMap::new()),
        next: AtomicU64::new(1),
    });
    let reader = side.clone();
    std::thread::Builder::new()
        .name("advserve-side".into())
        .spawn(move || {
            for line in BufReader::new(back).lines() {
                let Ok(line) = line else {
                    break;
                };
                let Ok(found) = from_str(line.trim_end()) else {
                    continue;
                };
                let asked = number(field(&found, "n")) as u64;
                if let Some(waiting) = lock(&reader.waiting).remove(&asked) {
                    let _ = waiting.send(found);
                }
            }
            // the test's process is gone: every job that waits is answered with a raise
            for (_, waiting) in lock(&reader.waiting).drain() {
                let _ = waiting.send(Value::Null);
            }
        })
        .map_err(|_| Fault::class("RuntimeError"))?;
    *lock(&CHANNEL) = Some(side);
    Ok(Value::Null)
}

fn side_ask(job: u64, session: i64, seam: &str, args: Vec<Value>) -> Result<Value, Raised> {
    let Some(side) = lock(&CHANNEL).clone() else {
        return Err(Raised::new("RuntimeError"));
    };
    let asked = side.next.fetch_add(1, Ordering::SeqCst);
    let (send, receive) = mpsc::channel();
    lock(&side.waiting).insert(asked, send);
    let mut map = Map::new();
    map.insert(Str::new("job"), int(job as i64));
    map.insert(Str::new("n"), int(asked as i64));
    map.insert(Str::new("session"), int(session));
    map.insert(Str::new("seam"), text(seam));
    map.insert(Str::new("args"), Value::Array(args));
    if side_line(&side, &Value::Object(map)).is_err() {
        lock(&side.waiting).remove(&asked);
        return Err(Raised::new("RuntimeError"));
    }
    let found = receive.recv().map_err(|_| Raised::new("RuntimeError"))?;
    if let Value::Object(map) = &found {
        if let Some(answer) = map.get("answer") {
            return Ok(answer.clone());
        }
        if let Some(class) = map.get("raise") {
            return Err(Raised::new(word(class).unwrap_or("Exception")));
        }
    }
    Err(Raised::new("RuntimeError"))
}

/// The end of a job, said to the test's thread that answers it (it returns then), whatever the job came to.
struct Ended(u64);

impl Drop for Ended {
    fn drop(&mut self) {
        if let Some(side) = lock(&CHANNEL).clone() {
            let mut map = Map::new();
            map.insert(Str::new("job"), int(self.0 as i64));
            map.insert(Str::new("ended"), Value::Bool(true));
            let _ = side_line(&side, &Value::Object(map));
        }
    }
}

// ------------------------------------------------------------------ jobs: a pass, an access

type Run = Box<dyn FnOnce() + Send>;

struct Job {
    run: Run,
    session: i64,
}

static JOBS: Mutex<Option<HashMap<u64, Job>>> = Mutex::new(None);
static NEXT_JOB: AtomicU64 = AtomicU64::new(1);

fn keep_job(run: Run, session: i64) -> u64 {
    let job = NEXT_JOB.fetch_add(1, Ordering::SeqCst);
    lock(&JOBS)
        .get_or_insert_with(HashMap::new)
        .insert(job, Job { run, session });
    job
}

fn take_job(job: u64) -> Result<Job, Fault> {
    lock(&JOBS)
        .get_or_insert_with(HashMap::new)
        .remove(&job)
        .ok_or_else(|| Fault::new("RuntimeError", "no such job"))
}

/// `job`'s run on a thread of advserve's, its questions to the test's thread through the side channel.
fn run_beside(
    job: u64,
    run: Run,
    asker: Asker,
    name: &str,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let _ended = Ended(job);
            SIDE.with(|held| held.set(Some(job)));
            fleet::with_folder(asked(&asker), run);
        })
}

// ------------------------------------------------------------------ fleet_view's world

/// The views made here, by the runtime's session: a test's `code._give_up_late()`.
static VIEWS: Mutex<Option<HashMap<i64, fleet::FleetView>>> = Mutex::new(None);

fn answer(found: Result<Value, Access>) -> Result<Value, Raised> {
    found.map_err(|_| {
        Raised::new(
            &RAISED
                .with(|held| held.borrow_mut().take())
                .unwrap_or_else(|| "Exception".to_owned()),
        )
    })
}

/// fleet_view's code with every hand asked of the test's runtime `session` (worlds.rs `make`).
pub fn fleet_world(paths: &Paths, session: i64) -> Box<dyn Code> {
    let asker = Asker {
        session,
        replaced: Arc::new(Vec::new()),
    };
    let (of_status, of_spawn, of_clock, of_guarded) =
        (asker.clone(), asker.clone(), asker.clone(), asker);
    let status: fleet::Status =
        Box::new(move |now| answer(of_status.call("p5k_status", vec![Value::Float(now)])));
    let spawn: fleet::Spawn = Box::new(move |run| {
        let job = keep_job(run, of_spawn.session);
        let handle = answer(of_spawn.call("p5k_spawn", vec![int(job as i64)]))?;
        let alive = of_spawn.clone();
        Ok(Worker(Box::new(move || {
            alive
                .call("p5k_alive", vec![handle.clone()])
                .is_ok_and(|found| car_machine::pyval::truthy(&found))
        })))
    });
    let clock: fleet::Clock = Box::new(move || {
        of_clock
            .call("p5k_clock", Vec::new())
            .map_or(0.0, |found| float(&found))
    });
    let guarded: fleet::Guarded = Box::new(move |_paths: &Paths| {
        of_guarded
            .call("p5k_guarded", Vec::new())
            .map(|found| words(&found))
            .unwrap_or_default()
    });
    let view = fleet::FleetView::new(paths.clone(), status, spawn, clock, guarded);
    lock(&VIEWS)
        .get_or_insert_with(HashMap::new)
        .insert(session, view.clone());
    Box::new(view)
}

// ------------------------------------------------------------------ the calls

fn asker_of(line: &Value) -> Asker {
    let session = match field(line, "asker") {
        Value::Null => number(field(line, "session")),
        asker => number(asker),
    };
    Asker {
        session,
        replaced: Arc::new(words(field(line, "replaced"))),
    }
}

fn runtime_of(line: &Value) -> Result<Arc<car_adv::runtime::Shared>, Fault> {
    let session = session(line)?;
    match &session.kind {
        Kind::Runtime(shared) => Ok(shared.clone()),
        Kind::State(_) => Err(Fault::class("TypeError")),
    }
}

/// How the save's (or a test's) access starts: a thread of advserve's, answered by a thread of the test's named as the
/// reference's `bounded` names its own.
fn access_spawn(asker: &Asker) -> card::AccessSpawn {
    let asker = asker.clone();
    Rc::new(move |run: Run| {
        let job = NEXT_JOB.fetch_add(1, Ordering::SeqCst);
        asker
            .call("p5k_serve", vec![int(job as i64)])
            .map_err(|_| std::io::Error::other("no thread of the test's to answer the access"))?;
        run_beside(job, run, asker.clone(), "car-fleet-access")
    })
}

fn bound_of(line: &Value) -> Option<f64> {
    match field(line, "bound") {
        Value::Null => None,
        found => Some(float(found)),
    }
}

fn paths_at(home: &Value) -> Result<Paths, Fault> {
    let home = word(home).unwrap_or_default().to_owned();
    Paths::new(
        Some(&home),
        &home,
        &|_| None,
        car_config::Os::here(false, Arc::new(crate::Links)),
    )
    .map_err(Fault::class)
}

fn wrote(found: Wrote) -> Result<Value, Fault> {
    match found {
        Wrote::Word(said) => Ok(text(said)),
        Wrote::Access(found) => Err(access_fault(found)),
        Wrote::Refused(class) => Err(Fault::class(class)),
    }
}

fn peers(found: Result<(Vec<Value>, usize, usize), Access>) -> Result<Value, Fault> {
    let (kept, ignored, held) = found.map_err(access_fault)?;
    Ok(Value::Array(vec![
        Value::Array(kept),
        int(ignored as i64),
        int(held as i64),
    ]))
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    forget_raised();
    let asker = asker_of(line);
    let calls = asked(&asker);
    match method.as_str() {
        "side.open" => side_open(
            word(field(line, "questions")).unwrap_or_default(),
            word(field(line, "answers")).unwrap_or_default(),
        ),
        // a pass run inline, in the tick that began it: here, asking on the pipe
        "job.run" => {
            let job = take_job(number(field(line, "job")) as u64)?;
            let asker = Asker {
                session: job.session,
                replaced: asker.replaced.clone(),
            };
            fleet::with_folder(asked(&asker), job.run);
            Ok(Value::Null)
        }
        // a pass on a thread of the test's: run on one of advserve's, answered through the side channel
        "job.start" => {
            let number = number(field(line, "job")) as u64;
            let job = take_job(number)?;
            let asker = Asker {
                session: job.session,
                replaced: asker.replaced.clone(),
            };
            run_beside(number, job.run, asker, "car-fleet-pass")
                .map_err(|_| Fault::class("RuntimeError"))?;
            Ok(Value::Null)
        }
        "code.give_up_late" => {
            let view = lock(&VIEWS)
                .get_or_insert_with(HashMap::new)
                .get(&number(field(line, "session")))
                .cloned()
                .ok_or_else(|| Fault::new("AttributeError", "_give_up_late"))?;
            view.give_up_late_now()
                .map_err(|raised| Fault::class(&raised.class))?;
            Ok(Value::Null)
        }
        // control/fleet.py's two commands as a test calls them by name, the folder asked of the test
        "card.view" => {
            let shared = runtime_of(line)?;
            let now = match arg(&args, 0) {
                Value::Null => None,
                found => Some(float(&found)),
            };
            fleet::with_folder(calls, || {
                shared.enter(|runtime| card::view_at(runtime, now).map_err(Fault::from))
            })
        }
        "card.save" => {
            let shared = runtime_of(line)?;
            let spawn = access_spawn(&asker);
            fleet::with_folder(calls, || {
                card::with_access(bound_of(line), Some(spawn), || {
                    shared.enter(|runtime| {
                        card::save(runtime, &arg(&args, 0), &arg(&args, 1), &arg(&args, 2))
                            .map_err(Fault::from)
                    })
                })
            })
        }
        // engine/fleet.py's functions as a test calls them by name
        "fleet.bounded" => {
            let call = arg(&args, 0);
            let asked_call = asker.clone();
            // the class of what the call raised is taken on the access's own thread, where it was said
            let found = card::with_access(bound_of(line), Some(access_spawn(&asker)), || {
                card::bounded(
                    move || {
                        asked_call
                            .call("p5k_call", vec![call])
                            .map_err(|found| access_fault(found).class)
                    },
                    None,
                )
            });
            match found {
                Err(()) => Err(Fault::new(
                    "TimeoutError",
                    "the shared folder did not answer in time",
                )),
                Ok(Ok(value)) => Ok(value),
                Ok(Err(class)) => Err(Fault::class(&class)),
            }
        }
        other => fleet::with_folder(calls, || function(other, &args, &asker)),
    }
}

fn function(method: &str, args: &[Value], asker: &Asker) -> Result<Value, Fault> {
    let at = |index: usize| arg(args, index);
    let said = |index: usize| word(&at(index)).unwrap_or_default().to_owned();
    match method {
        "fleet.alias_valid" => Ok(Value::Bool(
            car_adv_control::control::fleet::peers::alias_valid(&at(0)),
        )),
        "fleet.clean" => {
            let stem = word(&at(1)).map(str::to_owned);
            fleet::clean(&at(0), stem.as_deref()).map_err(Fault::class)
        }
        "fleet.document" => fleet::document(&at(0), &at(1)).map_err(Fault::class),
        "fleet.shown" => Ok(car_adv_control::control::fleet::peers::shown(
            &at(0),
            float(&at(1)),
        )),
        "fleet.waiting_word" => {
            Ok(car_adv_control::control::fleet::peers::waiting_word(&at(0))
                .map_or(Value::Null, text))
        }
        "fleet.folder_problem" => {
            Ok(fleet::folder_problem_own(&at(0), &words(&at(1))).map_or(Value::Null, text))
        }
        "fleet._linked" => Ok(Value::Bool(fleet::linked_own(&said(0)))),
        "fleet._read_one" => match fleet::read_one_own(&said(0), &said(1)) {
            Ok(found) => Ok(found.unwrap_or(Value::Null)),
            Err(found) => Err(access_fault(found)),
        },
        "fleet.read_peers" => {
            let stepper = asker.clone();
            let has_step = matches!(at(2), Value::Bool(true));
            let mut step = move || {
                if has_step {
                    let _ = stepper.call("p5k_step", Vec::new());
                }
            };
            peers(fleet::read_peers_own(&said(0), &at(1), &mut step))
        }
        "fleet.write" => wrote(fleet::write_own(&said(0), &said(1), &at(2), &at(3))),
        "fleet.remove_old_name" => Ok(Value::Bool(fleet::remove_old_name(&said(0), &said(1)))),
        "fleet.seen_path" => Ok(text(
            &fleet::seen_path(&paths_at(&at(0))?).to_string_lossy(),
        )),
        "fleet.read_seen" => Ok(fleet::read_seen(&paths_at(&at(0))?).unwrap_or(Value::Null)),
        other => Err(Fault::new("AttributeError", other)),
    }
}
