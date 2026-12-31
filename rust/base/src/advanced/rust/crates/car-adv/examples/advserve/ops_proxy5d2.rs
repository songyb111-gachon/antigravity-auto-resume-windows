//! advserve's calls of seat proxy5d2, forwarded by advproxy `proxy5d2_*.py`. Call `p5d2` with `method`:
//!
//! * `surface` - `surfaces.answer` / `surfaces.bridge` of a runtime of car-adv's for the two commands that run or
//!   complete a measurement (`measure`, `measure-verdict`): the runtime's call `surface` (main.rs `runtime_call`), with
//!   the surfaces' world's `measuring` ([`with_measuring`]) handing car-adv's bridge the `Measuring` the request's
//!   runtime was given - each seam asked of the test as ops_proxy4b3's `run_measurement` asks it
//!   (`ops_proxy4b3::measuring_of`). The live builders stay ops_proxy4b3's (refused), but for the two a test stood in
//!   for itself: the live backend where the test replaced the discovery and core's Backend (or `inuse.backend`, or
//!   `measure.live_backend`), and the live session factory where it replaced `measure.Session` (or
//!   `measure.live_session_factory`) - each built on the test's side over its own stand-ins ([`BridgeLive`]).
//!
//! **Nothing of this PC's is reached**: with no such request standing, the world's `measuring` is a runtime given no
//! seam whose live builders all refuse (the backend raises AdapterError, as the reference's discovery under refguard
//! does), so a bridge command answers STATE_UNAVAILABLE as with the bare world.
//!
//! * `autocheck.probe` - `autocheck.probe_engine(exe)` (MAUTO's), car-adv's on a scratch home car-adv makes and removes,
//!   with the engine stood in for by the test's own hands, asked ([`AskedHands`], car-adv's test seam
//!   `autocheck::stand_in`): the signature's answer, core's engine check and each child. **Nothing is started here**:
//!   an engine check or a child the test did not replace is refused on its side (the engine not accepted; a child that
//!   could not start), and the machine the probe reads is one with nothing on it ([`Nothing`]).
//! * `headless.restore` - `headless.Follower._restore(session, thread_id, model)`, car-adv's
//!   `codex::headless::restore` over the test's session, each call asked ([`AskedChannel`]).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use car_adv::measure;
use car_adv::runtime::measurement::{Live, Measuring};
use car_machine::json::{Map, Value};

use crate::Fault;
use crate::ops_proxy4b2::{asked, asked_factory, flag};
use crate::wire::{field, text, word};

thread_local! {
    /// The `Measuring` of the bridge request being answered, taken by the world's `measuring` once.
    static STANDING: RefCell<Vec<Option<Measuring>>> = const { RefCell::new(Vec::new()) };
}

/// The request's `Measuring` stands while this lives (innermost last).
struct Standing;

impl Standing {
    fn enter(measuring: Measuring) -> Standing {
        STANDING.with(|standing| standing.borrow_mut().push(Some(measuring)));
        Standing
    }
}

impl Drop for Standing {
    fn drop(&mut self) {
        STANDING.with(|standing| {
            standing.borrow_mut().pop();
        });
    }
}

/// A runtime given no measurement seam whose live builders all refuse: what the world's `measuring` makes where no
/// bridge request of this seat's stands.
fn refusing() -> Measuring {
    Measuring {
        live: Some(Box::new(BridgeLive {
            inner: None,
            asker: Value::Null,
            backend_asked: false,
            session_asked: false,
        })),
        ..Measuring::default()
    }
}

/// The surfaces' world `base` with its `measuring` the standing bridge request's (else [`refusing`]). advserve installs
/// one world (car-adv `surfaces::install_world` takes the first): a seat that installs another hands it through this.
pub fn with_measuring(base: car_adv_control::surfaces::World) -> car_adv_control::surfaces::World {
    car_adv_control::surfaces::World {
        measuring: Some(Arc::new(|| {
            let standing = STANDING
                .with(|standing| standing.borrow_mut().last_mut().and_then(Option::take))
                .unwrap_or_else(refusing);
            Box::new(standing) as car_adv_control::control::context::Made
        })),
        ..base
    }
}

