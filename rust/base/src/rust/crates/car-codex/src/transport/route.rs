//! NU11's second route: `Route`, `SECOND_ROUTE`, the schema verdicts, the start inside the guard and the add's receipt.

use super::*;

pub(super) fn preflight_error(error: Error) -> Map {
    match error {
        Error::Adapter(
            "engine_incompatible"
            | "process_inventory_unavailable"
            | "unsupported_codex_location"
            | "codex_binary_unavailable"
            | "unsupported_codex_version",
        ) => not_started("engine_incompatible"),
        _ => not_started("queue_preflight_failed"),
    }
}

#[test]
fn compatibility_refusals_after_reservation_are_refundable() {
    for why in [
        "unsupported_codex_location",
        "codex_binary_unavailable",
        "unsupported_codex_version",
        "engine_incompatible",
        "process_inventory_unavailable",
    ] {
        assert_eq!(
            preflight_error(Error::Adapter(why)),
            not_started("engine_incompatible"),
            "{why}"
        );
    }
    assert_eq!(
        preflight_error(Error::Python("ValueError")),
        not_started("queue_preflight_failed")
    );
}

/// NU11 (NU11-13-DESIGN 1.2): whether the second send route is built in - an engine whose `codex queue --help` runs and
/// no longer offers the flags is accepted where its own generated schema offers `thread/queue/add` (and the delete), its
/// continuations then one `thread/queue/add` through core's own helper. OFF in beta.3 (DECISIONS "NU11-NU13's design
/// questions", 2026-12-04: on only after MQR passes and the maintainer's yes); while off the schema is never asked and every
/// answer is v0.6.26's. Tests and the harness turn it on through [`set_second_route`] or a Backend's `second_route`.
pub const SECOND_ROUTE: bool = false;
/// How long a schema that could not be read or produced is believed before it is asked again (autocheck's
/// `RETRY_AFTER`); a new engine file stamp asks at once.
pub const SCHEMA_RETRY_AFTER: f64 = 6.0 * 3600.0;

static SECOND_ROUTE_ON: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(SECOND_ROUTE);

/// What a new Backend's `second_route` starts as: [`SECOND_ROUTE`] unless a test or the harness set it.
pub fn second_route() -> bool {
    SECOND_ROUTE_ON.load(std::sync::atomic::Ordering::SeqCst)
}

/// For tests and the harness alone: every Backend made from now on starts with the second route on or off.
pub fn set_second_route(on: bool) {
    SECOND_ROUTE_ON.store(on, std::sync::atomic::Ordering::SeqCst);
}

/// How continuations reach Codex on the engine in force (NU11-13-DESIGN 1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// `codex queue --thread <id> --message=<text>`, exactly v0.6.26.
    Cli,
    /// One `thread/queue/add` through core's own App Server helper (A2's second way).
    AppServer,
}

impl Route {
    /// The route's word, for the report, the log and the surfaces.
    pub fn word(self) -> &'static str {
        match self {
            Route::Cli => "queue",
            Route::AppServer => "app_server",
        }
    }
}

/// One schema verdict kept for an engine file: (path, its stamp, the verdict, when it was asked).
type SchemaKept = (String, (u64, u64), &'static str, std::time::Instant);

/// The schema verdicts of this process, per engine path and file stamp: a PASS or FAIL is kept for the stamp, an
/// UNAVAILABLE for [`SCHEMA_RETRY_AFTER`] (discovery's probes, the watcher's backend and the advanced check share it, so
/// one engine file is asked once).
static SCHEMAS: Mutex<Vec<SchemaKept>> = Mutex::new(Vec::new());

fn schemas() -> std::sync::MutexGuard<'static, Vec<SchemaKept>> {
    SCHEMAS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn kept_schema(exe: &str, stamp: (u64, u64)) -> Option<&'static str> {
    schemas()
        .iter()
        .find(|(path, at, _, _)| path == exe && *at == stamp)
        .and_then(|(_, _, verdict, asked)| {
            (*verdict != UNAVAILABLE || asked.elapsed().as_secs_f64() < SCHEMA_RETRY_AFTER)
                .then_some(*verdict)
        })
}

fn keep_schema(exe: &str, stamp: (u64, u64), verdict: &'static str) {
    let mut held = schemas();
    held.retain(|(path, at, _, _)| !(path == exe && *at == stamp));
    held.push((exe.to_owned(), stamp, verdict, std::time::Instant::now()));
}

