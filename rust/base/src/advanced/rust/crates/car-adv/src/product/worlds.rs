//! The capabilities' live worlds (seat S7.3d2): what each code's constructor defaults to in the reference where a
//! test hands nothing - the sessions over `inuse.backend(paths)`, the Codex home `inuse.home(paths)` read afresh, core's
//! pairing for the app, Windows' idle time and `codex:` handler, the Desktop's pipe and the package's catalogs.
//!
//! | here | the reference's default |
//! |---|---|
//! | [`run_world`] | `session=headless.live_session(paths)`, `follower=FOLLOWER`, `app_running=_app_running(paths)`, `Turns(inuse.home(paths))`, `fallback._unheld_now(paths)` |
//! | [`look_world`] | `Turns`/`Goals`/`LocalSource`/`Lineage` of `inuse.home(paths)`, `statement.CATALOGS` |
//! | [`goal_world`] | `Session(inuse.backend(paths), capability=...)`, `Goals(inuse.home(paths))`, `_m2b()` over `_view_of` and `compatdata.table_for`; the v0.6.27 beta's try (no reference): `app_holds`, the view's engine, `goaltries.json` |
//! | [`open_world`] | `opentarget`'s module functions: `powerdown.idle_seconds`, `opencodex.handler_registered`, `pairing.app_running_now`, `codex_link`, `app_holds` |
//! | [`steer_world`] | `ipc.steer_turn`, `latest_status`, `latest_started`, `holders`, `held_by_app`, `inuse.home` |
//! | [`capability_open`] | `Session(inuse.backend(paths), capability=CAPABILITY)` (codex_chat, marker_free_continuation, prompt_queue, goal_continuation) |
//! | [`turn_running`] | `promptqueue.turn_in_progress(paths, thread)` |
//! | [`narrowing`] | (no reference; v0.6.27 beta.2, seat nt-a) keep_going's and subagent_parent's narrowed routes: the view's engine, `compatdata.table_for`, [`local_proof`] |
//!
//! Every hand here reaches this PC; none is exercised by a test (the diffs hand each code its scripted world). The
//! tests prove only what each world makes of an answer it cannot get ([`tests`]: no home, no engine).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use car_config::Paths;
use car_machine::json::Value;

use crate::assessment::{M2bWord, m2b_word};
use crate::codex::headless::{AppLook, Opener};
use crate::codex::session::Channel;
use crate::codex::turns::{Turn, Turns};
use crate::engine::emptyreply::{LookWorld, Looks, Unreadable as LookUnreadable, Words};
use crate::engine::goal::{GoalSeen, GoalWorld};
use crate::engine::headless::{RunWorld, TurnsReader, Unreadable};
use crate::engine::markerfree::Open;
use crate::engine::opentarget::OpenWorld;
use crate::engine::promptqueue::TurnRunning;
use crate::engine::steer::SteerWorld;
use crate::seam::Edges;

fn os() -> crate::codex::turns::SharedOs {
    Arc::new(car_codex::system::PolicyOs)
}

/// `inuse.home(paths)`: the Codex home the watcher told, else `config.codex_home()`; Err where it raises.
pub fn codex_home(paths: &Paths) -> Result<String, &'static str> {
    let env = |name: &str| std::env::var(name).ok();
    crate::codex::inuse::home(
        Some(&paths.home),
        &env,
        &car_codex::system::Platform::new().config,
    )
}

/// `inuse.backend(paths)`.
fn backend(paths: &Paths) -> Option<car_codex::transport::Backend> {
    crate::engine::usage::system_backend(paths).ok()
}

fn thread_text(thread: &Value) -> Option<String> {
    match thread {
        Value::Str(text) => Some(car_machine::pytext::py_str(&Value::Str(text.clone()))),
        _ => None,
    }
}

/// `Session(inuse.backend(paths), capability=asked)`: a session of the asking capability's own methods, not entered
/// (the code enters it); none where the backend cannot be made.
pub fn capability_open(paths: &Paths) -> Open {
    let paths = paths.clone();
    let opener: Opener = Box::new(move |capability: &str| {
        let made = backend(&paths).ok_or(())?;
        crate::codex::session::Session::new(made, None, Some(capability), Vec::new())
            .map(|session| Box::new(session.for_recovery()) as Box<dyn Channel>)
            .map_err(|_| ())
    });
    Arc::new(Mutex::new(opener))
}

/// `headless.live_session(paths)`: HEADLESS_CONFIG and the retry settings in force.
pub fn headless_open(paths: &Paths) -> Arc<Mutex<Opener>> {
    let paths = paths.clone();
    Arc::new(Mutex::new(crate::codex::headless::live_session(Box::new(
        move || backend(&paths),
    ))))
}

