//! advserve's calls of seat proxy5e (proxy completion part 5, S7.3c's files): the compatibility report's reader and its
//! file, answered by car-adv's (advproxy `proxy5e_*.py` forward them). Call `p5e` with `method` the function's dotted
//! name and `args` its arguments as JSON. What the reference reads at the time of the call is handed (a constant a test
//! patched) or asked back (`{"ask": "p5e", "name"}`: the watcher's view, the product's version, the Windows build), so a
//! test's patch is what car-adv meets. A raise is the class the reference raises (`ReadRefused` and `DocumentRefused`
//! with their code as the word).
//!
//! `trace`: the test has replaced `sqlite3.connect` to see what is asked of the databases. While the call runs, every
//! connection SQLite opens in this process is recorded with its file, whether it is read-only and every statement it
//! runs ([`sqltrace`], SQLite's own `sqlite3_trace_v2`, expanded as Python's trace callback is handed it), and the reply
//! carries the record for the forwarder to show the test's connect and trace - what Rust asked, and nothing else.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use car_adv_control::report::document;
use car_adv_control::report::document::{Facts, Fault as DocFault};
use car_adv_control::report::reading::Refused;
use car_adv_control::report::records;
use car_adv_control::report::records::{Bounds, World};
use car_machine::json::Value;

use crate::wire::{self, field, text, word};
use crate::{Fault, float, integer, list, object};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

fn coded(class: &str, code: &str) -> Fault {
    Fault {
        class: class.to_owned(),
        message: code.to_owned(),
        word: Some(code.to_owned()),
    }
}

fn refused(error: Refused) -> Fault {
    match error {
        Refused::Code(code) => coded("ReadRefused", code),
        Refused::Raised(class) => Fault::class(class),
    }
}

fn document_fault(fault: DocFault) -> Fault {
    match fault {
        DocFault::Refused(code) => coded("DocumentRefused", code),
        DocFault::Error(class) => Fault::class(class),
    }
}

/// One question to the test's side of this call, `name` with `fields`: its answer, or the class it raised.
fn ask(line: &Value, name: &str, fields: Vec<(&str, Value)>) -> Result<Value, Fault> {
    let mut all = vec![
        ("session", field(line, "asker").clone()),
        ("name", text(name)),
    ];
    all.extend(fields);
    wire::ask("p5e", all).map_err(|raised| Fault::class(&raised.class))
}

fn text_arg(args: &[Value], at: usize) -> Result<String, Fault> {
    word(&arg(args, at))
        .map(str::to_owned)
        .ok_or_else(|| Fault::class("TypeError"))
}

fn paths_for(home: &str) -> Result<car_config::Paths, Fault> {
    car_config::Paths::new(
        Some(home),
        home,
        &|_| None,
        car_config::Os::here(false, Arc::new(crate::Links)),
    )
    .map_err(Fault::class)
}

/// A seam whose answer may be a raise: the first raise is kept, and the call gives it back as the reference lets it
/// out (the seam's trait answers no raise).
#[derive(Default)]
struct Kept(RefCell<Option<Fault>>);

impl Kept {
    fn keep(&self, fault: Fault) {
        let mut kept = self.0.borrow_mut();
        if kept.is_none() {
            *kept = Some(fault);
        }
    }

    fn take(&self) -> Option<Fault> {
        self.0.borrow_mut().take()
    }
}

/// `view()` (the test's) or core's `watcher_view(paths)`, asked when car-adv reads it.
struct AskedView<'a> {
    line: &'a Value,
    kept: &'a Kept,
}

impl car_adv_control::report::reading::WatcherView for AskedView<'_> {
    fn view(&self) -> Option<Value> {
        match ask(self.line, "view", vec![]) {
            Ok(found) => match field(&found, "view") {
                Value::Null => None,
                seen => Some(seen.clone()),
            },
            Err(fault) => {
                self.kept.keep(fault);
                None
            }
        }
    }
}

/// `config.version()` and `windows_version()`, asked of the test.
struct AskedFacts<'a> {
    line: &'a Value,
    kept: &'a Kept,
}

