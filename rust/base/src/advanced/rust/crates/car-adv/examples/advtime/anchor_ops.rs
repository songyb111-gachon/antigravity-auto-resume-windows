//! `an.pure`: window_anchor's pure functions (the local clock the C runtime's, as the reference's `time.localtime`);
//! `an`: its capability over scripted sessions, request processes, a told pair and the watcher's log.

use car_adv::engine::anchor;
use car_machine::json::{Map, Value};
use car_platform::localclock::Crt;

use std::sync::{Arc, Mutex};

use car_adv::capabilities::Raised;
use car_adv::engine::anchor::{Communicate, RequestBackend, UsageSession, WindowAnchor};
use car_policy::plug::{Errand, Guarded, HookFailed};

use crate::common::{Case, Script, error, f64_of, get, list, lock, object, text};
use crate::wake_ops::{StandView, shown_tick};

fn int_or_null(found: Option<i64>) -> Value {
    found.map_or(Value::Null, |n| Value::Int(n.into()))
}

/// What `printed` was handed as: a text, or `{"hex": bytes}` decoded as the reference decodes bytes ("replace").
fn printed(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let hex = text(get(map, "hex"));
            let bytes: Vec<u8> = (0..hex.len() / 2)
                .filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
                .collect();
            String::from_utf8_lossy(&bytes).into_owned()
        }
        other => text(other),
    }
}

fn pure(name: &str, arguments: &[Value]) -> Result<Value, String> {
    let at = |index: usize| arguments.get(index).cloned().unwrap_or(Value::Null);
    let now = |index: usize| f64_of(&at(index)).ok_or_else(|| "TypeError".to_owned());
    let fail = |class: &str| class.to_owned();
    Ok(match name {
        "encode_time" => int_or_null(anchor::encode_time(&at(0), &at(1))),
        "decode_time" => int_or_null(anchor::decode_time(&at(0))),
        "clock_text" => Value::Str(anchor::clock_text(&at(0)).as_str().into()),
        "picked" => Value::Array(
            anchor::picked(&at(0))
                .into_iter()
                .map(|n| Value::Int(n.into()))
                .collect(),
        ),
        "after_reset_on" => Value::Bool(anchor::after_reset_on(&at(0))),
        "midnight" => Value::Int(anchor::midnight(now(0)?, &Crt).map_err(fail)?.into()),
        "occurrence" => {
            let days = car_adv_store::state::py::small(&at(1)).unwrap_or(0);
            let minute = car_adv_store::state::py::small(&at(2)).unwrap_or(0);
            Value::Int(
                anchor::occurrence(now(0)?, days, minute, &Crt)
                    .map_err(fail)?
                    .into(),
            )
        }
        "slot_due" => int_or_null(anchor::slot_due(&at(0), now(1)?, &at(2), &Crt).map_err(fail)?),
        "reset_due" => {
            int_or_null(anchor::reset_due(&at(0), now(1)?, &at(2), &at(3)).map_err(fail)?)
        }
        "next_due" => int_or_null(
            anchor::next_due(&at(0), now(1)?, &at(2), &at(3), &at(4), &Crt).map_err(fail)?,
        ),
        "windows_of" => {
            let (five, weekly) = anchor::windows_of(&at(0)).map_err(fail)?;
            Value::Array(vec![
                five.unwrap_or(Value::Null),
                weekly.unwrap_or(Value::Null),
            ])
        }
        "running_reset" => int_or_null(anchor::running_reset(&at(0), now(1)?).map_err(fail)?),
        "judge" => Value::Str(anchor::judge(&at(0), &at(1)).map_err(fail)?.into()),
        "signed_in" => anchor::signed_in(&at(0)).map_or(Value::Null, Value::Bool),
        "tokens_of" => {
            let [input, cached, output] = anchor::tokens_of(&printed(&at(0)));
            object(vec![
                ("input", int_or_null(input)),
                ("cached", int_or_null(cached)),
                ("output", int_or_null(output)),
            ])
        }
        "thread_started" => Value::Bool(anchor::thread_started(&printed(&at(0)))),
        "refused" => Value::Bool(anchor::refused(&printed(&at(0)))),
        "toml_key" => Value::Str(anchor::toml_key(&at(0)).as_str().into()),
        "servers_off" => anchor::servers_off(&list(&at(0)))
            .map_or(Value::Null, |text| Value::Str(text.as_str().into())),
        "tokens_said" => Value::Str(anchor::tokens_said(&at(0)).as_str().into()),
        "hhmm" => Value::Str(anchor::hhmm(now(0)?, &Crt).map_err(fail)?.as_str().into()),
        other => return Err(format!("unknown function {other}")),
    })
}

