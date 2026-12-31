//! advserve's `p5e` calls of the Stop hook (seat proxy5e; advproxy `proxy5e_hook.py`): its format, its handler and its
//! declaration, car-adv's `hook::format`, `hook::handler` and `control::hookplugin`.
//!
//! A format the test made crosses as its fields and is held here as car-adv's `HookFormat` (its words kept for the life
//! of this process, one copy per distinct format). The handler's hands are asked on the call's second pipe ([`Side`],
//! proxy5e_side.py): the handler's worker asks from a thread of its own while this thread waits out the budget, and the
//! two cross as the reference's threads do. The declaration's one write and one removal are car-adv's `Real` unless the
//! test replaced `WRITER` / `REMOVER`, which are asked then.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv_control::control::hookplugin;
use car_adv_control::control::hookplugin::{Files, Real};
use car_adv_hook::hook::format;
use car_adv_hook::hook::format::HookFormat;
use car_adv_hook::hook::handler;
use car_adv_hook::hook::handler::{Budget, Hands};
use car_adv_machine::vocabulary::HookOutcome;
use car_machine::json::{Map, Options, Str, Value, from_str, to_string};

use crate::wire::{field, word};
use crate::{Fault, float, integer, list, object};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

fn text_of(value: &Value) -> String {
    word(value).unwrap_or_default().to_owned()
}

fn ask(line: &Value, name: &str, fields: Vec<(&str, Value)>) -> Result<Value, Fault> {
    let mut all = vec![
        ("session", field(line, "asker").clone()),
        ("name", crate::wire::text(name)),
    ];
    all.extend(fields);
    crate::wire::ask("p5e", all).map_err(|raised| Fault::class(&raised.class))
}

// ------------------------------------------------------------------ the call's second pipe

/// The call's second pipe (proxy5e_side.py): one JSON line each way per ask, asked from any thread, one at a time.
pub struct Side {
    io: Mutex<Option<(std::fs::File, BufReader<std::fs::File>)>>,
}

impl Side {
    /// The pipe the test named for this call, opened (None where none was named or it cannot be opened).
    pub fn open(line: &Value) -> Option<Arc<Side>> {
        let name = word(field(line, "side"))?;
        if !name.starts_with(r"\\.\pipe\car-advproxy-p5e-") {
            return None;
        }
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(name)
            .ok()?;
        let reader = BufReader::new(file.try_clone().ok()?);
        Some(Arc::new(Side {
            io: Mutex::new(Some((file, reader))),
        }))
    }

    /// `name` with `fields`, answered on the test's thread of this pipe: its value, or the class it raised.
    pub fn ask(&self, name: &str, fields: Vec<(&str, Value)>) -> Result<Value, String> {
        let mut map = Map::new();
        map.insert(Str::new("name"), Value::from(name));
        for (key, value) in fields {
            map.insert(Str::new(key), value);
        }
        let text =
            to_string(&Value::Object(map), &Options::new()).map_err(|_| "ValueError".to_owned())?;
        let mut held = self.io.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((writer, reader)) = held.as_mut() else {
            return Err("OSError".to_owned());
        };
        let mut answer = String::new();
        let done = writer
            .write_all(format!("{text}\n").as_bytes())
            .and_then(|()| writer.flush())
            .and_then(|()| reader.read_line(&mut answer));
        if !matches!(done, Ok(read) if read > 0) {
            *held = None;
            return Err("OSError".to_owned());
        }
        let found = from_str(answer.trim_end()).map_err(|_| "ValueError".to_owned())?;
        if let Some(class) = word(field(&found, "raise")) {
            return Err(class.to_owned());
        }
        Ok(field(&found, "answer").clone())
    }
}

/// The test's `handler.Hands`, asked on the call's second pipe.
struct SideHands {
    side: Arc<Side>,
}

impl Hands for SideHands {
    fn armed(&self) -> Result<bool, String> {
        self.side
            .ask("armed", vec![])
            .map(|found| matches!(found, Value::Bool(true)))
    }

    fn settings(&self) -> Result<Value, String> {
        self.side.ask("settings", vec![])
    }

    fn latest(&self, thread: &str) -> Result<Value, String> {
        self.side
            .ask("latest", vec![("thread", Value::from(thread))])
    }

