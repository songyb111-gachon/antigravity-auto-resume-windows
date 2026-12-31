//! advserve's worlds of seat proxy4b2 (proxy completion part 4, the REST families, continued).
//!
//! **The Codex home, asked** (safety first): car-adv's `supervise::codex_home` - the told home, else CODEX_HOME's - is
//! what `follow::view`, the saved accounts' cards (`surfaces.bridge`), chat, conversations, powertasks and steer read
//! Codex's files under. Under the proxy that would be this PC's own Codex home wherever a test names none, so advserve
//! installs [`home`] at its start: the runtime of the request being answered is asked (worlds.py seam `p4b2_home`, the
//! reference's `inuse.home(runtime.paths)` as the test stands, its patches included), and the answer is believed only
//! when it lies inside the scratch tree - this process's temporary folder - and outside every real home of this PC
//! (`%USERPROFILE%\.codex`, `%USERPROFILE%\.codex-auto-resume`). Anything else, no request, a thread of car-adv's own,
//! or a raise, is refused as the reference's `ConfigError` (no Codex home): car-adv then reads nothing.

use std::path::{Component, Path, PathBuf};

use car_adv::capabilities::Raised;
use car_machine::json::Value;

use crate::wire::{self, field, text};

/// What the refusal raises: core's `ConfigError`, as `config.codex_home()` raises where it can name none.
const REFUSED: &str = "ConfigError";

/// `path` made absolute as Windows names it: its nearest existing folder resolved (8.3 names, links, case), the rest
/// appended as given; `..` is never left to climb out of what it was compared with.
fn resolved(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let mut at = path.to_path_buf();
    loop {
        if let Ok(found) = std::fs::canonicalize(&at) {
            let mut out = found;
            for part in rest.iter().rev() {
                out.push(part);
            }
            return Some(out);
        }
        let name = at.file_name()?.to_owned();
        rest.push(name);
        if !at.pop() {
            return None;
        }
    }
}

fn lowered(path: &Path) -> Option<String> {
    if path
        .components()
        .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return None;
    }
    Some(path.to_string_lossy().to_lowercase())
}

/// Whether `path` is `root` or inside it, both resolved.
fn inside(path: &Path, root: &Path) -> bool {
    let (Some(path), Some(root)) = (resolved(path), resolved(root)) else {
        return false;
    };
    let (Some(path), Some(root)) = (lowered(&path), lowered(&root)) else {
        return false;
    };
    let root = root.trim_end_matches(['\\', '/']).to_owned();
    path == root || path.starts_with(&(root.clone() + "\\")) || path.starts_with(&(root + "/"))
}

/// The real homes of this PC no test may be answered with, whatever the scratch tree is.
pub fn real_homes() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for name in ["USERPROFILE", "HOME"] {
        if let Some(profile) = std::env::var_os(name).filter(|value| !value.is_empty()) {
            let profile = PathBuf::from(profile);
            found.push(profile.join(".codex"));
            found.push(profile.join(".codex-auto-resume"));
        }
    }
    found
}

/// The answer `home` believed: inside `scratch` and inside none of `real`; else the refusal.
pub fn admit(home: &Value, scratch: &Path, real: &[PathBuf]) -> Result<String, Raised> {
    let Value::Str(found) = home else {
        return Err(Raised::new(REFUSED));
    };
    let Some(found) = found.as_str().map(str::to_owned) else {
        return Err(Raised::new(REFUSED));
    };
    let path = Path::new(&found);
    if found.is_empty() || !inside(path, scratch) || real.iter().any(|each| inside(path, each)) {
        return Err(Raised::new(REFUSED));
    }
    Ok(found)
}

/// car-adv's `supervise::codex_home` here: asked of the request's runtime, believed only inside the scratch tree.
fn home(paths: &car_config::Paths) -> Result<String, Raised> {
    let Some(session) = crate::ops_proxy4b::current() else {
        return Err(Raised::new(REFUSED));
    };
    let answer = wire::ask(
        "world",
        vec![
            ("session", session),
            ("capability", text("prompt_queue")),
            ("seam", text("p4b2_home")),
            ("args", Value::Array(vec![text(&paths.home)])),
        ],
    )
    .map_err(|_| Raised::new(REFUSED))?;
    admit(field(&answer, "home"), &std::env::temp_dir(), &real_homes())
}

