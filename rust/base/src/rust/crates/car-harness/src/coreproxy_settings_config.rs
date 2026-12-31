//! The config module of the core proxy's settings area (seat coreproxy-settings): car-config's `Paths` and the three
//! settings loaders over it, asked as `config.*` names of `coreproxy.settings.call`.
//!
//! A `Paths` holds nothing here across requests: the Python object's own attributes (its fields as text) come with every
//! call, and the Rust `Paths` is rebuilt from them - so a test that moves `paths.state_dir` moves what Rust reads, and
//! no copy of the home's files is kept. The environment the reference reads (`os.environ`) comes as a map of the
//! variables it reads, and the working folder as `cwd`, because this process's is not the test's.

use std::path::PathBuf;

use car_config::paths::EnsureError;
use car_config::{Os, Paths, codex};
use car_machine::json::{Map, Str, Value};
use car_policy::settings::config::{self as loaders, ConfigFailure, Home};

use crate::coreproxy_settings::{OS, of_py, raise, raise_class, text};

fn os_here(cwd: &str) -> Os {
    Os {
        cwd: cwd.to_owned(),
        long_paths: false,
        links: crate::links::for_config(),
    }
}

/// The environment variables the request names, as the closure car-config reads them through.
fn env_of(map: Option<&Value>) -> impl Fn(&str) -> Option<String> {
    let map = match map {
        Some(Value::Object(found)) => found.clone(),
        _ => Map::new(),
    };
    move |name: &str| match map.get(name) {
        Some(Value::Str(found)) => found.as_str().map(str::to_owned),
        _ => None,
    }
}

fn as_map(value: Option<&Value>) -> Map {
    match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    }
}

fn fields_of(paths: &Paths) -> Value {
    let mut map = Map::new();
    for (name, value) in [
        ("home", &paths.home),
        ("state_dir", &paths.state_dir),
        ("logs_dir", &paths.logs_dir),
        ("settings_file", &paths.settings_file),
        ("compat_report_file", &paths.compat_report_file),
        ("compat_cache_file", &paths.compat_cache_file),
        ("failure_seen_file", &paths.failure_seen_file),
        ("status_file", &paths.status_file),
        ("self_check_file", &paths.self_check_file),
        ("split_chains_file", &paths.split_chains_file),
        ("codex_layout_file", &paths.codex_layout_file),
        ("power_action_file", &paths.power_action_file),
        ("once_words_file", &paths.once_words_file),
        ("edition_left_file", &paths.edition_left_file),
        ("advanced_dir", &paths.advanced_dir),
        ("accounts_dir", &paths.accounts_dir),
        ("log_file", &paths.log_file),
        ("error_log", &paths.error_log),
        ("codex_start_log", &paths.codex_start_log),
        ("entry_script", &paths.entry_script),
        ("icon_file", &paths.icon_file),
    ] {
        map.insert(Str::from(name), Value::from(value.as_str()));
    }
    Value::Object(map)
}

/// A `Paths` as the Python object stands now: built over its home, then every field as the object holds it.
pub(crate) fn paths_from(fields: &Map, cwd: &str) -> Result<Paths, &'static str> {
    let no_env = |_: &str| None;
    let home = text(fields.get("home"));
    let mut paths = Paths::new(Some(home), home, &no_env, os_here(cwd))?;
    let held = |name: &str| text(fields.get(name)).to_owned();
    paths.home = held("home");
    paths.state_dir = held("state_dir");
    paths.logs_dir = held("logs_dir");
    paths.settings_file = held("settings_file");
    paths.compat_report_file = held("compat_report_file");
    paths.compat_cache_file = held("compat_cache_file");
    paths.failure_seen_file = held("failure_seen_file");
    paths.status_file = held("status_file");
    paths.self_check_file = held("self_check_file");
    paths.split_chains_file = held("split_chains_file");
    paths.codex_layout_file = held("codex_layout_file");
    paths.power_action_file = held("power_action_file");
    paths.once_words_file = held("once_words_file");
    paths.edition_left_file = held("edition_left_file");
    paths.advanced_dir = held("advanced_dir");
    paths.accounts_dir = held("accounts_dir");
    paths.log_file = held("log_file");
    paths.error_log = held("error_log");
    paths.codex_start_log = held("codex_start_log");
    paths.entry_script = held("entry_script");
    paths.icon_file = held("icon_file");
    Ok(paths)
}

fn ensure_failure(error: &EnsureError) -> Value {
    match error {
        EnsureError::Config(refused) => raise("ConfigError", &refused.0, Vec::new()),
        EnsureError::Os { class, .. } => raise_class(class),
    }
}

/// The home the three loaders ask: its settings file, and `ensure()`.
struct Held(Paths);

impl Home for Held {
    fn settings_file(&self) -> PathBuf {
        PathBuf::from(&self.0.settings_file)
    }

