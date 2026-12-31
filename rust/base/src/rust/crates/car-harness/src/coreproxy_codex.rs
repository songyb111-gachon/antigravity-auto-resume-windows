//! The core proxy's codex area (seat cpcodex, TESTS-RUST-DESIGN 8 row 3b): the Python `LocalSource` and `ChainMemory` a
//! test builds under CODEX_AR_CORE=rust are car-codex's own, held here across requests, and the reader's and the
//! classifier's pure functions are car-codex's and car-policy's (tests/rustdiff/coreproxy/codex.py and classify.py are
//! the Python side).
//!
//! * `coreproxy.codex.chains_open` {handle, path, writable}: `ChainMemory(path, writable=...)`, kept under `handle`.
//! * `coreproxy.codex.chains` {handle, method, home, thread_id, chain}: its `get` or `extend`, a list of ids.
//! * `coreproxy.codex.open` {session, home, chains}: `LocalSource(home, chains=<the memory of handle chains>)`; the
//!   reply is `{"home": <the home resolved>}` or `{"raised", "message"}`.
//! * `coreproxy.codex.elsewhere` {session, from, home}: `elsewhere(home)` of the source `from`, kept as `session`.
//! * `coreproxy.codex.call` {session, method, args, kwargs, kinds, widened}: one `LocalSource` method, named as the
//!   Python's, after the source's plug sets are made the Python object's at that moment (`session_kinds`, `widened`):
//!   answered as `codex::run` answers the reference's runner (the value, or `{"raised", "message"}`).
//! * `coreproxy.codex.fn` {method, args}: one pure function, by its `leaves.batch` name (`codex.detect`,
//!   `failures.shape`, ...): the value, or `{"raised": class, "message": ""}`.
//! * `coreproxy.codex.drop` {sessions, handles}: the Python objects let go.
//!
//! The mutation switch (`coreproxy_store::FAULT`): `codex.open`, `codex.call.<method>`, `codex.chains.<method>` or
//! `codex.fn.<name>` changes that answer as `coreproxy_store::fault` does. Read here only: this crate is the dev-only
//! harness, never shipped.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

use car_codex::chains::ChainMemory;
use car_codex::errors::Error;
use car_codex::source::LocalSource;
use car_machine::json::{Map, Value};
use car_policy::settings::os::Os;

use crate::coreproxy_store::{FAULT, fault};
use crate::leaves::Args;
use crate::policy::PlatformOs;

thread_local! {
    static SOURCES: RefCell<HashMap<i64, LocalSource>> = RefCell::new(HashMap::new());
    static MEMORIES: RefCell<HashMap<i64, Arc<Mutex<ChainMemory>>>> = RefCell::new(HashMap::new());
}

/// `body` of the `LocalSource` a Python object of this process holds (its `_coreproxy_session`), or of none where that
/// session is not open: what another area hands car-control for the labels (seat watchproxy, coreproxy_control.rs).
pub(crate) fn with_source<R>(session: i64, body: impl FnOnce(Option<&LocalSource>) -> R) -> R {
    SOURCES.with(|sources| body(sources.borrow().get(&session)))
}

fn number(request: &Map, name: &str) -> i64 {
    match request.get(name) {
        Some(Value::Int(found)) => found.as_i64().unwrap_or(0),
        _ => 0,
    }
}

fn text<'a>(request: &'a Map, name: &str) -> Option<&'a str> {
    match request.get(name) {
        Some(Value::Str(found)) => found.as_str(),
        _ => None,
    }
}

fn words(value: Option<&Value>) -> BTreeSet<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|each| match each {
                Value::Str(found) => found.as_str().map(str::to_owned),
                _ => None,
            })
            .collect(),
        _ => BTreeSet::new(),
    }
}

fn platform() -> Arc<dyn Os + Send + Sync> {
    Arc::new(PlatformOs)
}

fn raise(class: &str, message: &str) -> Value {
    crate::object([
        ("raised", Value::from(class)),
        ("message", Value::from(message)),
    ])
}

/// A reader's refusal as the reference raises it: the class, and the sentence of a `SourceError`.
fn raised(error: &Error) -> Value {
    match error {
        Error::Source(refused) => raise(error.class(), &refused.0),
        _ => raise(error.class(), ""),
    }
}

fn chains_open(request: &Map) -> Value {
    let path = text(request, "path").map(Path::new);
    let writable = !matches!(request.get("writable"), Some(Value::Bool(false)));
    let memory = Arc::new(Mutex::new(ChainMemory::new(path, writable)));
    MEMORIES.with(|memories| {
        memories
            .borrow_mut()
            .insert(number(request, "handle"), memory)
    });
    Value::Null
}

fn memory_of(handle: i64) -> Option<Arc<Mutex<ChainMemory>>> {
    MEMORIES.with(|memories| memories.borrow().get(&handle).cloned())
}