/// `Turns(inuse.home(paths))`, read afresh at each look.
pub struct HomeTurns {
    pub paths: Paths,
}

impl HomeTurns {
    fn turns(&self) -> Option<Turns> {
        codex_home(&self.paths)
            .ok()
            .map(|home| Turns::new(&home, os()))
    }
}

impl TurnsReader for HomeTurns {
    fn latest(&self, thread_id: &Value) -> Result<Option<Turn>, Unreadable> {
        self.turns()
            .ok_or(Unreadable)?
            .latest(thread_id)
            .map_err(|_| Unreadable)
    }
    fn turn_code(&self, thread_id: &Value, turn_id: &Value) -> Result<Value, Unreadable> {
        self.turns()
            .ok_or(Unreadable)?
            .turn_code(thread_id, turn_id)
            .map_err(|_| Unreadable)
    }
}

/// `_app_running(paths)`: whether the Codex app has started, on one backend made at its first look and kept.
fn app_running(paths: &Paths) -> Arc<dyn Fn() -> AppLook + Send + Sync> {
    let made: Arc<Mutex<Option<car_codex::transport::Backend>>> = Arc::new(Mutex::new(None));
    let paths = paths.clone();
    Arc::new(move || -> AppLook {
        let (made, paths) = (Arc::clone(&made), paths.clone());
        Box::new(move || {
            let mut held = made.lock().unwrap_or_else(PoisonError::into_inner);
            if held.is_none() {
                *held = Some(backend(&paths).ok_or(())?);
            }
            let backend = held.as_mut().ok_or(())?;
            backend
                .app_identity()
                .map(|found| Value::Bool(found.is_some()))
                .map_err(|_| ())
        })
    })
}

/// `fallback._unheld_now(paths)`: the Codex app not running and nothing holding the thread, on a backend made for the
/// look.
fn unheld_now(paths: &Paths) -> crate::engine::headless::UnheldNow {
    let paths = paths.clone();
    Arc::new(move |thread: &Value| {
        let mut made = backend(&paths).ok_or(())?;
        if made.app_identity().map_err(|_| ())?.is_some() {
            return Ok(Value::Bool(false));
        }
        let thread = thread_text(thread).ok_or(())?;
        Ok(Value::Bool(made.holder(&thread).map_err(|_| ())? == "none"))
    })
}

/// compact_continue's, model_fallback's and headless_run's world.
pub fn run_world(paths: &Paths) -> RunWorld {
    RunWorld {
        open: headless_open(paths),
        app_running: app_running(paths),
        turns: Arc::new(HomeTurns {
            paths: paths.clone(),
        }),
        unheld_now: unheld_now(paths),
        ..RunWorld::bare()
    }
}

/// What the continuation family reads of `inuse.home(paths)`, read afresh at each look.
pub struct HomeLooks {
    pub paths: Paths,
}

impl HomeLooks {
    fn home(&self) -> Result<String, LookUnreadable> {
        codex_home(&self.paths).map_err(|_| LookUnreadable)
    }
}

impl Looks for HomeLooks {
    fn recent(&self, since: f64) -> Result<Vec<Value>, LookUnreadable> {
        let turns = Turns::new(&self.home()?, os());
        // `int(since)`: toward zero.
        let found = turns.recent(since as i64).map_err(|_| LookUnreadable)?;
        Ok(found
            .iter()
            .map(|each| Value::Str(each.as_str().into()))
            .collect())
    }
    fn latest(&self, thread_id: &Value) -> Result<Option<Turn>, LookUnreadable> {
        Turns::new(&self.home()?, os())
            .latest(thread_id)
            .map_err(|_| LookUnreadable)
    }
    fn between(
        &self,
        thread_id: &Value,
        after: &Value,
        before: &Value,
    ) -> Result<i64, LookUnreadable> {
        Turns::new(&self.home()?, os())
            .between(thread_id, after, before)
            .map_err(|_| LookUnreadable)
    }
    fn plan_statuses(&self, thread_id: &Value) -> Result<Option<Vec<String>>, LookUnreadable> {
        Turns::new(&self.home()?, os())
            .plan_statuses(thread_id)
            .map_err(|_| LookUnreadable)
    }
    fn goal(&self, thread_id: &Value) -> Result<Option<String>, LookUnreadable> {
        let goals =
            crate::codex::goals::Goals::new(&self.home()?, os()).map_err(|_| LookUnreadable)?;
        Ok(goals
            .read(thread_id)
            .map_err(|_| LookUnreadable)?
            .map(|goal| goal.status.as_str().to_owned()))
    }
    fn own(&self, thread_id: &Value, widened: bool) -> Result<bool, LookUnreadable> {
        let mut source = car_codex::source::LocalSource::new(
            Arc::new(car_codex::system::PolicyOs),
            &self.home()?,
            None,
        )
        .map_err(|_| LookUnreadable)?;
        source.widened = if widened {
            BTreeSet::from(["every_desktop".to_owned()])
        } else {
            BTreeSet::new()
        };
        let thread = thread_text(thread_id).ok_or(LookUnreadable)?;
        Ok(source
            .latest(&thread)
            .map_err(|_| LookUnreadable)?
            .is_some())
    }
    fn children(
        &self,
        parent: &Value,
    ) -> Result<Vec<crate::codex::lineage::Child>, LookUnreadable> {
        crate::codex::lineage::Lineage {
            home: self.home()?,
            os: os(),
        }
        .children(parent)
        .map_err(|_| LookUnreadable)
    }
}