/// The live builders of a bridge request: ops_proxy4b3's (`inner`), but for the backend and the session factory a
/// test stood in for itself - built on the test's side over its stand-ins, then read and asked as a given one is.
struct BridgeLive {
    inner: Option<Box<dyn Live>>,
    asker: Value,
    backend_asked: bool,
    session_asked: bool,
}

fn adapter_refused() -> measure::Raised {
    measure::Raised::Adapter {
        class: "AdapterError".into(),
        method: None,
        code: Value::Null,
    }
}

/// The live session factory the advanced proxy never makes: every open is unavailable (ops_proxy4b3's `NoLiveSession`).
struct NoLiveSession;

impl measure::SessionFactory for NoLiveSession {
    fn open(
        &mut self,
        _measurement: car_adv_machine::vocabulary::Measurement,
        _home: Option<&std::path::Path>,
        _config: Option<Vec<(String, String)>>,
    ) -> measure::Res<Box<dyn measure::MeasureSession>> {
        Err(measure::Raised::Unavailable(
            "the advanced proxy opens no live session",
        ))
    }
    fn takes_home(&self) -> bool {
        false
    }
    fn takes_config(&self) -> bool {
        false
    }
}

fn refused_look() -> measure::Look {
    Box::new(|| Err(measure::Raised::Other("RuntimeError".into())))
}

impl Live for BridgeLive {
    fn backend(&mut self, paths: &car_config::Paths) -> measure::Res<measure::BackendView> {
        if !self.backend_asked {
            return match self.inner.as_mut() {
                Some(inner) => inner.backend(paths),
                None => Err(adapter_refused()),
            };
        }
        let found = asked(&self.asker, "live", vec![("kind", text("backend"))])?;
        let mut line = Map::new();
        line.insert(car_machine::json::Str::new("backend"), found);
        match crate::ops_proxy4b2::backend(&Value::Object(line), &self.asker) {
            Ok(Some(view)) => Ok(view),
            // a backend whose home is outside the scratch tree: refused before anything is run
            Ok(None) | Err(_) => Err(measure::Raised::Other("RuntimeError".into())),
        }
    }
    fn session_factory(
        &mut self,
        paths: &car_config::Paths,
        backend: Option<&measure::BackendView>,
    ) -> Box<dyn measure::SessionFactory> {
        if self.session_asked {
            if asked(&self.asker, "live", vec![("kind", text("session_factory"))]).is_ok() {
                // `live_session_factory`'s `factory(measurement, home=None, config=None)`
                return asked_factory(&self.asker, true, true);
            }
            return Box::new(NoLiveSession);
        }
        match self.inner.as_mut() {
            Some(inner) => inner.session_factory(paths, backend),
            None => Box::new(NoLiveSession),
        }
    }
    fn launcher(&mut self, paths: &car_config::Paths) -> measure::Look {
        match self.inner.as_mut() {
            Some(inner) => inner.launcher(paths),
            None => refused_look(),
        }
    }
    fn cli(
        &mut self,
        backend: Option<&measure::BackendView>,
        paths: &car_config::Paths,
    ) -> measure::Cli {
        match self.inner.as_mut() {
            Some(inner) => inner.cli(backend, paths),
            None => {
                Box::new(|_arguments: &[String]| Err(measure::Raised::Other("RuntimeError".into())))
            }
        }
    }
    fn ipc(&mut self) -> measure::Look {
        match self.inner.as_mut() {
            Some(inner) => inner.ipc(),
            None => refused_look(),
        }
    }
    fn hands(
        &mut self,
        backend: Option<&measure::BackendView>,
        paths: &car_config::Paths,
    ) -> BTreeMap<String, measure::Hand> {
        match self.inner.as_mut() {
            Some(inner) => inner.hands(backend, paths),
            None => BTreeMap::new(),
        }
    }
    fn restart(
        &mut self,
        backend: Option<&measure::BackendView>,
        paths: &car_config::Paths,
    ) -> Option<measure::RestartHand> {
        self.inner
            .as_mut()
            .and_then(|inner| inner.restart(backend, paths))
    }
    fn product_version(&self) -> String {
        self.inner
            .as_ref()
            .map_or_else(|| "0.0.0".to_owned(), |inner| inner.product_version())
    }
    fn windows_build(&self) -> Option<String> {
        self.inner.as_ref().and_then(|inner| inner.windows_build())
    }
}