/// What advserve installs at its start (main).
pub fn install() {
    car_adv_codex::codex::home::install_codex_home(Box::new(home));
    car_adv_store::state::faults::install_class(Box::new(class_raises));
}

// ------------------------------------------------------------------ measure.run, its hands asked of the test

use car_adv::measure::{self, BackendView, MeasureSession, Res, SessionFactory, Timing};
use car_adv_machine::vocabulary::Measurement;

/// One question to the test's side of a `p4b2` call (advproxy `proxy4b2_measure._Asker`): `{"value": ...}` or
/// `{"raised": class, "adapter", "method", "code"}` - what the test's own hand, session or clock did.
pub fn asked(asker: &Value, name: &str, fields: Vec<(&str, Value)>) -> Res<Value> {
    let mut all = vec![("session", asker.clone()), ("name", text(name))];
    all.extend(fields);
    let answer = wire::ask("p4b2", all).map_err(|raised| measure::Raised::Other(raised.class))?;
    said(&answer)
}

/// The test's answer as car-adv reads it: its value, or its raise by class (a SessionRefused is the probe's refusal).
pub fn said(answer: &Value) -> Res<Value> {
    let Value::Str(class) = field(answer, "raised") else {
        return Ok(field(answer, "value").clone());
    };
    let class = class.as_str().unwrap_or("Exception").to_owned();
    Err(match class.as_str() {
        "SessionRefused" => measure::Raised::Refused,
        "EvidenceUnavailable" => measure::Raised::Unavailable("the test's hand refused"),
        _ if matches!(field(answer, "adapter"), Value::Bool(true)) => measure::Raised::Adapter {
            class,
            method: wire::word(field(answer, "method")).map(str::to_owned),
            code: field(answer, "code").clone(),
        },
        _ => measure::Raised::Other(class),
    })
}

/// A session the test's factory made, by its number on the test's side.
struct AskedSession {
    asker: Value,
    number: Value,
}

impl AskedSession {
    fn ask(&self, method: &str, args: Vec<Value>) -> Res<Value> {
        asked(
            &self.asker,
            "session",
            vec![
                ("object", self.number.clone()),
                ("method", text(method)),
                ("args", Value::Array(args)),
            ],
        )
    }
}

impl MeasureSession for AskedSession {
    fn enter(&mut self) -> Res<()> {
        self.ask("__enter__", vec![]).map(|_| ())
    }
    fn call(&mut self, method: &str, params: Option<Value>) -> Res<Value> {
        let mut args = vec![text(method)];
        if let Some(params) = params {
            args.push(params);
        }
        self.ask("call", args)
    }
    fn drain_events(&mut self) -> Vec<Value> {
        self.ask("drain_events", vec![])
            .ok()
            .and_then(|v| v.into_array().ok())
            .unwrap_or_default()
    }
    fn declined_count(&mut self) -> Value {
        self.ask("declined_count", vec![]).unwrap_or(Value::Null)
    }
    fn exit(&mut self) {
        let _ = self.ask("__exit__", vec![]);
    }
}

/// The test's session factory, asked (seat proxy5d2's bridge hands the live one the test's stand-ins build).
pub(crate) fn asked_factory(
    asker: &Value,
    takes_home: bool,
    takes_config: bool,
) -> Box<dyn SessionFactory> {
    Box::new(AskedFactory {
        asker: asker.clone(),
        takes_home,
        takes_config,
    })
}

struct AskedFactory {
    asker: Value,
    takes_home: bool,
    takes_config: bool,
}