/// Forget every kept schema verdict (a fresh process's; tests and the harness).
pub fn forget_schemas() {
    schemas().clear();
}

/// A send [`Backend::ready_start`] made ready: calling it starts `codex queue` or writes the add, with no backend held.
pub(super) type ReadyStart = Box<dyn FnOnce() -> Started>;

/// A send checked and ready to start: the words, and how they go.
pub(super) enum Prepared {
    Cli {
        text: String,
        remote: bool,
        argv: Vec<String>,
    },
    AppServer {
        text: String,
        helper: Helper,
    },
}

/// What the start inside the guard left.
pub(super) enum Started {
    /// `codex queue` runs: its receipt is read.
    Process(Child),
    /// The process could not be started: nothing was sent.
    SpawnFailed,
    /// The add was written to the helper: its answer is read.
    Added(PendingAdd),
    /// Writing the add failed part-way or the helper went away while it was written: it may have been taken.
    AddUnconfirmed,
}

/// Invalid request (-32600) can also be returned during handling, after a possible write.
pub const ADD_REFUSALS: [i64; 2] = [-32601, -32602];

/// `markerfree._queue_id(result)`: the queued item's id in what thread/queue/add answered, in a shape this knows.
pub fn added_queue_id(result: &Value) -> Option<String> {
    let Value::Object(map) = result else {
        return None;
    };
    let mut found: Vec<Value> = vec![
        map.get("queuedSubmissionId")
            .cloned()
            .unwrap_or(Value::Null),
        map.get("id").cloned().unwrap_or(Value::Null),
    ];
    for name in ["queuedSubmission", "item"] {
        if let Some(Value::Object(nested)) = map.get(name) {
            found.push(nested.get("id").cloned().unwrap_or(Value::Null));
        }
    }
    found.into_iter().find(is_uuid).and_then(|id| match &id {
        Value::Str(text) => text.as_str().map(str::to_owned),
        _ => None,
    })
}

/// The add's receipt (NU11-13-DESIGN 1.3): a canonical queued id is `accepted`; a refusal before acting is
/// `not_started`; everything else is `unknown` (A6: never sent again).
pub fn add_receipt(answered: AddAnswer) -> Map {
    match answered {
        AddAnswer::Result(result) => {
            let oversize = matches!(&result, Value::Object(map)
                if map.contains_key(crate::appserver::OVERSIZE));
            match added_queue_id(&result).filter(|_| !oversize) {
                Some(queue_id) => answer(vec![
                    ("outcome", Value::from("accepted")),
                    ("queue_id", Value::from(queue_id.as_str())),
                ]),
                None => answer(vec![
                    ("outcome", Value::from("unknown")),
                    ("error_code", Value::from("queue_response_unconfirmed")),
                    ("receipt_detail", Value::from("unrecognized_result")),
                ]),
            }
        }
        AddAnswer::Error(error) => {
            let refused = matches!(&error, Value::Object(map)
                if !map.contains_key(crate::appserver::OVERSIZE)
                    && matches!(map.get("code"), Some(Value::Int(code))
                        if code.as_i64().is_some_and(|code| ADD_REFUSALS.contains(&code))));
            if refused {
                not_started(car_machine::vocab_beta::QUEUE_ADD_REFUSED)
            } else {
                unknown("queue_result_unknown")
            }
        }
        AddAnswer::Timeout => unknown("queue_timeout"),
        AddAnswer::Ended => unknown("queue_result_unknown"),
    }
}

