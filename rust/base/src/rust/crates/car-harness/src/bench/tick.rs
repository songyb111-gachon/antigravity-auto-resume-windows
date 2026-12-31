//! `bench tick`: `Engine::tick` over the fixtures `tests/rustdiff/bench_reference.py fixtures` made (see `bench`).
//!
//! The engine is the product's: car-store's `Store` and car-codex's `LocalSource` on a COPY of the fixture, the NULL plug,
//! quiet hours read in UTC, at the clock the fixture names. Its backend is a stand-in with the answers of
//! `codexsim.SimBackend` for a loaded app and every conversation loaded; it counts what it is asked, and a send fails
//! the run (the fixture's records are waiting for a reset an hour away, so none is ever due).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use car_engine::{Backend, Engine, Given, LaunchGuard};
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::Py;
use car_policy::plug::Guarded;
use car_store::Store;
use car_watcher::join::codex::CodexSource;

use super::{Plan, Row, alloc, flag};
use crate::classify::Zone;
use crate::object;
use crate::policy::PlatformOs;

mod changing_world;
mod writers;
use writers::Writers;

/// How many ticks the allocation pass counts (the allocations of one tick are a steady number; a few are averaged).
const ALLOCATION_TICKS: usize = 5;

/// `codexsim.APP`: the app the stand-in backend finds.
fn app() -> Value {
    let server = object([
        ("pid", Value::from(20)),
        ("created", Value::from(200)),
        ("path", Value::from("codex")),
    ]);
    object([
        ("pid", Value::from(10)),
        ("created", Value::from(100)),
        ("path", Value::from("app")),
        ("server", server),
    ])
}

/// `SimBackend` for a loaded app and the fixture's conversations loaded; every question counted.
struct Quiet {
    calls: Arc<AtomicU64>,
    sends: Arc<AtomicU64>,
    threads: HashSet<String>,
}

impl Backend for Quiet {
    fn app_identity(&self) -> Py<Value> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Ok(app())
    }

    fn loaded(&self, thread_id: &str, app_identity: &Value) -> Py<Value> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if *app_identity == Value::Null || *app_identity != app() {
            return Ok(Value::from("unknown"));
        }
        Ok(Value::from(if self.threads.contains(thread_id) {
            "loaded"
        } else {
            "notLoaded"
        }))
    }

    fn usage(&self) -> Py<Value> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Ok(object([
            ("available", Value::Bool(true)),
            ("reset_at", Value::Null),
            ("limit_type", Value::from("exposed_windows")),
            ("reason", Value::from("ok")),
        ]))
    }

    fn send(&self, _thread_id: &str, _prompt: &Str, _guard: &dyn LaunchGuard) -> Py<Value> {
        self.sends.fetch_add(1, Ordering::Relaxed);
        Ok(object([
            ("outcome", Value::from("unknown")),
            ("error_code", Value::from("queue_timeout")),
        ]))
    }

    fn delete_queue(&self, _thread_id: &str, _queue_id: &str) -> Py<Value> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Ok(Value::Bool(false))
    }
}

/// A fixture folder's `fixture.json`: its clock and its conversations.
struct Fixture {
    records: u64,
    clock: f64,
    threads: HashSet<String>,
}

fn read_fixture(folder: &Path) -> Result<Fixture, String> {
    let path = folder.join("fixture.json");
    let text =
        std::fs::read_to_string(&path).map_err(|why| format!("{}: {why}", path.display()))?;
    let found: serde_json::Value =
        serde_json::from_str(&text).map_err(|why| format!("{}: {why}", path.display()))?;
    let fixture = Fixture {
        records: found["records"].as_u64().ok_or("fixture.json: records")?,
        clock: found["clock"].as_f64().ok_or("fixture.json: clock")?,
        threads: found["threads"]
            .as_array()
            .ok_or("fixture.json: threads")?
            .iter()
            .map(|each| each.as_str().map(str::to_owned))
            .collect::<Option<HashSet<_>>>()
            .ok_or("fixture.json: non-text thread ID")?,
    };
    if fixture.threads.len() as u64 != fixture.records {
        return Err("fixture.json: expected distinct thread IDs for every record".into());
    }
    Ok(fixture)
}