impl SessionFactory for AskedFactory {
    fn open(
        &mut self,
        measurement: Measurement,
        home: Option<&Path>,
        config: Option<Vec<(String, String)>>,
    ) -> Res<Box<dyn MeasureSession>> {
        let home = home.map_or(Value::Null, |home| text(&home.to_string_lossy()));
        let config = config.map_or(Value::Null, |pairs| {
            Value::Array(
                pairs
                    .iter()
                    .map(|(key, value)| Value::Array(vec![text(key), text(value)]))
                    .collect(),
            )
        });
        let number = asked(
            &self.asker,
            "open",
            vec![
                ("measurement", text(measurement.as_str())),
                ("home", home),
                ("config", config),
            ],
        )?;
        Ok(Box::new(AskedSession {
            asker: self.asker.clone(),
            number,
        }))
    }
    fn takes_home(&self) -> bool {
        self.takes_home
    }
    fn takes_config(&self) -> bool {
        self.takes_config
    }
}

/// The run's clock, sleeps and ids: the reference module's `time` and `uuid` as the test stands, and its `clock`.
struct AskedWorld {
    asker: Value,
    /// the private helpers the test replaced (seat proxy4b3, ops_proxy4b3.rs)
    replaced: Vec<String>,
}

impl AskedWorld {
    fn number(&self, name: &str, fields: Vec<(&str, Value)>) -> f64 {
        match asked(&self.asker, name, fields) {
            Ok(found) => crate::float(&found),
            Err(_) => 0.0,
        }
    }
}

impl measure::World for AskedWorld {
    fn time(&mut self) -> f64 {
        self.number("time", vec![])
    }
    fn monotonic(&mut self) -> f64 {
        self.number("monotonic", vec![])
    }
    fn sleep(&mut self, seconds: f64) {
        let _ = asked(
            &self.asker,
            "sleep",
            vec![("seconds", Value::Float(seconds))],
        );
    }
    fn uuid4(&mut self) -> String {
        match &asked(&self.asker, "uuid4", vec![]) {
            Ok(Value::Str(found)) => found.as_str().unwrap_or_default().to_owned(),
            _ => String::new(),
        }
    }
    fn clock(&mut self) -> f64 {
        self.number("clock", vec![])
    }
    fn patched(&self, helper: &str, arguments: &[Value]) -> Option<Res<Value>> {
        crate::ops_proxy4b3::patched(&self.asker, &self.replaced, helper, arguments)
    }
}

pub fn flag(line: &Value, name: &str) -> bool {
    matches!(field(line, name), Value::Bool(true))
}

pub fn timing(line: &Value) -> Timing {
    let mut found = Timing::default();
    let given = field(line, "timing");
    let slots: [(&str, &mut f64); 23] = [
        ("m2b_queue", &mut found.m2b_queue),
        ("m2b_poll", &mut found.m2b_poll),
        ("m6_turn", &mut found.m6_turn),
        ("m6_interrupt", &mut found.m6_interrupt),
        ("m6_poll", &mut found.m6_poll),
        ("mu_spacing", &mut found.mu_spacing),
        ("m4_turn", &mut found.m4_turn),
        ("m4_note", &mut found.m4_note),
        ("mc1_queue", &mut found.mc1_queue),
        ("mc1_start", &mut found.mc1_start),
        ("mc2", &mut found.mc2),
        ("mc2_poll", &mut found.mc2_poll),
        ("mqp_add", &mut found.mqp_add),
        ("mqg_settle", &mut found.mqg_settle),
        ("mqo_open", &mut found.mqo_open),
        ("mqo_find", &mut found.mqo_find),
        ("mopen", &mut found.mopen),
        ("mopen_poll", &mut found.mopen_poll),
        ("mal", &mut found.mal),
        ("mal_poll", &mut found.mal_poll),
        ("msteer_look", &mut found.msteer_look),
        ("msteer_poll", &mut found.msteer_poll),
        ("manchor_gap", &mut found.manchor_gap),
    ];
    for (name, slot) in slots {
        if matches!(field(given, name), Value::Float(_) | Value::Int(_)) {
            *slot = crate::float(field(given, name));
        }
    }
    found
}

