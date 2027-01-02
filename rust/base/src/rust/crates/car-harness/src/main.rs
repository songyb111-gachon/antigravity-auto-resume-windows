//! `car-harness serve`: JSON-lines requests on stdin, one reply line each on stdout, the framing
//! `controlcli serve` uses: `{"id": n, "call": "...", ...}` in, `{"id": n, "reply": {...}}` out.
//!
//! Calls: `store.record_state` {home, interruption_id}, `store.schema_version` {home}, `sqlite.version`
//! (S0.4's, now through car-store), and car-store's own (S1.2): `store.script`, `store.legacy`,
//! `store.downgrade`, `store.open_state` (src/store.rs says what each takes). Anything else is answered
//! `not_ported`. Later seats add their calls here, and the calls that need the outside world (the backend,
//! the registry) are asked back over the same pipe.

use std::io::Write;
use std::path::Path;

use car_harness::{NOT_PORTED, leaves, object, rejected, store};
use car_machine::json::{Options, Value, from_str, to_string};

fn answer(request: &serde_json::Value, line: &str) -> Value {
    let text = |name: &str| request.get(name).and_then(|value| value.as_str());
    let ok = |name: &str, value: Value| object([("ok", Value::Bool(true)), (name, value)]);
    // The store's calls read the whole line, each `{"$float": ...}` tag as its float (leaves::untag).
    let whole = || {
        from_str(line)
            .ok()
            .and_then(|value| leaves::untag(value).into_object().ok())
            .unwrap_or_default()
    };
    let home = text("home").map(Path::new);
    match (text("call"), home) {
        (Some("store.record_state"), Some(home)) => match text("interruption_id") {
            Some(key) => match store::record_state(home, key) {
                Ok(found) => ok("value", found),
                Err(error) => rejected(
                    &format!("{}: {}", error.class(), error.message()),
                    "request_failed",
                ),
            },
            None => rejected("home and interruption_id are required", "request_failed"),
        },
        (Some("store.schema_version"), Some(home)) => match store::schema_version(home) {
            Ok(version) => ok("value", version),
            Err(error) => rejected(
                &format!("{}: {}", error.class(), error.message()),
                "request_failed",
            ),
        },
        (Some("store.script"), Some(home)) => ok("value", store::script(home, &whole())),
        (Some("store.legacy"), Some(home)) => ok("value", store::legacy(home, &whole())),
        (Some("store.downgrade"), Some(home)) => ok("value", store::downgrade(home, &whole())),
        (Some("store.open_state"), Some(home)) => ok("value", store::open(home, &whole())),
        // Seat nu-c: car-store's claim ledger and errand guard asked by a scripted ledger (src/storeledger.rs).
        (Some("store.ledger"), Some(home)) => {
            ok("value", car_harness::storeledger::run(home, &whole()))
        }
        (Some(call), None) if call.starts_with("store.") => {
            rejected("home is required", "request_failed")
        }
        (Some("bridge.run"), Some(home)) => ok("value", car_harness::bridge::run(home, &whole())),
        (Some("control.call"), Some(home)) => {
            ok("value", car_harness::bridge::call(home, &whole()))
        }
        (Some("cli.run"), _) => ok("value", car_harness::cli::run(&whole())),
        (Some("mcp.panel"), _) => ok("value", car_harness::mcp::panel(&whole())),
        (Some("sqlite.version"), _) => ok("value", Value::from(car_store::sqlite_version())),
        (Some("leaves.batch"), _) => {
            match &request.get("cases").and_then(|_| leaves::read(request)) {
                Some(Value::Object(parsed)) => {
                    ok("value", leaves::tag(leaves::batch(&parsed["cases"])))
                }
                _ => rejected("cases are required", "request_failed"),
            }
        }
        (Some("codexapp.script"), _) => {
            match &request.get("cases").and_then(|_| leaves::read(request)) {
                Some(Value::Object(parsed)) => {
                    ok("value", car_harness::appserver::script(&parsed["cases"]))
                }
                _ => rejected("cases are required", "request_failed"),
            }
        }
        // S4.1: car-engine's sessions (src/engine.rs), whose backend is asked back over this pipe.
        (Some(call), _) if call.starts_with("engine.") => {
            ok("value", car_harness::engine::answer(call, &whole()))
        }
        (Some("surface.batch"), _) => {
            match &request.get("cases").and_then(|_| leaves::read(request)) {
                Some(Value::Object(parsed)) => ok(
                    "value",
                    leaves::tag(car_harness::surface::batch(&parsed["cases"])),
                ),
                _ => rejected("cases are required", "request_failed"),
            }
        }
        // S6.1: car-watcher's loop over a scripted world (src/watcher.rs).
        (Some("watcher.loop"), _) => ok("value", car_harness::watcher::run_loop(&whole())),
        (Some("watcher.launcher"), _) => ok("value", car_harness::watcher::launcher(&whole())),
        (Some("watcher.batch"), _) => {
            match &request.get("cases").and_then(|_| leaves::read(request)) {
                Some(Value::Object(parsed)) => ok(
                    "value",
                    leaves::tag(car_harness::watcher::batch(&parsed["cases"])),
                ),
                _ => rejected("cases are required", "request_failed"),
            }
        }
        // Seat ui5: car-watcher's own App over a test's scratch home (src/watcherapp.rs, tests/rustdiff/appproxy.py).
        (Some(call), _) if call.starts_with("app.") => {
            ok("value", car_harness::watcherapp::answer(call, &whole()))
        }
        // Seat covhost: once-words, the app's list of homes and a plug's declared tools (src/covhost.rs).
        (Some(call), _) if call.starts_with("covhost.") => {
            car_harness::covhost::answer(call, &whole())
        }
        (Some("codex.script"), _) => {
            match &request.get("cases").and_then(|_| leaves::read(request)) {
                Some(Value::Object(parsed)) => ok(
                    "value",
                    leaves::tag(car_harness::codex::script(&parsed["cases"])),
                ),
                _ => rejected("cases are required", "request_failed"),
            }
        }
        _ => rejected("this call is not ported", NOT_PORTED),
    }
}