/// A folder and everything under it, copied.
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if car_platform::links::reparse_tag(from).is_some() {
        return Err(std::io::Error::other("fixture root is a reparse point"));
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if car_platform::links::reparse_tag(&entry.path()).is_some() {
            return Err(std::io::Error::other("fixture contains a reparse point"));
        }
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Where a run's copy goes: its own folder under the temp folder, removed at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new(records: u64) -> Scratch {
        Scratch(
            std::env::temp_dir().join(format!("car-bench-tick-{}-{records}", std::process::id())),
        )
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Verify that the scratch state holds exactly one waiting recovery per fixture conversation.
fn check_waiting(store: &Store, fixture: &Fixture) -> Result<(), String> {
    let words = car_machine::vocab_gen::domain_states::WAITING;
    let rows = store
        .all_records()
        .map_err(|error| error.message().to_owned())?;
    let mut threads = HashSet::new();
    for row in &rows {
        let Some(Value::Str(thread)) = row.get("thread_id") else {
            return Err("fixture record has no thread ID".into());
        };
        if !matches!(row.get("state"), Some(Value::Str(state))
                if state.as_str().is_some_and(|word| words.contains(&word)))
            || !threads.insert(
                thread
                    .as_str()
                    .ok_or("fixture thread ID is not UTF-8")?
                    .to_owned(),
            )
        {
            return Err("fixture records must be distinct and waiting".into());
        }
    }
    if threads != fixture.threads {
        return Err("fixture waiting count or conversation set differs".into());
    }
    Ok(())
}

/// Rebase on the final scratch copy, verifying the copied file even for the stale-path control.
fn rebase_rollouts(root: &Path, fixture: &Fixture, stale: bool) -> Result<(), String> {
    let home = root.join("codex-home");
    let sessions = home.join("sessions");
    let confined = sessions.canonicalize().map_err(|e| e.to_string())?;
    let database = home.join("state_5.sqlite");
    if !database.is_file() {
        return Err("fixture state_5.sqlite is missing".into());
    }
    let connection = car_store::session::connect(&database).map_err(|e| e.to_string())?;
    let mut statement = connection
        .prepare("SELECT id,rollout_path FROM threads")
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(statement);
    let threads: HashSet<String> = rows.iter().map(|(id, _)| id.clone()).collect();
    if threads != fixture.threads || rows.len() != threads.len() {
        return Err("fixture Codex thread set differs".into());
    }
    for (id, old) in rows {
        let old = Path::new(&old);
        let ancestor = old
            .ancestors()
            .find(|p| p.file_name().is_some_and(|n| n == "sessions"))
            .ok_or("fixture rollout has no sessions ancestor")?;
        if !old.is_absolute() {
            return Err("fixture rollout path must be absolute".into());
        }
        let relative = old.strip_prefix(ancestor).map_err(|e| e.to_string())?;
        let path = sessions.join(relative);
        let final_path = path.canonicalize().map_err(|e| e.to_string())?;
        if !final_path.starts_with(&confined) || !final_path.is_file() {
            return Err("fixture rollout escapes copied sessions".into());
        }
        let meta = car_codex::rollout::session_meta(&path.to_string_lossy())
            .map_err(|e| e.class().to_owned())?;
        if !meta.is_some_and(
            |m| matches!(m.get("id"), Some(Value::Str(s)) if s.as_str() == Some(id.as_str())),
        ) {
            return Err(format!("fixture session_meta mismatch for {id}"));
        }
        if !stale {
            connection
                .execute(
                    "UPDATE threads SET rollout_path=? WHERE id=?",
                    [path.to_string_lossy().as_ref(), &id],
                )
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn cpu_ns() -> Result<u64, String> {
    let [_, _, kernel, user] = car_platform::win::process_times(car_platform::win::CURRENT_PROCESS)
        .ok_or("cannot read own process CPU time")?;
    Ok((kernel + user) * 100)
}

/// An engine over a fixture copy, the store it reads, and the backend's two counters (questions, sends).
struct Ticking {
    engine: Engine,
    store: Rc<Store>,
    calls: Arc<AtomicU64>,
    sends: Arc<AtomicU64>,
    world: Option<Rc<changing_world::World>>,
}

/// The engine of a fixture copy at `root` (its `state/` and `codex-home/`), and the backend's counters.
fn engine_of(
    root: &Path,
    clock: f64,
    threads: HashSet<String>,
    stale: bool,
    action: Option<(&str, Writers)>,
) -> Result<Ticking, String> {
    let options = car_store::Options {
        migrate: false,
        check: true,
        clock: Box::new(move || clock),
        links: crate::links::for_store(),
    };
    let store = Rc::new(
        Store::open_with(&root.join("state"), options)
            .map_err(|error| format!("{}: {}", error.class(), error.message()))?,
    );
    let codex = root.join("codex-home");
    let source =
        car_codex::source::LocalSource::new(Arc::new(PlatformOs), &codex.to_string_lossy(), None)
            .map_err(|error| error.class().to_owned())?;
    for thread in &threads {
        let (path, _) = source
            .eligibility(thread, true, None, None, None)
            .map_err(|error| error.class().to_owned())?;
        if path.is_some() == stale {
            return Err(format!(
                "fixture eligibility differs from requested world for {thread}"
            ));
        }
    }
    let (calls, sends) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let world = action
        .map(|(action, writers)| {
            changing_world::World::new(action, root, store.clone(), clock, &threads, writers)
        })
        .transpose()?;
    let log_world = world.clone();
    let given = Given {
        dispatch_lock: None,
        clock: Box::new(move || clock),
        log: Some(Box::new(move |thread, event, _detail| {
            if let Some(world) = &log_world {
                world.log(thread, event);
            }
        })),
        options: Map::new(),
        notify: Some(Box::new(|_event, _payload| Ok(()))),
        language: None,
        home_lock: Some(Box::new(|| Ok(true))),
        engine_state: Some(Box::new(|| Ok(Value::from("verified")))),
        plug: Arc::new(Guarded::null()),
        connectivity: Some(Box::new(|| Ok(Value::Null))),
        home_key: String::new(),
        open_store: false,
        once_words: None,
        draw: Box::new(|| 0.0),
        local: Box::new(Zone::of(&Value::Array(vec![
            Value::from(0),
            Value::from(0),
            Value::from(0),
            Value::from(0),
        ]))),
        environ: Box::new(|_name| None),
        windows_languages: Box::new(Vec::new),
        os: Arc::new(PlatformOs),
    };
    let source: Box<dyn car_engine::Source> = match &world {
        Some(world) => Box::new(changing_world::ChangingSource(
            CodexSource(source),
            world.clone(),
        )),
        None => Box::new(CodexSource(source)),
    };
    let engine = Engine::new(
        Box::new(car_watcher::join::store::EngineStore(store.clone(), None)),
        source,
        Box::new(Quiet {
            calls: calls.clone(),
            sends: sends.clone(),
            threads,
        }),
        given,
    );
    Ok(Ticking {
        engine,
        store,
        calls,
        sends,
        world,
    })
}

/// One fixture's row: its ticks timed, then a few counted.
pub fn tick_row(fixture: &Path, plan: &Plan, stale: bool, wal: bool) -> Result<Row, String> {
    let found = read_fixture(fixture)?;
    let scratch = Scratch::new(found.records);
    let _ = std::fs::remove_dir_all(&scratch.0);
    copy_tree(fixture, &scratch.0)
        .map_err(|why| format!("copying {}: {why}", fixture.display()))?;
    rebase_rollouts(&scratch.0, &found, stale)?;
    let _writers = Writers::open(&scratch.0, wal)?;
    let Ticking {
        mut engine,
        store,
        calls,
        sends,
        ..
    } = engine_of(&scratch.0, found.clock, found.threads.clone(), stale, None)?;
    check_waiting(&store, &found)?;
    let budget = Duration::from_secs_f64(plan.budget_seconds);
    let tick = |engine: &mut Engine| -> Result<(), String> {
        engine
            .tick()
            .map_err(|class| format!("a tick raised {class}"))?;
        if sends.load(Ordering::Relaxed) != 0 || calls.load(Ordering::Relaxed) != 0 {
            return Err("waiting fixture made a backend question or send".into());
        }
        Ok(())
    };

    let began = Instant::now();
    for _ in 0..plan.warmup {
        tick(&mut engine)?;
        if began.elapsed() > budget {
            break;
        }
    }
    let mut taken: Vec<u64> = Vec::new();
    let mut cpu_samples = Vec::new();
    let began = Instant::now();
    for _ in 0..plan.samples {
        let cpu = cpu_ns()?;
        let started = Instant::now();
        tick(&mut engine)?;
        taken.push(started.elapsed().as_nanos() as u64);
        cpu_samples.push(cpu_ns()?.saturating_sub(cpu));
        // A tick of a big fixture takes long: the budget ends the run once three samples are in.
        if taken.len() >= 3 && began.elapsed() > budget {
            break;
        }
    }
    check_waiting(&store, &found)?;
    println!(
        "CPU {} {} {:?}",
        if stale {
            "stale-path-control"
        } else {
            "corrected"
        },
        found.records,
        cpu_samples
    );
    let per_tick = calls.load(Ordering::Relaxed) as f64 / taken.len().max(1) as f64;
    // The allocation pass: counting on, a few ticks, never inside the timed ones.
    let counted = ALLOCATION_TICKS.min(plan.samples.max(1));
    alloc::start();
    let mut ticked = Ok(());
    for _ in 0..counted {
        ticked = tick(&mut engine);
        if ticked.is_err() {
            break;
        }
    }
    let counts = alloc::stop();
    ticked?;
    check_waiting(&store, &found)?;
    let mut row = Row::of(
        if stale {
            "tick-stale-path-control"
        } else {
            "tick"
        },
        Some(found.records),
        &taken,
    );
    row.allocs = Some(counts.allocations as f64 / counted as f64);
    row.alloc_bytes = Some(counts.bytes as f64 / counted as f64);
    row.backend_calls = Some(per_tick);
    row.waiting = Some(found.records);
    drop(engine);
    Ok(row)
}

/// The same fixture and product engine, with one change between two projection calls of one tick.
fn world_row(fixture: &Path, action: &str, wal: bool) -> Result<(), String> {
    let found = read_fixture(fixture)?;
    let scratch = Scratch::new(found.records);
    copy_tree(fixture, &scratch.0).map_err(|e| e.to_string())?;
    rebase_rollouts(&scratch.0, &found, false)?;
    let mut ticking = engine_of(
        &scratch.0,
        found.clock,
        found.threads.clone(),
        false,
        Some((action, Writers::open(&scratch.0, wal)?)),
    )?;
    check_waiting(&ticking.store, &found)?;
    ticking
        .engine
        .tick()
        .map_err(|e| format!("changing-world tick raised {e}"))?;
    let result = ticking
        .world
        .as_ref()
        .ok_or("changing world not installed")?
        .finish(
            ticking.calls.load(Ordering::Relaxed),
            ticking.sends.load(Ordering::Relaxed),
        )?;
    println!(
        "WORLD {}",
        car_machine::json::to_string(&result, &car_machine::json::Options::wire())
            .map_err(|e| format!("{e:?}"))?
    );
    Ok(())
}

/// `bench tick --fixtures DIR [--records ...] [--wal]`: a row per size.
pub fn run(arguments: &[String]) -> Result<Vec<Row>, String> {
    let fixtures =
        PathBuf::from(flag(arguments, "--fixtures").ok_or("--fixtures DIR is required")?);
    let wal = arguments.iter().any(|s| s == "--wal");
    if let Some(action) = flag(arguments, "--changing-world") {
        world_row(&fixtures.join("records-2"), action, wal)?;
        return Ok(Vec::new());
    }
    let plan = Plan::read(arguments)?;
    if plan.samples == 0 {
        return Err("--samples must be positive".into());
    }
    let stale = arguments.iter().any(|s| s == "--stale-path-control");
    let sizes = flag(arguments, "--records").unwrap_or("10,100,1000");
    let mut rows = Vec::new();
    for size in sizes.split(',').filter(|each| !each.trim().is_empty()) {
        let size: u64 = size
            .trim()
            .parse()
            .map_err(|_| format!("--records wants numbers, not {size:?}"))?;
        let folder = fixtures.join(format!("records-{size}"));
        if read_fixture(&folder)?.records != size {
            return Err("fixture record count differs from requested size".into());
        }
        rows.push(tick_row(&folder, &plan, stale, wal)?);
    }
    Ok(rows)
}