pub fn answer(op: &str, case: &Map) -> Option<Result<Value, String>> {
    match op {
        "an.pure" => Some(pure(
            &text(get(case, "name")),
            &list(get(case, "arguments")),
        )),
        "an.toml" => {
            let home = std::path::Path::new(&text(get(case, "home"))).join("codex");
            let home = home.to_string_lossy().into_owned();
            Some(Ok(object(vec![
                (
                    "servers",
                    Value::Array(
                        anchor::declared_servers(&home)
                            .iter()
                            .map(|name| Value::Str(name.as_str().into()))
                            .collect(),
                    ),
                ),
                ("unreadable", Value::Bool(anchor::config_unreadable(&home))),
            ])))
        }
        "an" => Some(Ok(capability(case))),
        "an.view" => Some(Ok(view(case))),
        _ => None,
    }
}

struct StandSession(Arc<Script>);

impl UsageSession for StandSession {
    fn call(&mut self, method: &str, _params: &Value) -> Result<Value, Raised> {
        self.0
            .answer(&format!("call:{method}"), Value::Null, vec![])
    }
}

struct StandBackend {
    python: String,
    child: String,
    home: std::path::PathBuf,
    code: String,
}

impl RequestBackend for StandBackend {
    fn argv(&self) -> Vec<String> {
        vec![self.python.clone(), "-c".into(), self.child.clone()]
    }
    fn environment(&self) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
        let mut found: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
            .filter(|(name, _)| {
                let name = name.to_string_lossy().to_uppercase();
                ![
                    "CODEX_HOME",
                    "ADVTIME_ARGV",
                    "ADVTIME_OUT",
                    "ADVTIME_ERR",
                    "ADVTIME_CODE",
                ]
                .contains(&name.as_str())
            })
            .collect();
        let path = |name: &str| self.home.join(name).into_os_string();
        found.push(("CODEX_HOME".into(), path("codex")));
        found.push(("ADVTIME_ARGV".into(), path("argv.txt")));
        found.push(("ADVTIME_OUT".into(), path("out.txt")));
        found.push(("ADVTIME_ERR".into(), path("err.txt")));
        found.push(("ADVTIME_CODE".into(), self.code.clone().into()));
        found
    }
}

/// The diff starts its own Python, not a signed Codex engine. Keep the real file hold and the real-engine
/// guard, checking the interpreter against the driver's digest where the ACL calls for another look.
fn python_start(digest: String) -> anchor::Start {
    use car_platform::spawn::{Spawn, Stream, SystemStarter};
    Box::new(move |backend, folder, plain| {
        let spawn = Spawn::new(anchor::argv_for(backend, plain))
            .with_env(backend.environment())
            .with_cwd(folder)
            .with_streams(Stream::Null, Stream::Piped, Stream::Piped);
        let program = spawn.argv().first().ok_or(Raised::new("OSError"))?;
        let _held = car_platform::engine::held(program, true, &|path| {
            std::fs::read(path).is_ok_and(|bytes| car_platform::paths::sha256_hex(&bytes) == digest)
        })
        .map_err(|_| Raised::new("OSError"))?;
        let child = SystemStarter
            .start_listed_guarded(&spawn, true)
            .map_err(|_| Raised::new("OSError"))?;
        Ok(Box::new(Python(Some(child))))
    })
}

struct Python(Option<car_platform::spawn::Child>);

impl Communicate for Python {
    fn communicate(&mut self, timeout: f64) -> Result<(i64, Vec<u8>, Vec<u8>), bool> {
        // The scripted child prints just the fixture's short reply on each pipe.
        let limit = std::time::Duration::from_secs_f64(timeout);
        self.0
            .as_mut()
            .ok_or(false)?
            .wait_timeout(limit)
            .map_err(|_| false)?
            .ok_or(true)?;
        let output = self
            .0
            .take()
            .ok_or(false)?
            .wait_with_output()
            .map_err(|_| false)?;
        Ok((
            i64::from(output.status.code().ok_or(false)?),
            output.stdout,
            output.stderr,
        ))
    }