impl Backend {
    /// The `protocol_queue_add_method` verdict for this engine file: kept for its stamp, else asked
    /// ([`crate::schema::ask_schema`], on an empty scratch home under the temporary folder).
    pub(super) fn schema_verdict(&self, signature: (u64, u64)) -> &'static str {
        if let Some(kept) = kept_schema(&self.codex_exe, signature) {
            return kept;
        }
        let verdict = crate::schema::ask_schema(self).verdict;
        keep_schema(&self.codex_exe, signature, verdict);
        verdict
    }

    /// Seat bridge43 (beta.3 live acceptance V15): a new Backend on the same codex.exe - on `codex_home` where given,
    /// else on this one's - that holds this one's engine checks: the version and the route found for the engine file's
    /// stamp, and whether its `codex queue` takes `--remote`. Its `engine_checks()` then asks the official location
    /// again and, while the file keeps that stamp, starts no `codex --version` and no `codex queue --help` (the answer
    /// a Backend already keeps for the stamp it was made on); a new stamp asks again. Nothing a look found is carried
    /// (the app's pairing, the server's holds, the protocol's results).
    pub fn checked_copy(&self, codex_home: Option<&str>) -> Backend {
        let mut made = Backend::new(
            Arc::clone(&self.system),
            codex_home.unwrap_or(&self.codex_home),
            &self.codex_exe,
            self.require_holder,
            &self.product_version,
        );
        made.bundled = self.bundled.clone();
        made.named_engine = self.named_engine;
        made.second_route = self.second_route;
        made.force_app_server = self.force_app_server;
        made.version_signature = self.version_signature;
        made.engine_version = self.engine_version.clone();
        made.engine_verified = self.engine_verified;
        made.queue_remote_supported = self.queue_remote_supported;
        made.route = self.route;
        made
    }

    /// `_queue_daemon_remote()`: whether a managed daemon of this home runs, so a send names it with `--remote`.
    pub fn queue_daemon_remote(&self) -> Result<bool> {
        pairing::forget_inventory();
        self.daemon_route()
    }

    /// Before claiming, use the current inventory. Launch always takes a fresh one.
    pub fn queue_ready(&self) -> bool {
        self.last_route == Some(Route::AppServer) || self.daemon_route().is_ok()
    }

    fn daemon_route(&self) -> Result<bool> {
        let folder = winpath::path_str(&winpath::join(
            &self.codex_home,
            r"packages\app-server-daemon\releases",
        ));
        let mut prefix = refold::casefold_points(&points(&folder));
        prefix.push(u32::from(b'\\'));
        // No usable route yet. Release the unstarted claim without a launch retry.
        let rows = pairing::inventory(self.system.as_ref())
            .map_err(|_| Error::Adapter("process_inventory_unavailable"))?;
        let running = rows.iter().any(|row| {
            let Value::Object(map) = row else {
                return false;
            };
            let pid_ok = matches!(map.get("pid"), Some(pid @ Value::Int(_))
                if pyval::greater(pid, &Value::from(0)).unwrap_or(false));
            let Some(Value::Str(path)) = map.get("path") else {
                return false;
            };
            let path: Vec<u32> = path.code_points().collect();
            if !pid_ok || !refold::casefold_points(&path).starts_with(&prefix) {
                return false;
            }
            // `row["path"][len(prefix):]`: the original text cut at the folded prefix's length.
            let rest = path.get(prefix.len()..).unwrap_or(&[]);
            let Some(end) = rest.iter().position(|c| *c == u32::from(b'\\')) else {
                return false;
            };
            end > 0 && refold::exactly(rest, end, "\\bin\\codex.exe")
        });
        if running && !self.queue_remote_supported {
            return Err(Error::Adapter("engine_incompatible"));
        }
        Ok(running)
    }

    /// NU11: the route the last `engine_checks()` accepted (None where it accepted none).
    pub fn last_route(&self) -> Option<Route> {
        self.last_route
    }

    /// NU11: the `protocol_queue_add_method` check the last `engine_checks()` made, where it made one (only on an
    /// engine whose `codex queue --help` ran and no longer offers the flags, with the second route on).
    pub fn queue_add_check(&self) -> Option<&'static str> {
        self.queue_add_check
    }

    /// The start inside the guard made ready before it: `codex queue`'s command line, environment and folder, or the helper
    /// already opened and the add's words. Calling the answer starts the process or writes the one add and needs no
    /// backend, so `send_shared` lets the shared backend go before the guard (REVRACE F2).
    pub(super) fn ready_start(&self, thread_id: &str, prepared: Prepared) -> ReadyStart {
        match prepared {
            Prepared::Cli { text, remote, .. } => {
                let start = self.send_start(thread_id, &text, remote);
                Box::new(move || match start() {
                    Ok(process) => Started::Process(process),
                    Err(_) => Started::SpawnFailed,
                })
            }
            Prepared::AppServer { text, helper } => {
                let thread_id = thread_id.to_owned();
                Box::new(move || {
                    match helper.queue_add(&thread_id, &text, &car_platform::ipc_pipe::uuid4()) {
                        Ok(pending) => Started::Added(pending),
                        Err(crate::appserver::Unwritten) => Started::AddUnconfirmed,
                    }
                })
            }
        }
    }
}