    fn ensure(&self) -> Result<(), ConfigFailure> {
        self.0.ensure().map_err(|raised| match raised {
            EnsureError::Config(refused) => ConfigFailure::ConfigError(Str::from(refused.0)),
            EnsureError::Os { class, .. } => ConfigFailure::Raised(class),
        })
    }
}

fn of_loader(found: Result<Map, ConfigFailure>) -> Value {
    match found {
        Ok(values) => Value::Object(values),
        Err(ConfigFailure::ConfigError(text)) => {
            raise("ConfigError", text.as_str().unwrap_or_default(), Vec::new())
        }
        Err(ConfigFailure::Raised(class)) => raise_class(class),
    }
}

fn strings(items: Vec<String>) -> Value {
    Value::Array(items.into_iter().map(Value::from).collect())
}

/// `config.*`: None where the name is not this module's.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    let arg = |index: usize| args.get(index).unwrap_or(&car_machine::json::NULL);
    let cwd = |index: usize| text(args.get(index)).to_owned();
    let rest = name.strip_prefix("config.")?;
    // The Paths methods: [fields, ..., cwd]
    let with_paths = |last: usize, run: &dyn Fn(&Paths) -> Value| -> Value {
        match paths_from(&as_map(args.first()), &cwd(last)) {
            Ok(paths) => run(&paths),
            Err(class) => raise_class(class),
        }
    };
    Some(match rest {
        "paths" => {
            // [home|null, project_root, env, cwd]
            let env = env_of(args.get(2));
            let home = match arg(0) {
                Value::Str(found) => found.as_str(),
                _ => None,
            };
            match Paths::new(home, text(args.get(1)), &env, os_here(&cwd(3))) {
                Ok(paths) => fields_of(&paths),
                Err(class) => raise_class(class),
            }
        }
        "confined" => with_paths(2, &|paths| Value::Bool(paths.confined(text(args.get(1))))),
        "ensure" => with_paths(1, &|paths| match paths.ensure() {
            Ok(()) => Value::Null,
            Err(error) => ensure_failure(&error),
        }),
        "owns" => with_paths(2, &|paths| Value::Bool(paths.owns(text(args.get(1))))),
        "claim_home" => with_paths(1, &|paths| Value::Bool(paths.claim_home())),
        "owns_home" => with_paths(1, &|paths| of_py(paths.owns_home().map(Value::Bool))),
        "owned_state_files" => with_paths(1, &|paths| strings(paths.owned_state_files())),
        "owned_advanced_files" => with_paths(1, &|paths| strings(paths.owned_advanced_files())),
        "owned_account_files" => with_paths(1, &|paths| strings(paths.owned_account_files())),
        "owned_account_dirs" => with_paths(1, &|paths| strings(paths.owned_account_dirs())),
        "owned_log_files" => with_paths(1, &|paths| strings(paths.owned_log_files())),
        "is_link" => Value::Bool(car_config::paths::is_link(text(args.first()))),
        "installed_home" => {
            car_config::paths::installed_home(text(args.first())).map_or(Value::Null, Value::from)
        }
        "load_settings" | "save_settings" | "update_settings" => {
            // [fields, argument, cwd]
            match paths_from(&as_map(args.first()), &cwd(2)) {
                Err(class) => raise_class(class),
                Ok(paths) => {
                    let home = Held(paths);
                    of_loader(match rest {
                        "load_settings" => loaders::load_settings(&OS, &home),
                        "save_settings" => loaders::save_settings(&OS, &home, arg(1)),
                        _ => loaders::update_settings(&OS, &home, arg(1)),
                    })
                }
            }
        }
        "read_version" => match codex::read_version(text(args.first())) {
            Ok(found) => Value::from(found),
            Err(refused) => raise("ConfigError", &refused.0, Vec::new()),
        },
        "codex_home" => {
            // [env, cwd]
            let env = env_of(args.first());
            match codex::codex_home(&env, &os_here(&cwd(1))) {
                Ok(found) => Value::from(found),
                Err(class) => raise_class(class),
            }
        }
        "codex_bin_dir" => {
            let env = env_of(args.first());
            match codex::codex_bin_dir(&env) {
                Ok(found) => Value::from(found),
                Err(refused) => raise("ConfigError", &refused.0, Vec::new()),
            }
        }
        "candidate_codex_exes" => {
            let env = env_of(args.first());
            match codex::candidate_codex_exes(&env, &os_here(&cwd(1))) {
                Ok(found) => strings(found),
                Err(refused) => raise("ConfigError", &refused.0, Vec::new()),
            }
        }
        "version" => {
            // [project_root, forget]: the sentence to log (once per process), and the version
            if matches!(arg(1), Value::Bool(true)) {
                codex::reset_warnings();
            }
            let mut told: Option<String> = None;
            let found = codex::version(text(args.first()), &mut |sentence: &str| {
                told = Some(sentence.to_owned());
            });
            let mut map = Map::new();
            map.insert(Str::new("version"), Value::from(found));
            map.insert(Str::new("warning"), told.map_or(Value::Null, Value::from));
            Value::Object(map)
        }
        _ => return None,
    })
}