    fn kill(&mut self) -> bool {
        self.0.as_mut().is_some_and(|child| child.kill().is_ok())
    }
}

/// A request a case scripts in place of the process (`asked`: its exit code, what it printed and its errors) - the Rust
/// tests' own (seat fix72), so no child is started; the reference's diffs never set it.
struct Asked(i64, Vec<u8>, Vec<u8>);

impl Communicate for Asked {
    fn communicate(&mut self, _timeout: f64) -> Result<(i64, Vec<u8>, Vec<u8>), bool> {
        Ok((self.0, self.1.clone(), self.2.clone()))
    }
    fn kill(&mut self) -> bool {
        true
    }
}

/// `core` (seat fix72, #72): core's own store in the case's home, recovery on - its errand guard is the case's guard,
/// and a `claim` step is core's claim of a record of the plug's own, the plug's ledger asked on core's connection.
fn core_store(made: &Case) -> car_store::Store {
    let store = car_store::Store::open(
        std::path::Path::new(&made.paths.state_dir),
        Arc::new(car_control::host::Probe),
    )
    .expect("core's store in the case's home");
    store
        .set_enabled(true, *lock(&made.clock))
        .expect("recovery on");
    store
}

fn claimed(found: car_store::Result<car_store::plugclaims::Claimed>) -> Value {
    let word =
        |found: Option<String>| found.map_or(Value::Null, |word| Value::Str(word.as_str().into()));
    match found {
        Ok((claimed, gate, reason)) => {
            Value::Array(vec![Value::Bool(claimed), word(gate), word(reason)])
        }
        Err(_) => object(vec![("error", Value::Str("StoreError".into()))]),
    }
}