    fn claim(
        &self,
        failure: &Map,
        turn_key: &str,
        now: f64,
    ) -> Result<Option<HookOutcome>, String> {
        let found = self.side.ask(
            "claim",
            vec![
                ("failure", Value::Object(failure.clone())),
                ("turn_key", Value::from(turn_key)),
                ("now", Value::Float(now)),
            ],
        )?;
        Ok(word(&found).and_then(HookOutcome::parse))
    }

    fn clock(&self) -> f64 {
        self.side
            .ask("clock", vec![])
            .map_or(0.0, |found| float(&found))
    }

    fn variable(&self, name: &str) -> Option<String> {
        self.side
            .ask("variable", vec![("variable", Value::from(name))])
            .ok()
            .and_then(|found| word(&found).map(str::to_owned))
    }

    fn languages(&self) -> Vec<String> {
        self.side
            .ask("languages", vec![])
            .map(|found| {
                list(&found)
                    .iter()
                    .filter_map(|each| word(each).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn limits_of(value: &Value) -> Budget {
    let given = list(value);
    Budget {
        budget: float(&arg(&given, 0)),
        margin: float(&arg(&given, 1)),
        grace: float(&arg(&given, 2)),
    }
}

// ------------------------------------------------------------------ a format the test made

thread_local! {
    static FORMATS: std::cell::RefCell<HashMap<String, &'static HookFormat>> =
        std::cell::RefCell::new(HashMap::new());
}

fn kept(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}

fn words_of(value: &Value) -> &'static [&'static str] {
    let all: Vec<&'static str> = list(value)
        .iter()
        .map(|each| kept(&text_of(each)))
        .collect();
    Box::leak(all.into_boxed_slice())
}

/// The test's `HookFormat` (its fields), as car-adv's.
fn format_of(value: &Value) -> Result<&'static HookFormat, Fault> {
    let key = to_string(value, &Options::new()).map_err(|_| Fault::class("TypeError"))?;
    if let Some(found) = FORMATS.with(|all| all.borrow().get(&key).copied()) {
        return Ok(found);
    }
    let words = |name: &str| kept(&text_of(field(value, name)));
    let made: &'static HookFormat = Box::leak(Box::new(HookFormat {
        event: words("event"),
        event_key: words("event_key"),
        thread_key: words("thread_key"),
        turn_key: words("turn_key"),
        active_key: words("active_key"),
        decision_key: words("decision_key"),
        block_word: words("block_word"),
        reason_key: words("reason_key"),
        file: words_of(field(value, "file")),
        manifest_key: word(field(value, "manifest_key")).map(kept),
        command: words("command"),
        roots: words_of(field(value, "roots")),
        timeout_seconds: integer(field(value, "timeout_seconds")),
    }));
    FORMATS.with(|all| all.borrow_mut().insert(key, made));
    Ok(made)
}

// ------------------------------------------------------------------ the declaration's files

/// `WRITER` / `REMOVER` as the test has them: car-adv's own, or the test's replacement asked.
struct AskedFiles<'a> {
    line: &'a Value,
    write: bool,
    remove: bool,
}

impl Files for AskedFiles<'_> {
    fn write(&self, path: &Path, document: &Value) -> std::io::Result<()> {
        if !self.write {
            return Real.write(path, document);
        }
        ask(
            self.line,
            "writer",
            vec![
                ("path", Value::from(path.to_string_lossy().as_ref())),
                ("document", document.clone()),
            ],
        )
        .map(|_| ())
        .map_err(|fault| std::io::Error::other(fault.class))
    }

    fn remove(&self, path: &Path) -> std::io::Result<()> {
        if !self.remove {
            return Real.remove(path);
        }
        ask(
            self.line,
            "remover",
            vec![("path", Value::from(path.to_string_lossy().as_ref()))],
        )
        .map(|_| ())
        .map_err(|fault| std::io::Error::other(fault.class))
    }
}

fn paths_for(home: &str) -> Result<car_config::Paths, Fault> {
    car_config::Paths::new(
        Some(home),
        home,
        &|_| None,
        car_config::Os::here(false, std::sync::Arc::new(crate::Links)),
    )
    .map_err(Fault::class)
}

fn home_of(value: &Value) -> Option<PathBuf> {
    word(value).map(PathBuf::from)
}