impl Facts for AskedFacts<'_> {
    fn product_version(&self) -> String {
        match ask(self.line, "version", vec![]) {
            Ok(found) => word(&found).unwrap_or_default().to_owned(),
            Err(fault) => {
                self.kept.keep(fault);
                String::new()
            }
        }
    }

    fn windows_version(&self) -> Option<String> {
        match ask(self.line, "windows", vec![]) {
            Ok(found) => word(&found).map(str::to_owned),
            Err(fault) => {
                self.kept.keep(fault);
                None
            }
        }
    }
}

fn optional_text(value: &Value) -> Option<String> {
    word(value).map(str::to_owned)
}

fn records_read(line: &Value, args: &[Value]) -> Result<Value, Fault> {
    let paths = paths_for(&text_arg(args, 0)?)?;
    let codex = PathBuf::from(text_arg(args, 1)?);
    let asked = arg(args, 2);
    let now = float(&arg(args, 3));
    let bounds = list(&arg(args, 4));
    let bounds = Bounds {
        max_age: float(&arg(&bounds, 0)),
        limit: integer(&arg(&bounds, 1)),
    };
    let kept = Kept::default();
    let view = AskedView { line, kept: &kept };
    let unused = || None;
    let world = World {
        os: Arc::new(car_codex::system::PolicyOs),
        clock: &car_platform::localclock::Crt,
        watcher: &unused,
    };
    let asked = match &asked {
        Value::Null => None,
        other => Some(other),
    };
    let found = records::read_within(&paths, &world, &codex, asked, now, Some(&view), bounds);
    if let Some(fault) = kept.take() {
        return Err(fault);
    }
    Ok(found.map_err(refused)?.value())
}

fn document_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    match method {
        "document.check_login" => document::check_login(&arg(args, 0))
            .map(|login| text(&login))
            .map_err(document_fault),
        "document.encode" => document::encode(&arg(args, 0))
            .map(|raw| text(&raw))
            .map_err(document_fault),
        "document.check" => {
            let most = usize::try_from(integer(&arg(args, 1))).unwrap_or(0);
            document::check_within(&arg(args, 0), most)
                .map(|raw| text(&raw))
                .map_err(document_fault)
        }
        "document.assemble" => {
            let kept = Kept::default();
            let facts = AskedFacts { line, kept: &kept };
            let version = optional_text(&arg(args, 2));
            let windows = optional_text(&arg(args, 3));
            let most = usize::try_from(integer(&arg(args, 5))).unwrap_or(0);
            let made = document::assemble_within(
                &arg(args, 0),
                &arg(args, 1),
                version.as_deref(),
                windows.as_deref(),
                float(&arg(args, 4)),
                &facts,
                most,
            );
            if let Some(fault) = kept.take() {
                return Err(fault);
            }
            made.map_err(document_fault)
        }
        _ => Err(Fault::class("UnknownOp")),
    }
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    let traced = matches!(field(line, "trace"), Value::Bool(true));
    let _tracing = traced.then(sqltrace::Tracing::start);
    let found = match method.as_str() {
        "records.read" => records_read(line, &args),
        other if other.starts_with("document.") => document_call(other, line, &args),
        other if other.starts_with("flow.") => crate::ops_proxy5e_flow::call(other, line, &args),
        other if other.starts_with("github.") => {
            crate::ops_proxy5e_github::call(other, line, &args)
        }
        other
            if other.starts_with("format.")
                || other.starts_with("handler.")
                || other.starts_with("hookplugin.") =>
        {
            crate::ops_proxy5e_hook::call(other, line, &args)
        }
        _ => Err(Fault::class("UnknownOp")),
    }?;
    if traced {
        return Ok(object([
            ("__p5e_traced__", sqltrace::taken()),
            ("value", found),
        ]));
    }
    Ok(found)
}

/// SQLite's own record of what this process asks of it while a traced call runs: an auto-extension (run by SQLite for
/// every connection it opens) installs `sqlite3_trace_v2` on each connection opened while tracing is on.
mod sqltrace {
    use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
    use std::sync::Mutex;
    use std::sync::Once;
    use std::sync::atomic::{AtomicBool, Ordering};

    use car_machine::json::Value;
    use rusqlite::ffi;

