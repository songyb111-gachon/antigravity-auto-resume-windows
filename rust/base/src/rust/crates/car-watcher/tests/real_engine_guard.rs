//! The real-engine guard (car-platform `realengine`): discovery refuses a stand-in build treated as real when
//! `CAR_NO_REAL_ENGINE` is set. The process list leaves out Codex's processes and a start in the real folder is refused.
//!
//! The test itself starts nothing: the checks it passes to discovery only record the paths they are asked about, and
//! the one start it tries names a file that is not there.

use std::sync::{Arc, Mutex};
use std::{
    fs,
    path::{Path, PathBuf},
};

use car_codex::system::{Platform, System};
use car_platform::realengine;

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[derive(Debug)]
struct StandIn {
    links: Arc<dyn car_config::Links>,
    root: String,
    real: String,
}

impl car_config::Links for StandIn {
    fn is_symlink(&self, path: &Path) -> bool {
        self.links.is_symlink(path)
    }

    fn engine_refused(&self, path: &str) -> bool {
        if path.to_lowercase().starts_with(&self.root) {
            self.links.engine_refused(&self.real)
        } else {
            self.links.engine_refused(path)
        }
    }
}

fn local_app_data() -> String {
    // The first root is the known LocalAppData's `OpenAI` (folded); its parent is the account's real LocalAppData.
    let root = &realengine::real_roots()[0];
    root.strip_suffix("\\openai")
        .expect("the OpenAI root")
        .to_owned()
}

/// A row's text field, or "" where it is not text.
fn field(row: &car_machine::json::Value, name: &str) -> String {
    match row {
        car_machine::json::Value::Object(map) => match map.get(name) {
            Some(car_machine::json::Value::Str(text)) => text.as_str().unwrap_or("").to_owned(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

#[test]
fn discovery_never_reaches_this_pcs_codex_while_the_switch_is_set() {
    if !car_config::names::IS_CODEX {
        return;
    }
    // SAFETY: this test binary's one test sets it before anything reads the environment.
    unsafe { std::env::set_var(realengine::SWITCH, "1") };
    let local = local_app_data();
    let platform = Platform::new();
    // Discovery answers with the long names of a path, and GitHub's machines give the temporary folder by a short one.
    let temporary = fs::canonicalize(std::env::temp_dir()).unwrap();
    let temporary = temporary.to_string_lossy();
    let temporary = Path::new(temporary.trim_start_matches(r"\\?\"));
    let home = Home(temporary.join(format!("car-guard-{}", std::process::id())));
    let build = home.0.join(r"OpenAI\Codex\bin\abcdef");
    fs::create_dir_all(&build).unwrap();
    let exe = build.join("codex.exe");
    fs::write(&exe, "stand-in; never executed").unwrap();
    let mut config = platform.config.clone();
    config.links = Arc::new(StandIn {
        links: config.links.clone(),
        root: home.0.to_string_lossy().to_lowercase(),
        real: format!("{local}\\OpenAI\\Codex\\bin\\abcdef\\codex.exe"),
    });
    let scratch = home.0.to_string_lossy().into_owned();
    let env = |name: &str| (name == "LOCALAPPDATA").then(|| scratch.clone());

    // Discovery and the app callback both offer the scratch engine.
    let asked: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&asked);
    let compatible = move |path: &str| -> Result<(), String> {
        record.lock().unwrap().push(path.to_owned());
        Ok(())
    };
    // The control proves the stand-in is discoverable. The compatibility check never starts it.
    // SAFETY: the single test uses only its scratch folder and recording callbacks with the switch off.
    unsafe { std::env::remove_var(realengine::SWITCH) };
    let control =
        car_config::codex::discover_codex_exe(None, &compatible, None, false, false, &env, &config);
    unsafe { std::env::set_var(realengine::SWITCH, "1") };
    assert_eq!(Path::new(&control.unwrap()), exe);
    assert_eq!(asked.lock().unwrap().len(), 1);
    asked.lock().unwrap().clear();
    let running = || Some(vec![exe.to_string_lossy().into_owned()]);
    let chosen = car_config::codex::discover_codex_exe(
        None,
        &compatible,
        Some(&running),
        true,
        true,
        &env,
        &config,
    );
    let asked = asked.lock().unwrap().clone();
    assert!(
        asked.is_empty(),
        "discovery checked the guarded stand-in: {asked:?}"
    );
    assert!(
        chosen.is_err(),
        "discovery chose the guarded stand-in: {chosen:?}"
    );

    // An explicit path goes through the same guard.
    let named = exe.to_string_lossy();
    let explicit = car_config::codex::discover_codex_exe(
        Some(&named),
        &|_: &str| Ok(()),
        None,
        false,
        false,
        &env,
        &config,
    );
    assert!(explicit.is_err(), "{explicit:?}");

    // The process list leaves the Codex app and its engines out.
    let families = car_codex::pairing::inventory_families();
    let families: Vec<&str> = families.iter().map(String::as_str).collect();
    if let Ok(rows) = platform.processes_named(&["codex.exe", "chatgpt.exe", "codex"], &families) {
        for row in &rows {
            let text = car_machine::json::to_string(row, &car_machine::json::Options::new())
                .unwrap_or_default();
            let path = field(row, "path");
            let family = field(row, "family");
            assert!(
                !realengine::is_real_engine(&path) && !realengine::is_real_family(&family),
                "this PC's Codex is listed: {text}"
            );
        }
    }

    // A start of a build in the real folder is refused before any process is made (`last_started_flags` would hold
    // this start's flags had `CreateProcessW` been reached).
    let before = car_platform::spawn::last_started_flags();
    let flags =
        car_platform::spawn::CREATE_NEW_PROCESS_GROUP | car_platform::spawn::DETACHED_PROCESS;
    let spawn = car_platform::spawn::Spawn::new([format!(
        "{local}\\OpenAI\\Codex\\bin\\car-guard-none\\codex.exe"
    )])
    .with_flags(flags);
    let started = car_platform::spawn::SystemStarter.start_listed(&spawn);
    assert!(started.is_err());
    let after = car_platform::spawn::last_started_flags();
    assert_eq!(after, before, "the start reached CreateProcessW");
}