fn capability(case: &Map) -> Value {
    let made = Case::new(case);
    let core = matches!(get(case, "core"), Value::Bool(true)).then(|| core_store(&made));
    let mut plug: Option<Guarded> = None;
    let home = std::path::PathBuf::from(text(get(case, "home")));
    let script = Arc::new(Script::new(get(case, "script"), made.log.clone()));
    let permits = Mutex::new(match get(case, "permitted") {
        Value::Array(items) if !items.is_empty() => items.clone(),
        _ => vec![Value::Bool(true)],
    });
    let session_log = made.log.clone();
    let session_raise = matches!(get(case, "session_raise"), Value::Bool(true));
    let sessions = script.clone();
    let backend_log = made.log.clone();
    let backend_raise = matches!(get(case, "backend_raise"), Value::Bool(true));
    let python = text(get(case, "python"));
    let child = text(get(case, "child"));
    let code = match get(case, "code") {
        Value::Int(number) => number.to_string(),
        _ => "0".to_owned(),
    };
    let backend_home = home.clone();
    let begin_log = made.log.clone();
    let begin_runs = !matches!(get(case, "begin_runs"), Value::Bool(false));
    let told_home = home.join("codex").to_string_lossy().into_owned();
    let told = !matches!(get(case, "told"), Value::Bool(false));
    let line_log = made.log.clone();
    let anchor_code = WindowAnchor::new(
        made.paths.clone(),
        Some(Box::new(move || {
            lock(&session_log).push(Value::Array(vec![Value::Str("session".into())]));
            if session_raise {
                return Err(Raised::new("RuntimeError"));
            }
            Ok(Box::new(StandSession(sessions.clone())) as Box<dyn UsageSession>)
        })),
        Box::new(move || told.then(|| ("codex.exe".to_owned(), told_home.clone()))),
        Box::new(move || {
            lock(&backend_log).push(Value::Array(vec![Value::Str("backend".into())]));
            if backend_raise {
                return Err(Raised::new("RuntimeError"));
            }
            Ok(Box::new(StandBackend {
                python: python.clone(),
                child: child.clone(),
                home: backend_home.clone(),
                code: code.clone(),
            }) as Box<dyn RequestBackend>)
        }),
        Box::new(move |target| {
            lock(&begin_log).push(Value::Array(vec![Value::Str("begin".into())]));
            if begin_runs {
                target();
            }
            Ok(())
        }),
        Box::new(move |line: &str| {
            lock(&line_log).push(Value::Array(vec![
                Value::Str("log".into()),
                Value::Str(line.into()),
            ]));
            Ok(())
        }),
        Box::new(Crt),
    );
    let anchor_code = match get(case, "asked") {
        Value::Object(asked) => {
            let code = match get(asked, "code") {
                Value::Int(number) => number.as_i64().unwrap_or(0),
                _ => 0,
            };
            let out = text(get(asked, "out")).into_bytes();
            let err = text(get(asked, "err")).into_bytes();
            anchor_code.starting_with(Box::new(move |_, _, _| {
                Ok(Box::new(Asked(code, out.clone(), err.clone())) as Box<dyn Communicate>)
            }))
        }
        _ if case.contains_key("python_digest") => {
            anchor_code.starting_with(python_start(text(get(case, "python_digest"))))
        }
        _ => anchor_code,
    };
    if !matches!(get(case, "bind"), Value::Bool(false)) {
        anchor_code.bind_to(made.bound());
    }
    let view = StandView::new(get(case, "view"), made.log.clone());
    let mut answers = Vec::new();
    let mut errand: Option<Box<dyn Errand>> = None;
    for step in list(get(case, "steps")) {
        let step = list(&step);
        if made.common(&step) {
            answers.push(Value::Null);
            continue;
        }
        let answer = match text(step.first().unwrap_or(&Value::Null)).as_str() {
            "claim" => match &core {
                None => object(vec![("error", Value::Str("AttributeError".into()))]),
                Some(store) => {
                    let ledger = plug.get_or_insert_with(|| {
                        let clock = made.clock.clone();
                        Guarded::new(Box::new(crate::gil::plug_with(
                            std::path::Path::new(&text(get(case, "home"))),
                            Arc::new(move || *lock(&clock)),
                        )))
                    });
                    let mut record = Map::new();
                    record.insert(
                        "record_id".into(),
                        step.get(1).cloned().unwrap_or(Value::Null),
                    );
                    record.insert(
                        "thread_id".into(),
                        step.get(2).cloned().unwrap_or(Value::Null),
                    );
                    claimed(store.reserve_record(&record, *lock(&made.clock), ledger, None))
                }
            },
            "enabled" => match &core {
                None => object(vec![("error", Value::Str("AttributeError".into()))]),
                Some(store) => match store.set_enabled(
                    matches!(step.get(1), Some(Value::Bool(true))),
                    *lock(&made.clock),
                ) {
                    Ok(()) => Value::Null,
                    Err(_) => object(vec![("error", Value::Str("StoreError".into()))]),
                },
            },
            "tick" => shown_tick(anchor_code.ticked(), &mut errand),
            "run" => match &errand {
                None => Value::Str("none".into()),
                Some(errand) => {
                    let log = made.log.clone();
                    let mut guards = |body: &mut dyn FnMut(bool) -> Value| {
                        if let Some(store) = &core {
                            let log = log.clone();
                            return store
                                .errand_guard(None, |permitted| {
                                    lock(&log).push(Value::Array(vec![
                                        Value::Str("guard".into()),
                                        Value::Bool(permitted),
                                    ]));
                                    body(permitted)
                                })
                                .map_err(|_| HookFailed);
                        }
                        let permitted = {
                            let mut held = lock(&permits);
                            if held.len() > 1 {
                                held.remove(0)
                            } else {
                                held[0].clone()
                            }
                        };
                        lock(&log).push(Value::Array(vec![
                            Value::Str("guard".into()),
                            permitted.clone(),
                        ]));
                        Ok(body(matches!(permitted, Value::Bool(true))))
                    };
                    match errand.run(&view, &mut guards) {
                        Ok(value) => value,
                        Err(_) => error(&Raised::new("raised")),
                    }
                }
            },
            other => object(vec![("unknown", Value::Str(other.into()))]),
        };
        answers.push(answer);
    }
    made.close();
    object(vec![
        ("answers", Value::Array(answers)),
        ("log", made.log()),
    ])
}

fn view(case: &Map) -> Value {
    let made = Case::new(case);
    let armed = text(get(case, "state")) == "armed";
    let now = *lock(&made.clock);
    let state = &made.held.state;
    let stamped = |option: car_adv_machine::vocabulary::OptionKey| {
        state
            .stamped(
                &Value::Str(anchor::CAPABILITY.into()),
                &Value::Str(option.as_str().into()),
            )
            .ok()
    };
    let found = car_adv_control::surfaces::anchor_view::view(armed, &stamped, now);
    made.close();
    found
}