fn chains(method: &str, request: &Map) -> Value {
    let Some(memory) = memory_of(number(request, "handle")) else {
        return raise("LookupError", "no chain memory");
    };
    let os = PlatformOs;
    let mut held = memory
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let home = text(request, "home").unwrap_or_default();
    let thread = text(request, "thread_id").unwrap_or_default();
    let found = match method {
        "get" => held.get(&os, home, thread),
        "extend" => {
            let ordered: Vec<String> = match request.get("chain") {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(|each| match each {
                        Value::Str(found) => found.as_str().map(str::to_owned),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            held.extend(&os, home, thread, &ordered)
        }
        _ => return crate::rejected("this call is not ported", crate::NOT_PORTED),
    };
    match found {
        Ok(ids) => Value::Array(ids.iter().map(|each| Value::from(each.as_str())).collect()),
        Err(class) => raise(class, ""),
    }
}

fn opened(session: i64, made: Result<LocalSource, Error>) -> Value {
    match made {
        Ok(source) => {
            let home = Value::from(source.home.as_str());
            SOURCES.with(|sources| sources.borrow_mut().insert(session, source));
            crate::object([("home", home)])
        }
        Err(error) => raised(&error),
    }
}

fn open(request: &Map) -> Value {
    let Some(home) = text(request, "home") else {
        return raise("TypeError", "home is required");
    };
    let chains = match request.get("chains") {
        Some(Value::Int(found)) => match found.as_i64().and_then(memory_of) {
            Some(memory) => Some(memory),
            None => return raise("LookupError", "no chain memory"),
        },
        _ => None,
    };
    opened(
        number(request, "session"),
        LocalSource::new(platform(), home, chains),
    )
}

fn elsewhere(request: &Map) -> Value {
    let Some(home) = text(request, "home") else {
        return raise("TypeError", "home is required");
    };
    let made = SOURCES.with(|sources| {
        sources
            .borrow()
            .get(&number(request, "from"))
            .map(|source| source.elsewhere(home))
    });
    match made {
        Some(made) => opened(number(request, "session"), made),
        None => raise("LookupError", "no source"),
    }
}

fn call(method: &str, request: &Map) -> Value {
    let no_args = Vec::new();
    let args = match request.get("args") {
        Some(Value::Array(items)) => items,
        _ => &no_args,
    };
    let no_keywords = Map::new();
    let keywords = match request.get("kwargs") {
        Some(Value::Object(map)) => map,
        _ => &no_keywords,
    };
    SOURCES.with(|sources| {
        let mut sources = sources.borrow_mut();
        let Some(source) = sources.get_mut(&number(request, "session")) else {
            return raise("LookupError", "no source");
        };
        source.session_kinds = words(request.get("kinds"));
        source.widened = words(request.get("widened"));
        match crate::codex::run(source, method, args, keywords) {
            Ok(value) => value,
            Err(Error::Python("NotPorted")) => {
                crate::rejected("this call is not ported", crate::NOT_PORTED)
            }
            Err(error) => raised(&error),
        }
    })
}

/// One pure function by its `leaves.batch` name: car-codex's readers (`codex::case`), car-policy's classifier
/// (`classify::case`) and the compatibility model (`coreproxy_codex_compat::case`), and no other.
fn function(name: &str, request: &Map) -> Value {
    let no_args = Vec::new();
    let args = match request.get("args") {
        Some(Value::Array(items)) => items,
        _ => &no_args,
    };
    let args = Args(args);
    if name.starts_with("compat.") {
        return crate::coreproxy_codex_compat::case(name, &args)
            .unwrap_or_else(|| crate::rejected("this call is not ported", crate::NOT_PORTED));
    }
    let found = if name.starts_with("failures.") || name.starts_with("reasons.") {
        crate::classify::case(name, &args)
    } else {
        crate::codex::case(name, &args)
    };
    match found {
        Some(Ok(value)) => value,
        Some(Err(class)) => raise(class, ""),
        None => crate::rejected("this call is not ported", crate::NOT_PORTED),
    }
}

fn drop_held(request: &Map) -> Value {
    let keys = |name: &str| -> Vec<i64> {
        match request.get(name) {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(|each| match each {
                    Value::Int(found) => found.as_i64(),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    };
    SOURCES.with(|sources| {
        let mut sources = sources.borrow_mut();
        for key in keys("sessions") {
            sources.remove(&key);
        }
    });
    MEMORIES.with(|memories| {
        let mut memories = memories.borrow_mut();
        for key in keys("handles") {
            memories.remove(&key);
        }
    });
    Value::Null
}

/// The name the mutation switch knows an answer by (`codex.open`, `codex.call.latest`, `codex.fn.failures.shape`).
pub fn fault_name(op: &str, method: &str) -> String {
    if method.is_empty() {
        format!("codex.{op}")
    } else {
        format!("codex.{op}.{method}")
    }
}

/// `coreproxy.codex.<op>`.
pub fn answer(op: &str, request: &Map) -> Value {
    let method = text(request, "method").unwrap_or_default().to_owned();
    let found = match op {
        "chains_open" => return chains_open(request),
        "drop" => return drop_held(request),
        "chains" => chains(&method, request),
        "open" => open(request),
        "elsewhere" => elsewhere(request),
        "call" => call(&method, request),
        "fn" => function(&method, request),
        _ => return crate::rejected("this call is not ported", crate::NOT_PORTED),
    };
    let named = fault_name(if op == "elsewhere" { "open" } else { op }, &method);
    if std::env::var(FAULT).is_ok_and(|wanted| wanted == named) {
        fault(found)
    } else {
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_machine::json::Str;

    fn request(pairs: Vec<(&str, Value)>) -> Map {
        let mut map = Map::new();
        for (key, value) in pairs {
            map.insert(Str::from(key), value);
        }
        map
    }

    #[test]
    fn a_pure_function_is_the_crate_s_and_an_unknown_one_is_not_ported() {
        let classified = answer(
            "fn",
            &request(vec![
                ("method", Value::from("failures.classify")),
                ("args", Value::Array(vec![Value::Null, Value::Null])),
            ]),
        );
        assert_eq!(classified, Value::from("unknown"));
        let unknown = answer(
            "fn",
            &request(vec![("method", Value::from("codex.nothing"))]),
        );
        assert!(matches!(&unknown, Value::Object(map) if map.contains_key("error_code")));
    }

    #[test]
    fn the_fault_names_say_the_op_and_the_method() {
        assert_eq!(fault_name("call", "latest"), "codex.call.latest");
        assert_eq!(fault_name("open", ""), "codex.open");
    }
}