    static ON: AtomicBool = AtomicBool::new(false);
    static REGISTERED: Once = Once::new();
    /// One connection: its address, its file, whether it is read-only, its statements.
    type Opened = (usize, String, bool, Vec<String>);
    /// Every connection SQLite opened while tracing, in the order it opened them.
    static OPENED: Mutex<Vec<Opened>> = Mutex::new(Vec::new());

    pub struct Tracing;

    impl Tracing {
        pub fn start() -> Tracing {
            REGISTERED.call_once(|| {
                // SAFETY: `opened` has the entry point's signature; SQLite calls it for each new connection.
                unsafe {
                    ffi::sqlite3_auto_extension(Some(opened));
                }
            });
            if let Ok(mut all) = OPENED.lock() {
                all.clear();
            }
            ON.store(true, Ordering::SeqCst);
            Tracing
        }
    }

    impl Drop for Tracing {
        fn drop(&mut self) {
            ON.store(false, Ordering::SeqCst);
        }
    }

    /// What was recorded, as `[{"file", "readonly", "statements"}]`, cleared.
    pub fn taken() -> Value {
        let all = OPENED
            .lock()
            .map(|mut all| std::mem::take(&mut *all))
            .unwrap_or_default();
        Value::Array(
            all.into_iter()
                .map(|(_, file, readonly, statements)| {
                    crate::object([
                        ("file", Value::from(file.as_str())),
                        ("readonly", Value::Bool(readonly)),
                        (
                            "statements",
                            Value::Array(
                                statements
                                    .iter()
                                    .map(|each| Value::from(each.as_str()))
                                    .collect(),
                            ),
                        ),
                    ])
                })
                .collect(),
        )
    }

    fn owned(text: *const c_char) -> Option<String> {
        if text.is_null() {
            return None;
        }
        // SAFETY: SQLite hands a NUL-terminated string that lives for the call.
        Some(
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned(),
        )
    }

    unsafe extern "C" fn opened(
        db: *mut ffi::sqlite3,
        _error: *mut *mut c_char,
        _api: *const ffi::sqlite3_api_routines,
    ) -> c_int {
        if !ON.load(Ordering::SeqCst) {
            return ffi::SQLITE_OK;
        }
        let main = c"main".as_ptr();
        // SAFETY: `db` is the connection SQLite is opening; its main database is open by now.
        let (file, readonly) = unsafe {
            (
                owned(ffi::sqlite3_db_filename(db, main)).unwrap_or_default(),
                ffi::sqlite3_db_readonly(db, main) == 1,
            )
        };
        if let Ok(mut all) = OPENED.lock() {
            all.push((db as usize, file, readonly, Vec::new()));
        }
        // SAFETY: the callback has the signature SQLite takes; its context is the connection's address.
        unsafe {
            ffi::sqlite3_trace_v2(
                db,
                ffi::SQLITE_TRACE_STMT as c_uint,
                Some(statement),
                db.cast::<c_void>(),
            );
        }
        ffi::SQLITE_OK
    }

    unsafe extern "C" fn statement(
        kind: c_uint,
        context: *mut c_void,
        prepared: *mut c_void,
        said: *mut c_void,
    ) -> c_int {
        if kind != ffi::SQLITE_TRACE_STMT as c_uint || !ON.load(Ordering::SeqCst) {
            return 0;
        }
        // Python's trace callback is handed `sqlite3_expanded_sql`, else the statement's own text.
        // SAFETY: for SQLITE_TRACE_STMT, `prepared` is the statement and `said` its text; the expansion is freed here.
        let text = unsafe {
            let expanded = ffi::sqlite3_expanded_sql(prepared.cast::<ffi::sqlite3_stmt>());
            let found = owned(expanded);
            if !expanded.is_null() {
                ffi::sqlite3_free(expanded.cast::<c_void>());
            }
            found.or_else(|| owned(said.cast::<c_char>()))
        };
        let Some(text) = text else {
            return 0;
        };
        if let Ok(mut all) = OPENED.lock()
            && let Some(entry) = all
                .iter_mut()
                .rev()
                .find(|entry| entry.0 == context as usize)
        {
            entry.3.push(text);
        }
        0
    }
}