/// The backend the test handed, as the probes read it: its Codex home only inside the scratch tree (else refused
/// before anything is run), its methods asked.
pub(crate) fn backend(line: &Value, asker: &Value) -> Result<Option<BackendView>, crate::Fault> {
    let given = field(line, "backend");
    if !matches!(given, Value::Object(_)) {
        return Ok(None);
    }
    let codex_home = match field(given, "codex_home") {
        Value::Null => None,
        home => Some(PathBuf::from(
            admit(home, &std::env::temp_dir(), &real_homes()).map_err(|_| {
                crate::Fault::new("RuntimeError", "a Codex home outside the scratch tree")
            })?,
        )),
    };
    let app_identity: Option<measure::AppIdentity> = flag(given, "app_identity").then(|| {
        let asker = asker.clone();
        let held: measure::AppIdentity =
            std::rc::Rc::new(move || asked(&asker, "app_identity", vec![]));
        held
    });
    let loaded: Option<measure::Loaded> = flag(given, "loaded").then(|| {
        let asker = asker.clone();
        let held: measure::Loaded = std::rc::Rc::new(move |thread: &str, identity: &Value| {
            asked(
                &asker,
                "loaded",
                vec![("thread", text(thread)), ("identity", identity.clone())],
            )
        });
        held
    });
    Ok(Some(BackendView {
        engine_version: field(given, "engine_version").clone(),
        codex_home,
        app_identity,
        loaded,
        codex_exe: flag(given, "has_codex_exe").then(|| field(given, "codex_exe").clone()),
    }))
}

pub fn seams(line: &Value, asker: &Value) -> Result<measure::Seams, crate::Fault> {
    let mut seams = measure::Seams {
        backend: backend(line, asker)?,
        ..measure::Seams::default()
    };
    if flag(line, "session_factory") {
        seams.session_factory = Some(Box::new(AskedFactory {
            asker: asker.clone(),
            takes_home: flag(line, "takes_home"),
            takes_config: flag(line, "takes_config"),
        }));
    }
    if flag(line, "launcher") {
        let asker = asker.clone();
        seams.launcher = Some(Box::new(move || asked(&asker, "launcher", vec![])));
    }
    if flag(line, "ipc") {
        let asker = asker.clone();
        seams.ipc = Some(Box::new(move || asked(&asker, "ipc", vec![])));
    }
    if flag(line, "cli") {
        let asker = asker.clone();
        seams.cli = Some(Box::new(move |arguments: &[String]| {
            let arguments = arguments.iter().map(|each| text(each)).collect();
            asked(&asker, "cli", vec![("arguments", Value::Array(arguments))])
        }));
    }
    for name in crate::list(field(line, "hands")) {
        let Some(name) = wire::word(&name).map(str::to_owned) else {
            continue;
        };
        let asker = asker.clone();
        let label = name.clone();
        let hand: measure::Hand = Box::new(move |arguments: &[Value]| {
            asked(
                &asker,
                "hand",
                vec![
                    ("hand", text(&label)),
                    ("args", Value::Array(arguments.to_vec())),
                ],
            )
        });
        seams.hands.insert(name, hand);
    }
    // seat proxy5c2: MALR's `codex_restart(home, read)` hand, asked; its `read` crosses back as the nested call `p4b2`
    // `malr_read` with this ask's token, which only the asking frame answers (ops_proxy5c's `ask_serving_as`)
    if flag(line, "restart_hand") {
        seams.restart = Some(restart_hand(asker.clone()));
    }
    // never car-codex's readers of this PC (Restart Manager, the process list): the test's, asked, on a scratch path
    let users = asker.clone();
    seams.resource_users = Some(Box::new(move |path: &Path| {
        let said = text(&path.to_string_lossy());
        if admit(&said, &std::env::temp_dir(), &real_homes()).is_err() {
            return Err(measure::Raised::Other("RuntimeError".into()));
        }
        asked(&users, "resource_users", vec![("path", said)])?
            .into_array()
            .map_err(|_| measure::Raised::Other("TypeError".into()))
    }));
    let kinds = asker.clone();
    seams.holder_kind = Some(Box::new(move |user: &Value, codex_exe: Option<&Value>| {
        let exe = codex_exe.map_or(Value::Null, Clone::clone);
        asked(
            &kinds,
            "holder_kind",
            vec![
                ("user", user.clone()),
                ("codex_exe", exe),
                ("has_codex_exe", Value::Bool(codex_exe.is_some())),
            ],
        )
        .map(|found| car_machine::pyval::truthy(&found))
    }));
    Ok(seams)
}