fn io_fault(error: &std::io::Error) -> Fault {
    Fault::class(match error.kind() {
        std::io::ErrorKind::NotFound => "FileNotFoundError",
        std::io::ErrorKind::PermissionDenied => "PermissionError",
        _ => "OSError",
    })
}

fn path_value(path: &Path) -> Value {
    Value::from(path.to_string_lossy().as_ref())
}

pub fn call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    match method {
        "format.allowed_keys" => Ok(Value::Array(
            format::allowed_keys(format_of(&arg(args, 0))?)
                .iter()
                .map(|each| Value::from(*each))
                .collect(),
        )),
        "format.declaration" => Ok(format::declaration(
            &text_of(&arg(args, 0)),
            format_of(&arg(args, 1))?,
        )),
        "format.commands_in" => Ok(format::commands_in(&arg(args, 0)).map_or(
            Value::Null,
            |found| {
                Value::Array(
                    found
                        .iter()
                        .map(|each| Value::from(each.as_str()))
                        .collect(),
                )
            },
        )),
        "format.answer" => Ok(format::answer(
            &text_of(&arg(args, 0)),
            format_of(&arg(args, 1))?,
        )),
        "handler.pick" => {
            let get = |key: &str| -> Result<Option<Value>, String> {
                let found = ask(line, "get", vec![("key", Value::from(key))])
                    .map_err(|fault| fault.class)?;
                Ok(matches!(field(&found, "found"), Value::Bool(true))
                    .then(|| field(&found, "value").clone()))
            };
            handler::pick_from(&get)
                .map(Value::Object)
                .map_err(|class| Fault::class(&class))
        }
        "handler.read_input" => {
            let data: Vec<u8> = list(&arg(args, 0))
                .iter()
                .map(|each| u8::try_from(integer(each)).unwrap_or(0))
                .collect();
            Ok(handler::read_input(&data).map_or(Value::Null, Value::Object))
        }
        "handler.stop_of" => {
            let Value::Object(picked) = &arg(args, 0) else {
                return Ok(Value::Null);
            };
            Ok(
                handler::stop_of(picked).map_or(Value::Null, |(thread, turn)| {
                    Value::Array(vec![
                        Value::from(thread.as_str()),
                        turn.as_deref().map_or(Value::Null, Value::from),
                    ])
                }),
            )
        }
        "handler.turn_key" => Ok(Value::from(
            handler::turn_key(&text_of(&arg(args, 0))).as_str(),
        )),
        "handler.decide" => {
            let side = Side::open(line).ok_or_else(|| Fault::class("OSError"))?;
            let hands = SideHands { side };
            let claiming = AtomicBool::new(false);
            let Value::Object(picked) = &arg(args, 0) else {
                return Ok(object([
                    ("reason", Value::Null),
                    ("claiming", Value::Bool(false)),
                ]));
            };
            let started = match arg(args, 1) {
                Value::Null => None,
                given => Some(float(&given)),
            };
            let reason = handler::decide_within(
                picked,
                &hands,
                started,
                Some(&claiming),
                limits_of(&arg(args, 2)),
            )
            .map_err(|class| Fault::class(&class))?;
            Ok(object([
                ("reason", reason.as_deref().map_or(Value::Null, Value::from)),
                ("claiming", Value::Bool(claiming.load(Ordering::SeqCst))),
            ]))
        }
        "handler.main" => {
            let side = Side::open(line).ok_or_else(|| Fault::class("OSError"))?;
            let hands: Arc<dyn Hands> = Arc::new(SideHands { side });
            let argv: Vec<String> = list(&arg(args, 0)).iter().map(text_of).collect();
            let stdin: Box<dyn std::io::Read + Send> = match arg(args, 1) {
                Value::Null => Box::new(Unreadable),
                given => Box::new(std::io::Cursor::new(
                    list(&given)
                        .iter()
                        .map(|each| u8::try_from(integer(each)).unwrap_or(0))
                        .collect::<Vec<u8>>(),
                )),
            };
            let mut written: Vec<u8> = Vec::new();
            let code = handler::main_within(
                &argv,
                stdin,
                &mut written,
                Some(hands),
                None,
                limits_of(&arg(args, 2)),
            );
            Ok(object([
                ("code", Value::from(i64::from(code))),
                (
                    "written",
                    Value::Array(
                        written
                            .iter()
                            .map(|byte| Value::from(i64::from(*byte)))
                            .collect(),
                    ),
                ),
            ]))
        }
        "hookplugin.launcher" => Ok(path_value(&hookplugin::launcher(&paths_for(&text_of(
            &arg(args, 0),
        ))?))),
        "hookplugin.target" => Ok(hookplugin::target(
            Path::new(&text_of(&arg(args, 0))),
            format_of(&arg(args, 1))?,
        )
        .map_or(Value::Null, |found| path_value(&found))),
        "hookplugin.present" => {
            let paths = paths_for(&text_of(&arg(args, 0)))?;
            let home = home_of(&arg(args, 1));
            Ok(Value::Bool(hookplugin::present(
                &paths,
                home.as_deref(),
                format_of(&arg(args, 2))?,
            )))
        }
        "hookplugin.write" | "hookplugin.remove" | "hookplugin.follow" => {
            let paths = paths_for(&text_of(&arg(args, 0)))?;
            let home = home_of(&arg(args, 1));
            let (armed, at) = if method == "hookplugin.follow" {
                (matches!(arg(args, 2), Value::Bool(true)), 3)
            } else {
                (false, 2)
            };
            let found = format_of(&arg(args, at))?;
            let replaced = arg(args, at + 1);
            let files = AskedFiles {
                line,
                write: matches!(field(&replaced, "write"), Value::Bool(true)),
                remove: matches!(field(&replaced, "remove"), Value::Bool(true)),
            };
            let count = match method {
                "hookplugin.write" => hookplugin::write(&paths, home.as_deref(), found, &files)
                    .map_err(|error| io_fault(&error))?,
                "hookplugin.remove" => hookplugin::remove(&paths, home.as_deref(), found, &files)
                    .map_err(|error| io_fault(&error))?,
                _ => hookplugin::follow(&paths, home.as_deref(), armed, found, &files),
            };
            Ok(Value::from(i64::try_from(count).unwrap_or(i64::MAX)))
        }
        "hookplugin.write_declaration" => Real
            .write(Path::new(&text_of(&arg(args, 0))), &arg(args, 1))
            .map(|()| Value::Null)
            .map_err(|error| io_fault(&error)),
        "hookplugin.remove_declaration" => Real
            .remove(Path::new(&text_of(&arg(args, 0))))
            .map(|()| Value::Null)
            .map_err(|error| io_fault(&error)),
        _ => Err(Fault::class("UnknownOp")),
    }
}