fn serve() -> i32 {
    // One line at a time, stdin locked only while a line is read and stdout only while a reply is written: an engine
    // step asks back on the same pipe, and so does a thread of an `app.*` step (seat ui6: the host's answer to
    // `surfaces`), and a P12 worker writes its own asks beside the tick thread's (seat proxy5h2).
    while let Some(line) = car_harness::engine::read_line() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        // S2.2's calls read the line as Python's json.loads does (NaN, lone surrogates), which serde refuses.
        // The core proxy (lib.rs `coreproxy`, whose areas register there, not here) is asked first: its call name is
        // known only once the line is read, and a store row's text may hold another call's word.
        let core = if line.contains("\"coreproxy.") {
            car_harness::coreproxy_line(line)
        } else {
            None
        };
        let loose = if core.is_some() {
            core
        } else if line.contains("\"policy.batch\"") {
            car_harness::policy::answer(line)
        } else if line.contains("\"proxy.") {
            car_harness::proxy::line(line)
        } else {
            None
        };
        let (id, reply) = match serde_json::from_str::<serde_json::Value>(line) {
            _ if loose.is_some() => loose.unwrap_or((Value::Null, Value::Null)),
            Ok(request) if request.is_object() => {
                let id = request
                    .get("id")
                    .and_then(|value| value.as_i64())
                    .map_or(Value::Null, Value::from);
                (id, answer(&request, line))
            }
            Ok(_) => (
                Value::Null,
                rejected("request must be a JSON object", "request_failed"),
            ),
            Err(_) => (
                Value::Null,
                rejected("request must be JSON", "request_failed"),
            ),
        };
        let envelope = object([("id", id), ("reply", reply)]);
        // A text holding half of a pair cannot be written as itself: it goes as its escape, as ensure_ascii writes it.
        let text = to_string(&envelope, &Options::wire())
            .or_else(|_| to_string(&envelope, &Options::new()))
            .unwrap_or_else(|_| "{\"id\": null, \"reply\": {\"ok\": false}}".into());
        let mut stdout = std::io::stdout().lock();
        if writeln!(stdout, "{text}")
            .and_then(|_| stdout.flush())
            .is_err()
        {
            return 1;
        }
    }
    0
}

/// Seat R0: allocations are counted for `bench tick` (src/bench/alloc.rs). The counting allocator exists in this binary
/// alone, never in a shipped crate; while it is not counting it costs one relaxed load per allocation.
#[global_allocator]
static COUNTING: car_harness::bench::alloc::Counting = car_harness::bench::alloc::Counting;

fn main() {
    // The real-engine guard (car-platform `realengine`): the harness is test-only, so no engine or app of this PC is
    // ever found, listed or started from it, whatever environment a diff gives it.
    // SAFETY: the first statement of main, before any thread exists.
    unsafe { std::env::set_var(car_brand::names::ENV_CAR_NO_REAL_ENGINE, "1") };
    // A thread with the stack for a deeply nested document (car_machine::stack).
    car_machine::stack::run_deep(run);
}

fn run() {
    // Where a diff names a folder for it, a registry of this process's own: setup looks there for another installation,
    // and a developer's PC has one.
    if let Err(reason) = car_platform::registry::private_for_this_process() {
        eprintln!("car-harness: {reason}");
        std::process::exit(2);
    }
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("serve") => std::process::exit(serve()),
        // Seat R0: the baseline's Rust side (src/bench/mod.rs).
        Some("bench") => std::process::exit(car_harness::bench::run(&arguments[1..])),
        // The emulation ratchet (src/ratchet.rs): the counts against the baseline file, or the file rewritten.
        Some("ratchet") => std::process::exit(car_harness::ratchet::run(&arguments[1..])),
        _ => {
            eprintln!(
                "usage: car-harness serve | bench tick|host|stats ... | ratchet [--write-baseline --base COMMIT]"
            );
            std::process::exit(2);
        }
    }
}