/// The request's `Measuring`: ops_proxy4b3's, its live builders wrapped for the two a test stood in for.
fn measuring(line: &Value) -> Result<Measuring, Fault> {
    let mut measuring = crate::ops_proxy4b3::measuring_of(line)?;
    measuring.live = Some(Box::new(BridgeLive {
        inner: measuring.live.take(),
        asker: field(line, "asker").clone(),
        backend_asked: flag(line, "live_backend_asked"),
        session_asked: flag(line, "live_session_asked"),
    }));
    Ok(measuring)
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    match method.as_str() {
        "surface" => {
            let session = crate::session(line)?;
            let crate::Kind::Runtime(shared) = &session.kind else {
                return Err(Fault::class("TypeError"));
            };
            let shared = shared.clone();
            let _standing = Standing::enter(measuring(line)?);
            let args = crate::list(field(line, "args"));
            crate::runtime_call(&session, &shared, "surface", &args, &Map::new(), line)
        }
        "autocheck.probe" => {
            let exe = word(field(line, "exe")).ok_or_else(|| Fault::class("TypeError"))?;
            let _standing = car_adv_codex::autocheck::stand_in(std::rc::Rc::new(AskedHands {
                asker: field(line, "asker").clone(),
            }));
            let world = car_adv_codex::autocheck::World {
                system: Arc::new(Nothing),
                product_version: word(field(line, "product_version"))
                    .unwrap_or("0.0.0")
                    .to_owned(),
            };
            Ok(car_adv_codex::autocheck::probe_engine(&world, exe))
        }
        "headless.restore" => {
            let model = word(field(line, "model")).ok_or_else(|| Fault::class("TypeError"))?;
            let mut session = AskedChannel {
                asker: field(line, "asker").clone(),
            };
            Ok(Value::Bool(car_adv_codex::codex::headless::restore(
                &mut session,
                field(line, "thread"),
                model,
            )))
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ headless.Follower._restore's session, asked

/// The test's session (advproxy `proxy5d2_headless._SessionAsker`): its `call(method, params)` asked; a raise of it is
/// the session's own.
struct AskedChannel {
    asker: Value,
}

impl car_adv_codex::codex::session::Channel for AskedChannel {
    fn enter(&mut self) -> Result<(), car_adv_codex::codex::session::SessionError> {
        Ok(())
    }
    fn submit(
        &mut self,
        _method: &str,
        _params: Option<Value>,
    ) -> Result<i64, car_adv_codex::codex::session::SessionError> {
        Err(car_adv_codex::codex::session::SessionError::Raised(
            "AttributeError",
        ))
    }
    fn receive(
        &mut self,
        _method: &str,
        _sequence: i64,
        _params: Option<&Value>,
    ) -> Result<Value, car_adv_codex::codex::session::SessionError> {
        Err(car_adv_codex::codex::session::SessionError::Raised(
            "AttributeError",
        ))
    }
    fn call(
        &mut self,
        method: &str,
        params: Option<Value>,
    ) -> Result<Value, car_adv_codex::codex::session::SessionError> {
        asked(
            &self.asker,
            "call",
            vec![
                ("method", text(method)),
                ("params", params.unwrap_or(Value::Null)),
            ],
        )
        .map_err(|_| car_adv_codex::codex::session::SessionError::Raised(RAISED))
    }
    fn drain_events(&mut self) -> Vec<Value> {
        Vec::new()
    }
    fn exit(&mut self) {}
}

// ------------------------------------------------------------------ autocheck.probe_engine's engine, asked

/// The test's stand-ins for the probe's engine (advproxy `proxy5d2_autocheck._ProbeAsker`).
struct AskedHands {
    asker: Value,
}

/// A raise of the test's, as the probe meets it (its `except Exception` catches every class alike).
const RAISED: &str = "Exception";

impl car_adv_codex::autocheck::Hands for AskedHands {
    fn official(&self, exe: &str) -> Option<bool> {
        match asked(&self.asker, "official", vec![("exe", text(exe))]) {
            Ok(Value::Bool(official)) => Some(official),
            _ => None,
        }
    }
    fn compatible(&self, backend: &car_codex::transport::Backend) -> Result<Value, &'static str> {
        asked(
            &self.asker,
            "compatible",
            vec![
                ("home", text(&backend.codex_home)),
                ("exe", text(&backend.codex_exe)),
            ],
        )
        .map_err(|_| RAISED)
    }
    fn child(
        &self,
        argv: &[String],
        cwd: &std::path::Path,
        env: &[(std::ffi::OsString, std::ffi::OsString)],
        keep: bool,
    ) -> Result<Option<(bool, String)>, &'static str> {
        let env = env
            .iter()
            .map(|(name, value)| {
                Value::Array(vec![
                    text(&name.to_string_lossy()),
                    text(&value.to_string_lossy()),
                ])
            })
            .collect();
        let found = asked(
            &self.asker,
            "child",
            vec![
                (
                    "argv",
                    Value::Array(argv.iter().map(|each| text(each)).collect()),
                ),
                ("cwd", text(&cwd.to_string_lossy())),
                ("env", Value::Array(env)),
                ("keep", Value::Bool(keep)),
            ],
        )
        .map_err(|_| RAISED)?;
        Ok(match &found {
            Value::Array(pair) => match (pair.first(), pair.get(1)) {
                (Some(Value::Bool(passed)), Some(Value::Str(printed))) => {
                    Some((*passed, printed.as_str().unwrap_or_default().to_owned()))
                }
                _ => None,
            },
            _ => None,
        })
    }
}

/// A machine with nothing on it: no environment, no process, no package, no signer (refused.rs's `Empty`).
#[derive(Debug)]
struct Nothing;

impl car_codex::system::System for Nothing {
    fn env(&self, _name: &str) -> Option<String> {
        None
    }
    fn processes_named(
        &self,
        _names: &[&str],
        _families: &[&str],
    ) -> car_codex::errors::Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> car_codex::errors::Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> car_codex::errors::Result<Value> {
        Ok(Value::Null)
    }
    fn signer(&self, _path: &str) -> Result<String, Option<&'static str>> {
        Err(None)
    }
    fn own_pid(&self) -> i64 {
        1
    }
    fn monotonic(&self) -> f64 {
        0.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> car_codex::errors::Result<Vec<String>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_no_bridge_request_standing_no_live_builder_is_reached() {
        let mut made = refusing();
        let root = std::env::temp_dir().join("car-advserve-p5d2-unused");
        let home_text = root.to_string_lossy().into_owned();
        let paths = car_config::Paths::new(
            Some(&home_text),
            &home_text,
            &|_| None,
            car_config::Os::here(false, std::sync::Arc::new(crate::Links)),
        )
        .expect("scratch paths");
        let live = made.live.as_mut().expect("a live of its own");
        assert!(matches!(
            live.backend(&paths),
            Err(measure::Raised::Adapter { .. })
        ));
        assert!(live.hands(None, &paths).is_empty());
        assert!(made.session_factory.is_none() && made.backend.is_none());
    }

    #[test]
    fn a_standing_measuring_is_taken_once() {
        let world = with_measuring(car_adv_control::surfaces::World::bare());
        let hand = world.measuring.expect("the bridge's measuring");
        let made = || hand().downcast::<Measuring>().expect("a Measuring");
        let given = Measuring {
            evidence_dir: Some(std::path::PathBuf::from("given")),
            ..Measuring::default()
        };
        let _standing = Standing::enter(given);
        assert!(made().evidence_dir.is_some());
        // a second make within the same request is a runtime given nothing
        assert!(made().evidence_dir.is_none());
    }
}