/// A stdin whose read fails (`stream.read` raised OSError or ValueError).
struct Unreadable;

impl std::io::Read for Unreadable {
    fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("unreadable"))
    }
}

// ------------------------------------------------------------------ stop_hook_continuation's asked world

/// car-adv's `StopHook` with the Codex home its upkeep writes into asked of the test (worlds.py seam `p5e_hook_home`:
/// the reference's `inuse.home(paths)`, inside the run's temp tree); none where it cannot be asked.
pub fn stop_hook(
    paths: &car_config::Paths,
    session: i64,
) -> Option<Box<dyn car_adv::capabilities::Code>> {
    car_adv::capabilities::stophook::make_with(
        paths,
        Arc::new(move |paths: &car_config::Paths| {
            let asked = crate::wire::ask(
                "world",
                vec![
                    ("session", Value::from(session)),
                    ("capability", Value::from("stop_hook_continuation")),
                    ("seam", Value::from("p5e_hook_home")),
                    ("args", Value::Array(vec![Value::from(paths.home.as_str())])),
                ],
            )
            .ok()?;
            word(field(&asked, "home")).map(PathBuf::from)
        }),
    )
}

/// The code's P8 `tick(view)` as a test calls it on its RustCode (worlds.py METHODS): DEFER is None.
pub fn tick(
    code: &mut dyn car_adv::capabilities::Code,
    view: &dyn car_policy::plug::View,
) -> Result<Value, Fault> {
    match code.tick(view) {
        Ok(car_adv::capabilities::Said::Defer) => Ok(Value::Null),
        Ok(_) => Ok(Value::Null),
        Err(raised) => Err(Fault::class(&raised.class)),
    }
}