/// `statement.CATALOGS.text(name, locale, **fields)` over the package's catalogs.
pub fn words(catalogs: Arc<crate::statement::Catalogs>) -> Words {
    Arc::new(
        move |name: &str, locale: Option<&str>, fields: &[(&str, String)]| {
            catalogs.text(name, locale, fields).ok().flatten()
        },
    )
}

/// The installation's local evidence (`config/advanced/localproof.json`, seat nu2's `engine::localproof`), ONE per
/// process and advanced folder (v0.6.27 beta.2, seat nt-a): a `LocalProof` reads its file once and writes it whole, so
/// two of them over one file would each overwrite what the other kept. Every capability that keeps local evidence takes
/// it from here.
pub fn local_proof(paths: &Paths) -> Arc<crate::engine::localproof::LocalProof> {
    // REVIEW-nt NTR-1: the one static is `LocalProof::shared`'s (through `narrowed::shared`; beta.2 integration), so
    // reset_credit and parallel_dispatch hold the very same store as keep_going and subagent_parent.
    crate::engine::narrowed::shared(paths)
}

/// keep_going's and subagent_parent's narrowed routes (v0.6.27 beta.2, seat nt-a; NARROW-TRY-DESIGN 2.4, 2.5): the Codex
/// the view names, this build's table with the advanced data in force laid over it (as `_m2b()` reads them; either
/// failing: nothing is widened), and the installation's [`local_proof`].
pub fn narrowing(
    paths: &Paths,
    edges: Arc<dyn Edges + Send + Sync>,
) -> crate::engine::narrowlook::Narrowing {
    let viewing = Arc::clone(&edges);
    crate::engine::narrowlook::Narrowing {
        proof: local_proof(paths),
        engine: Arc::new(move || viewing.default_view().ok().as_ref().and_then(engine_of)),
        table: Arc::new(move |engine: Option<&str>| edges.table_for(engine).ok()),
    }
}

/// empty_response's, keep_going's and subagent_parent's world.
pub fn look_world(paths: &Paths, catalogs: Arc<crate::statement::Catalogs>) -> LookWorld {
    LookWorld {
        looks: Arc::new(HomeLooks {
            paths: paths.clone(),
        }),
        words: words(catalogs),
    }
}

/// `GoalContinuation._goal(thread)`: `Goals(inuse.home(paths)).read(thread)`, every failure None.
fn goal_of(paths: &Paths, thread: &Value) -> Option<GoalSeen> {
    let home = codex_home(paths).ok()?;
    let goal = crate::codex::goals::Goals::new(&home, os())
        .ok()?
        .read(thread)
        .ok()??;
    Some(GoalSeen {
        goal_id: goal.goal_id,
        status: goal.status.as_str().to_owned(),
    })
}

/// `_m2b()`: M2b's verdict a pass on the very Codex the Compatibility Registry's view names, over this build's table
/// with the advanced data laid over it; any failure no.
pub fn m2b_of(edges: &dyn Edges) -> bool {
    m2b_from(edges.default_view().ok(), &|engine| {
        edges.table_for(engine).ok()
    })
}