thread_local! {
    static READS: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// The test's `codex_restart(home, read)` (advproxy proxy4b2_measure `_restart`): the home is the test's backend's own
/// `codex_home` on its side; `read()` is car-adv's probe read, served here while the ask stands. None handed: no hand.
fn restart_hand(asker: Value) -> measure::RestartHand {
    Box::new(
        move |_home: Option<&Path>, read: &mut dyn FnMut() -> Res<Value>| {
            let token = READS.with(|next| {
                next.set(next.get() + 1);
                next.get()
            });
            let mut serve = |line: &Value| -> Option<Value> {
                let ours = wire::word(field(line, "call")) == Some("p4b2")
                    && wire::word(field(line, "method")) == Some("malr_read")
                    && crate::integer(field(line, "token")) == token;
                ours.then(|| {
                    let reply = match read() {
                        Ok(value) => crate::object([("ok", value)]),
                        Err(raised) => {
                            let fault = fault_of(&raised);
                            crate::object([
                                ("raised", text(&fault.class)),
                                ("message", text(&fault.message)),
                                ("word", fault.word.as_deref().map_or(Value::Null, text)),
                            ])
                        }
                    };
                    crate::object([("id", field(line, "id").clone()), ("reply", reply)])
                })
            };
            let answer = crate::ops_proxy5c::ask_serving_as(
                "p4b2",
                vec![
                    ("session", asker.clone()),
                    ("name", text("restart")),
                    ("token", crate::proxied::int(token)),
                ],
                &mut serve,
            )
            .map_err(|raised| measure::Raised::Other(raised.class))?;
            said(&answer)
        },
    )
}

/// What a raise out of car-adv's run says to the test: its class, and (an adapter's) its `method` and `code`.
pub fn fault_of(raised: &measure::Raised) -> crate::Fault {
    let message = match raised {
        measure::Raised::Unavailable(reason) => (*reason).to_owned(),
        measure::Raised::Evidence(car_adv::evidence::Fault::Evidence(reason)) => {
            (*reason).to_owned()
        }
        measure::Raised::Adapter { method, code, .. } => {
            let mut map = car_machine::json::Map::new();
            map.insert(
                car_machine::json::Str::new("method"),
                method.as_deref().map_or(Value::Null, text),
            );
            map.insert(car_machine::json::Str::new("code"), code.clone());
            car_machine::json::to_string(
                &Value::Object(map),
                &car_machine::json::Options::default(),
            )
            .unwrap_or_default()
        }
        _ => String::new(),
    };
    crate::Fault::new(&raised.class(), &message)
}

/// `measure.run(measurement, ...)` (advproxy `proxy4b2_measure.measure_run`): car-adv's run over the test's hands.
fn measure_run(line: &Value) -> Result<Value, crate::Fault> {
    let asker = field(line, "asker").clone();
    let measurement = wire::word(field(line, "measurement"))
        .and_then(car_adv_machine::vocabulary::parse::<Measurement>)
        .ok_or_else(|| crate::Fault::class("ValueError"))?;
    let mut seams = seams(line, &asker)?;
    let versions = match field(line, "versions") {
        Value::Object(found) => Some(found.clone()),
        _ => None,
    };
    let directory = wire::word(field(line, "directory")).map(PathBuf::from);
    let product = wire::word(field(line, "product_version"))
        .unwrap_or("0.0.0")
        .to_owned();
    let windows = wire::word(field(line, "windows_build")).map(str::to_owned);
    let thread = field(line, "thread");
    let request = measure::Request {
        versions,
        product_version: &product,
        windows_build: windows.as_deref(),
        thread: flag(line, "thread_given").then_some(thread),
        may_spend: flag(line, "may_spend"),
        directory: directory.as_deref(),
        timing: timing(line),
    };
    let mut world = AskedWorld {
        asker: asker.clone(),
        replaced: crate::ops_proxy4b3::named(line),
    };
    measure::run(measurement, &mut seams, request, &mut world)
        .map(Value::Object)
        .map_err(|raised| fault_of(&raised))
}

/// advserve's call `p4b2`, `method` the function's dotted name.
pub fn call(line: &Value) -> Result<Value, crate::Fault> {
    match wire::word(field(line, "method")).unwrap_or_default() {
        "measure.run" => measure_run(line),
        other => Err(crate::Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ state methods patched on the class

/// The state methods the test patched to raise on the reference's class (advproxy `proxy4b2_faults`), one set per
/// request being answered, innermost last.
static CLASS_FAULTS: std::sync::Mutex<Vec<std::collections::BTreeSet<String>>> =
    std::sync::Mutex::new(Vec::new());

fn class_faults() -> std::sync::MutexGuard<'static, Vec<std::collections::BTreeSet<String>>> {
    CLASS_FAULTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The class-level patches of the request `line` hold while this lives (advserve `handle`).
pub struct ClassFaults;

impl ClassFaults {
    pub fn enter(line: &Value) -> ClassFaults {
        let named = crate::list(field(line, "state_faults"))
            .iter()
            .filter_map(|name| wire::word(name).map(str::to_owned))
            .collect();
        class_faults().push(named);
        ClassFaults
    }
}

impl Drop for ClassFaults {
    fn drop(&mut self) {
        class_faults().pop();
    }
}

fn class_raises(method: &str) -> bool {
    class_faults()
        .last()
        .is_some_and(|named| named.contains(method))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let made = std::env::temp_dir().join(format!("car-advserve-home-{}", std::process::id()));
        std::fs::create_dir_all(made.join("codex")).expect("scratch");
        made
    }

    #[test]
    fn only_a_home_inside_the_scratch_tree_is_believed() {
        let root = scratch();
        let inner = root.join("codex");
        let real = vec![root.join("real").join(".codex")];
        let said = |path: &Path| Value::Str(path.to_string_lossy().as_ref().into());
        assert_eq!(
            admit(&said(&inner), &root, &real).ok(),
            Some(inner.to_string_lossy().into_owned())
        );
        // a home not made yet, under the scratch tree, is the test's too
        assert!(admit(&said(&inner.join("later")), &root, &real).is_ok());
        for refused in [
            // outside the scratch tree: this PC's
            said(&std::env::temp_dir().join("..").join("elsewhere")),
            said(&root.join("codex").join("..").join("..").join("up")),
            said(Path::new("C:\\")),
            // a real home, even where it lies inside the scratch tree
            said(&real[0]),
            said(&real[0].join("sessions")),
            // not a path
            Value::Null,
            Value::Bool(true),
            said(Path::new("")),
            said(Path::new("relative\\codex")),
        ] {
            let got = admit(&refused, &root, &real);
            assert_eq!(
                got.as_ref().map_err(|raised| raised.class.as_str()),
                Err(REFUSED),
                "{refused:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn this_pc_s_codex_home_is_never_believed() {
        for home in real_homes() {
            let said = Value::Str(home.to_string_lossy().as_ref().into());
            assert!(
                admit(&said, Path::new("C:\\"), &real_homes()).is_err(),
                "{home:?}"
            );
        }
    }

    #[test]
    fn with_no_request_nothing_is_asked_and_the_home_is_refused() {
        let root = std::env::temp_dir().join("car-advserve-no-request-unused");
        let home_text = root.to_string_lossy().into_owned();
        let paths = car_config::Paths::new(
            Some(&home_text),
            &home_text,
            &|_| None,
            car_config::Os::here(false, std::sync::Arc::new(crate::Links)),
        )
        .expect("scratch paths");
        assert_eq!(
            home(&paths).map_err(|raised| raised.class),
            Err(REFUSED.to_owned())
        );
    }

    #[test]
    fn the_asked_home_reaches_nothing_of_this_pc() {
        let source = include_str!("ops_proxy4b2.rs");
        let start = source.find("fn home(paths").expect("home");
        let end = start + source[start..].find("\n}\n").expect("its end");
        let body = &source[start..end];
        for reach in [
            "codex_home(",
            "inuse::home(",
            "CODEX_HOME",
            "car_config::codex",
            "std::env::var(",
            "read_dir(",
            "File::open(",
        ] {
            assert!(!body.contains(reach), "the asked home reaches {reach}");
        }
        assert!(
            body.contains("wire::ask(") && body.contains("admit("),
            "it asks the test and admits"
        );
    }
}