/// [`m2b_of`] over the view read (None: it raised) and the table read for the view's engine (None: it raised).
pub fn m2b_from(
    view: Option<Value>,
    table_for: &dyn Fn(Option<&str>) -> Option<crate::measured::Table>,
) -> bool {
    let Some(view) = view else {
        return false;
    };
    let version = match &view {
        Value::Object(map) => match map.get("engine") {
            Some(Value::Object(engine)) => match engine.get("version") {
                Some(Value::Str(text)) => {
                    Some(car_machine::pytext::py_str(&Value::Str(text.clone())))
                }
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    let Some(table) = table_for(version.as_deref()) else {
        return false;
    };
    let entry = table
        .get(&crate::vocabulary::Measurement::M2b)
        .map(|(verdict, on)| (verdict.as_str(), on.as_str()));
    crate::engine::goal::m2b_passed(version.as_deref(), entry)
}

/// The Codex the view names (`view["engine"]["version"]` as `str` gives it), None where it names none.
fn engine_of(view: &Value) -> Option<String> {
    match view {
        Value::Object(map) => match map.get("engine") {
            Some(Value::Object(engine)) => match engine.get("version") {
                Some(Value::Str(text)) => {
                    Some(car_machine::pytext::py_str(&Value::Str(text.clone())))
                }
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// P5's word for M2b (v0.6.27 beta, seat GF2): `settled(M2B, ...)` for the Codex the view names, over this build's
/// table with the advanced data laid over it and what the automatic check found of it; any failure to read the view or
/// the table Unknown (no try), the automatic check unreadable as none found (as `Arming.checked` reads it).
pub fn m2b_word_of(edges: &dyn Edges) -> M2bWord {
    m2b_word_from(
        edges.default_view().ok(),
        &|engine| edges.table_for(engine).ok(),
        &|engine| edges.checked_for(engine).ok(),
    )
}

/// [`m2b_word_of`] over the view read, the table and the automatic check's results read for the view's engine (None:
/// it raised).
pub fn m2b_word_from(
    view: Option<Value>,
    table_for: &dyn Fn(Option<&str>) -> Option<crate::measured::Table>,
    checked_for: &dyn Fn(Option<&str>) -> Option<crate::autocheck::Results>,
) -> M2bWord {
    let Some(version) = view.as_ref().and_then(engine_of) else {
        return M2bWord::Unknown;
    };
    let Some(table) = table_for(Some(&version)) else {
        return M2bWord::Unknown;
    };
    let checked = checked_for(Some(&version)).unwrap_or_default();
    m2b_word(Some(&version), &table, &checked)
}

/// v0.6.27 beta.2 (seat nt-c): how `measurement` stands for the Codex the view names, over this build's table with the
/// advanced data laid over it (`crate::proof::standing`, Q-B's one helper), and that Codex. A view that cannot be read
/// names no Codex (a FAIL is then FailHere: narrow, as v0.6.26); a table that cannot be read is Unsettled (as
/// v0.6.26's `failed`, which reads an unavailable verdict as not failed).
pub fn standing_of(
    edges: &dyn Edges,
    measurement: crate::vocabulary::Measurement,
) -> (Option<String>, crate::proof::Standing) {
    let engine = edges.default_view().ok().as_ref().and_then(engine_of);
    let standing = match edges.table_for(engine.as_deref()) {
        Ok(table) => crate::proof::standing(measurement, engine.as_deref(), &table),
        Err(_) => crate::proof::Standing::Unsettled,
    };
    (engine, standing)
}

/// usage_analytics' local evidence (beta.2, seat nt-c): the process's one store, and MTOK's standing asked each pass.
pub fn analytics_proof(
    paths: &Paths,
    edges: Arc<dyn Edges + Send + Sync>,
) -> crate::engine::analytics::ProofSeam {
    crate::engine::analytics::ProofSeam {
        proof: crate::engine::localproof::LocalProof::shared(paths),
        standing: Arc::new(move || {
            standing_of(edges.as_ref(), crate::vocabulary::Measurement::Mtok)
        }),
    }
}

/// goal_continuation's world: v0.6.26's, and the Goal try's three seams (seat GF2) - whether the app holds the
/// conversation (`app_holds`, open_to_send's look), the Codex the view names, and `goaltries.json` in the advanced
/// folder.
pub fn goal_world(paths: &Paths, edges: Arc<dyn Edges + Send + Sync>) -> GoalWorld {
    let reading = paths.clone();
    let holding = paths.clone();
    let viewing = Arc::clone(&edges);
    GoalWorld {
        open: capability_open(paths),
        goal: Arc::new(move |thread: &Value| goal_of(&reading, thread)),
        m2b: Arc::new(move || m2b_word_of(edges.as_ref())),
        clock: Arc::new(crate::state::session::wall_clock),
        held: Arc::new(move |thread: &Value| app_holds(&holding, thread)),
        engine: Arc::new(move || viewing.default_view().ok().as_ref().and_then(engine_of)),
        tries: Some(Arc::new(crate::engine::goaltry::GoalTries::real(paths))),
    }
}

/// `opentarget.app_holds(paths, thread)`: True or False by core's loaded check with the app paired by its identity
/// (False where no app runs), None where that cannot be told.
fn app_holds(paths: &Paths, thread: &Value) -> Option<bool> {
    let mut made = backend(paths)?;
    let identity = made.app_identity().ok()?;
    let Some(identity) = identity.filter(car_machine::pyval::truthy) else {
        return Some(false);
    };
    let thread = thread_text(thread)?;
    match made.loaded(&thread, &identity).ok()? {
        "loaded" => Some(true),
        "notLoaded" => Some(false),
        _ => None,
    }
}

/// `codex_link.codex_thread_uri(thread)` handed to Windows: whether it was handed; Err where it raised.
fn open_link(thread: &Value) -> Result<bool, ()> {
    let Some(link) = car_surface::codex_link::codex_thread_uri(thread) else {
        return Ok(false);
    };
    let root = std::env::var("SystemRoot").ok();
    car_surface::codex_link::open_in_codex(
        &Value::Str(link.as_str().into()),
        root.as_deref(),
        &car_surface::seam::SystemLaunch,
    )
    .map_err(|_| ())
}

/// open_to_send's world.
pub fn open_world(paths: &Paths) -> OpenWorld {
    let holding = paths.clone();
    OpenWorld {
        idle_seconds: Arc::new(car_platform::powerdown::idle_seconds),
        handler_registered: Arc::new(|| crate::control::opencodex::handler_registered(None)),
        app_running: Arc::new(|| {
            car_codex::pairing::app_running_now(&car_codex::system::Platform::new())
        }),
        open_link: Arc::new(open_link),
        app_holds: Arc::new(move |thread: &Value| app_holds(&holding, thread)),
    }
}

/// `steer.holders(home, thread)`: how many hold the thread's writer lock open, or None.
fn holders(home: &str, thread: &Value) -> Option<i64> {
    let thread = thread_text(thread)?;
    let lock = Path::new(home)
        .join("thread-writer-locks")
        .join(format!("{thread}.lock"));
    let system = car_codex::system::Platform::new();
    car_codex::system::System::resource_users(&system, &[lock.to_string_lossy().into_owned()])
        .ok()
        .map(|users| users.len() as i64)
}

struct Given<'a>(&'a dyn Fn() -> bool);

impl crate::codex::ipc::Gate for Given<'_> {
    fn enter(&mut self) -> Result<Value, crate::codex::ipc::GateRaised> {
        Ok(Value::Bool((self.0)()))
    }
    fn exit(&mut self) -> Result<(), crate::codex::ipc::GateRaised> {
        Ok(())
    }
}

/// steer_send's world.
pub fn steer_world(paths: &Paths) -> SteerWorld {
    let [homing, statusing, starting, holding, app, checking] =
        std::array::from_fn(|_| paths.clone());
    let latest = |paths: &Paths, thread: &Value| -> Option<Turn> {
        let home = codex_home(paths).ok()?;
        Turns::new(&home, os()).latest(thread).ok()?
    };
    SteerWorld {
        steer: Arc::new(move |thread, words, target, guards| {
            let mut said = None;
            guards(&mut |permitted| {
                let check = || {
                    permitted
                        && latest(&checking, thread).is_some_and(|turn| {
                            crate::control::steer::same_turn(
                                target,
                                Some((&turn.turn_id, &turn.status)),
                            )
                        })
                };
                let mut gate = Given(&check);
                let mut ids = car_platform::ipc_pipe::uuid4;
                said = Some(crate::codex::ipc::steer_turn(
                    thread,
                    words,
                    &Value::Null,
                    None,
                    Some(&mut gate),
                    &mut ids,
                ));
                Value::Null
            })
            .map_err(|_| ())?;
            said.map(str::to_owned).ok_or(())
        }),
        home: Arc::new(move || codex_home(&homing).map(|_| ()).map_err(|_| ())),
        status: Arc::new(move |thread: &Value| latest(&statusing, thread).map(|turn| turn.status)),
        started: Arc::new(move |thread: &Value| {
            latest(&starting, thread)
                .map_or(Value::Null, |turn| turn.started_at.unwrap_or(Value::Null))
        }),
        holders: Arc::new(move |thread: &Value| {
            codex_home(&holding)
                .ok()
                .and_then(|home| holders(&home, thread))
        }),
        app_holds: Arc::new(move |thread: &Value| app_holds(&app, thread) == Some(true)),
    }
}

/// `promptqueue.turn_in_progress(paths, thread)`: True, False (final, or no turn), or None where it cannot be read.
pub fn turn_running(paths: &Paths) -> TurnRunning {
    let paths = paths.clone();
    Arc::new(move |thread: &Value| {
        let home = codex_home(&paths).ok()?;
        let latest = Turns::new(&home, os()).latest(thread).ok()?;
        Some(latest.is_some_and(|turn| turn.status == "inProgress"))
    })
}

// ------------------------------------------------------------------ the seams the runtime's defaults name
type Raised = crate::capabilities::Raised;

struct SettingsHome<'a>(&'a Paths);

impl car_policy::settings::config::Home for SettingsHome<'_> {
    fn settings_file(&self) -> std::path::PathBuf {
        std::path::PathBuf::from(&self.0.settings_file)
    }
    fn ensure(&self) -> Result<(), car_policy::settings::config::ConfigFailure> {
        Ok(())
    }
}

/// `config.load_settings(paths)`.
fn load_settings(paths: &Paths) -> Result<car_machine::json::Map, Raised> {
    car_policy::settings::config::load_settings(&car_codex::system::PolicyOs, &SettingsHome(paths))
        .map_err(|_| Raised::new("ConfigError"))
}

/// `supervise.gave_up_notice(paths)`: the notice that the watcher was left stopped, under the notifications switch,
/// in the Interface language, kept on screen where a person chose its kind: whether it was shown.
pub fn gave_up_notice(paths: &Paths) -> Result<bool, Raised> {
    let values = Value::Object(load_settings(paths)?);
    let event = crate::engine::supervise::GAVE_UP;
    if !car_policy::settings::notification_enabled(&values, event).map_err(Raised::new)? {
        return Ok(false);
    }
    let preference = match &values {
        Value::Object(map) => map.get("interface_language").and_then(|found| match found {
            Value::Str(text) => Some(car_machine::pytext::py_str(&Value::Str(text.clone()))),
            _ => None,
        }),
        _ => None,
    };
    let environ = |name: &str| std::env::var(name).ok();
    let locale =
        car_words::l10n::set_preference(preference.as_deref(), &environ, &super::windows_languages);
    let clock = car_platform::localclock::Crt;
    let speech = car_surface::speech::Speech::new(locale, &clock);
    let stay = Value::Array(
        car_policy::settings::notice_kinds::chosen(&values)
            .into_iter()
            .map(Value::from)
            .collect(),
    );
    let built = car_surface::notifier::build(
        &speech,
        &Value::from(event),
        &Value::Object(car_machine::json::Map::new()),
        &Value::Null,
        false,
        car_surface::notifier::click_destination(&values, false),
        &stay,
    )
    .map_err(Raised::new)?;
    let Some(notice) = built else {
        return Ok(false);
    };
    car_watcher::notices::deliver(&notice, None, &Value::Bool(false))
        .map_err(|_| Raised::new("OSError"))
}

/// `updatecheck._installed_version()`: `config.version()` of this installation, or None.
pub fn installed_version(
    project_root: &Path,
) -> impl Fn() -> Result<Value, Raised> + Send + Sync + use<> {
    let root = project_root.to_string_lossy().into_owned();
    move || {
        Ok(Value::from(
            car_config::codex::version(&root, &mut |_| {}).as_str(),
        ))
    }
}

/// `_log_line(line)`: one line in the watcher's log.
pub fn log_line(line: &str) -> Result<(), Raised> {
    car_watcher::api::log(line);
    Ok(())
}

/// `fleet._status_now(paths, now)`: statusfile's document as the watcher's own status file would say it now.
pub fn status_now(
    paths: &Paths,
    project_root: &Path,
) -> impl Fn(f64) -> Result<Value, Raised> + Send + Sync + use<> {
    let (paths, root) = (paths.clone(), project_root.to_string_lossy().into_owned());
    move |now: f64| {
        let failed = |_| Raised::new("StoreError");
        let store = car_store::Store::open(
            Path::new(&paths.state_dir),
            Arc::new(car_control::host::Probe),
        )
        .map_err(failed)?;
        let stored = store.settings().map_err(failed)?;
        let heartbeat = store.watcher_status().map_err(failed)?.unwrap_or_default();
        let rows = store.pending().map_err(failed)?;
        drop(store);
        let values = load_settings(&paths)?;
        let truthy = |found: Option<&Value>| found.is_some_and(car_machine::pyval::truthy);
        let enabled = stored
            .get("enabled")
            .ok_or_else(|| Raised::new("KeyError"))?;
        let observe = truthy(stored.get("observe_only")) || truthy(values.get("observe_only"));
        let field = |name: &str| heartbeat.get(name).cloned().unwrap_or(Value::Null);
        car_policy::settings::statusfile::content(
            &Value::Float(now),
            &Value::from(car_config::codex::version(&root, &mut |_| {}).as_str()),
            &Value::Bool(true),
            &Value::Bool(car_machine::pyval::truthy(enabled)),
            &Value::Bool(observe),
            &field("engine_state"),
            &Value::Array(rows.into_iter().map(Value::Object).collect()),
            &field("usage"),
        )
        .map_err(Raised::new)
    }
}

struct AnchorSession(crate::codex::session::Session);

impl crate::engine::anchor::UsageSession for AnchorSession {
    fn call(&mut self, method: &str, params: &Value) -> Result<Value, Raised> {
        Channel::call(&mut self.0, method, Some(params.clone()))
            .map_err(|error| Raised::new(error.class()))
    }
}

impl Drop for AnchorSession {
    fn drop(&mut self) {
        Channel::exit(&mut self.0);
    }
}

/// window_anchor's usage read: `Session(self._backend(), capability=CAPABILITY)`, entered.
pub fn anchor_session(paths: &Paths) -> crate::engine::anchor::OpenSession {
    let paths = paths.clone();
    Box::new(move || {
        let made = crate::engine::usage::system_backend(&paths)
            .map_err(|_| Raised::new("AdapterError"))?;
        let mut session = crate::codex::session::Session::new(
            made,
            None,
            Some(crate::engine::anchor::CAPABILITY),
            Vec::new(),
        )
        .map_err(|error| Raised::new(error.class()))?;
        Channel::enter(&mut session).map_err(|error| Raised::new(error.class()))?;
        Ok(Box::new(AnchorSession(session)) as Box<dyn crate::engine::anchor::UsageSession>)
    })
}

/// window_anchor's `backend`: `inuse.backend(paths)`.
pub fn anchor_backend(paths: &Paths) -> crate::engine::anchor::MakeBackend {
    let paths = paths.clone();
    Box::new(move || {
        crate::engine::usage::system_backend(&paths)
            .map(|made| Box::new(made) as Box<dyn crate::engine::anchor::RequestBackend>)
            .map_err(|_| Raised::new("AdapterError"))
    })
}

// ------------------------------------------------------------------ compat_report
/// `ReportMutex(paths)`: the home's report mutex, named as core names every mutex, its handle kept.
struct ReportMutex(car_platform::sync::KeptMutex);

impl crate::report::seam::HomeMutex for ReportMutex {
    fn take(&self) -> Result<bool, crate::report::seam::Busy> {
        self.0.take().map_err(|_| crate::report::seam::Busy)
    }
    fn give(&self) {
        self.0.give();
    }
}

/// `inuse.home(paths)` as the report reads it, or the class it raises.
struct InUseHome;

impl crate::report::seam::CodexHome for InUseHome {
    fn home(&self, paths: &Paths) -> Result<std::path::PathBuf, String> {
        codex_home(paths)
            .map(std::path::PathBuf::from)
            .map_err(str::to_owned)
    }
}

/// `config.version()` and `sys.getwindowsversion()`.
struct Facts(String);

impl crate::report::document::Facts for Facts {
    fn product_version(&self) -> String {
        car_config::codex::version(&self.0, &mut |_| {})
    }
    fn windows_version(&self) -> Option<String> {
        car_platform::measurehands::windows_build()
    }
}

/// `report.flow.Flow(paths)` with every default: gh through the job object, the home's kept mutex, `time.sleep` and
/// `time.time`, the watcher's report through `compatio.reader_view`, `config.version()`, this Windows, the Codex home
/// in use, the local clock, Windows' random tokens, and gh never taken from the installation's home or `app\src`.
pub fn report_config(paths: &Paths, project_root: &Path) -> crate::report::flow::Config {
    let (viewing, root) = (paths.clone(), project_root.to_string_lossy().into_owned());
    let host_root = root.clone();
    crate::report::flow::Config {
        runner: Arc::new(crate::report::github::ProcessRunner {
            jobs: Arc::new(crate::report::github::SystemJobs),
        }),
        find: None,
        make_mutex: Box::new(|paths: &Paths| {
            // `Mutex(...)` reads `Path.home()` in its constructor: RuntimeError where no home can be told.
            let home = car_platform::paths::path_home_identity();
            Box::new(ReportMutex(car_platform::sync::KeptMutex::new(
                &crate::report::seam::mutex_name(paths, &home),
            ))) as Box<dyn crate::report::seam::HomeMutex>
        }),
        sleep: Arc::new(|seconds: f64| {
            if seconds.is_finite() && seconds > 0.0 {
                std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
            }
        }),
        clock: Arc::new(super::now),
        product_version: None,
        windows: None,
        codex_home: None,
        view: None,
        watcher: Arc::new(move || {
            let settings = load_settings(&viewing).ok()?;
            let host = car_control::host::SystemHost::new(&host_root);
            let found = car_control::host::Host::compat_view(
                &host,
                Path::new(&viewing.state_dir),
                &settings,
            );
            (!matches!(found, Value::Null)).then_some(found)
        }),
        facts: Arc::new(Facts(root.clone())),
        homes: Arc::new(InUseHome),
        os: Arc::new(car_codex::system::PolicyOs),
        local_clock: Arc::new(car_platform::localclock::Crt),
        tokens: Arc::new(crate::credentials::SystemTokens),
        unsafe_extra: vec![Path::new(&root).join("src").to_string_lossy().into_owned()],
        patched: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vocabulary::{Measurement, Verdict};

    fn view(version: Option<&str>) -> Value {
        let mut engine = car_machine::json::Map::new();
        if let Some(version) = version {
            engine.insert("version".into(), Value::Str(version.into()));
        }
        let mut view = car_machine::json::Map::new();
        view.insert("engine".into(), Value::Object(engine));
        Value::Object(view)
    }

    fn table(verdict: Verdict, on: &str) -> crate::measured::Table {
        crate::measured::Table::from([(Measurement::M2b, (verdict, on.to_owned()))])
    }

    #[test]
    fn m2b_is_a_pass_on_the_very_codex_the_view_names() {
        let asked = std::cell::RefCell::new(Vec::new());
        let passing = |engine: Option<&str>| {
            asked.borrow_mut().push(engine.map(str::to_owned));
            Some(table(Verdict::Pass, "0.200.0"))
        };
        assert!(m2b_from(Some(view(Some("0.200.0"))), &passing));
        assert_eq!(asked.borrow().as_slice(), [Some("0.200.0".to_owned())]);
        assert!(!m2b_from(Some(view(Some("0.201.0"))), &passing));
        assert!(!m2b_from(Some(view(None)), &passing));
        assert!(!m2b_from(Some(Value::Null), &passing));
        assert!(!m2b_from(None, &passing));
        assert!(!m2b_from(Some(view(Some("0.200.0"))), &|_| None));
        assert!(!m2b_from(Some(view(Some("0.200.0"))), &|_| Some(table(
            Verdict::Fail,
            "0.200.0"
        ))));
        assert!(!m2b_from(Some(view(Some("0.200.0"))), &|_| Some(
            crate::measured::Table::new()
        )));
    }

    #[test]
    fn every_live_arm_makes_its_code_without_reaching_this_pc() {
        let base = std::env::temp_dir().join(format!("car-adv-worlds-{}", std::process::id()));
        let env = |name: &str| match name {
            "USERPROFILE" | "HOME" => Some(base.to_string_lossy().into_owned()),
            _ => None,
        };
        let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
        let paths = Paths::new(Some(&base.to_string_lossy()), "", &env, os).expect("paths");
        let registry = Arc::new(crate::registry::shipped(false).expect("registry"));
        let edges: Arc<dyn Edges + Send + Sync> = Arc::new(super::super::edges::SystemEdges::new(
            paths.clone(),
            &base,
            Arc::clone(&registry),
        ));
        let catalogs = Arc::new(crate::statement::Catalogs::new(
            base.join("locales"),
            Box::new(|| "en".to_owned()),
        ));
        let world = Arc::new(super::super::world::World::system(
            &paths, &base, catalogs, edges,
        ));
        let maker = super::super::world::maker(world);
        for id in [
            "compact_continue",
            "model_fallback",
            "headless_run",
            "empty_response",
            "keep_going",
            "subagent_parent",
            "goal_continuation",
            "open_to_send",
            "steer_send",
            "codex_chat",
            "marker_free_continuation",
            "prompt_queue",
            "compat_report",
            "crash_restart",
            "idle_update_check",
            "fleet_view",
            "window_anchor",
        ] {
            let definition = registry.get(id).expect(id);
            assert!(maker(definition, &paths).is_some(), "{id}");
        }
    }
}
