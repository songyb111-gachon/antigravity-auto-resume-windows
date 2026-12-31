//! v0.6.27 beta.3 (seat nusurf; NU11-13-DESIGN 1.8 and 1.7 "NU11-route-log", "NU11-route-ownreport"): what the engine log
//! and the command line's status say of an engine accepted on the second send route, and that the own report places
//! records under those words.
//!
//! The route is forced on in these tests by the argument the words take (`app_server`), as `Backend::last_route()` hands
//! it; the engine itself is nu11a's (tests/nu11_route.rs) and the engine-in-the-world cases are the diff family's. Nothing
//! here starts a process, reads this PC's Codex or touches the registry.

use car_control::ownreport::evidence;
use car_machine::json::Value;
use car_watcher::cliengine::{
    ENGINE_LOG_ROUTE_CHECKS_ONLY, ENGINE_LOG_ROUTE_COMPATIBLE, engine_log_words,
    kept_on_app_server, word_on,
};

/// The reference's `ENGINE_LOG_WORDS` and `ENGINE_LOG_CHECKS_ONLY` (runtime/app.py at v0.6.26), word by word.
const TAG: &[(&str, &str)] = &[
    (
        "verified",
        "is verified: its local checks pass, and the registry data in force verifies this build",
    ),
    (
        "structurally_compatible",
        "is compatible: its local checks pass (`codex queue` still offers --thread/--message), and the registry data in force does not verify this build",
    ),
    (
        "incompatible",
        "passes its local checks, but the registry data in force marks it incompatible; nothing is sent while that data is in force",
    ),
    (
        "checked",
        "is checked: its local checks pass, and the registry data in force records the maintainer's checks passing on this build; no real recovery has verified it yet",
    ),
];
const TAG_CHECKS_ONLY: &str =
    "passes its local checks (`codex queue` still offers --thread/--message)";
/// NU11-13-DESIGN 1.8, word for word.
const ROUTE_COMPATIBLE: &str = "is compatible: its local checks pass (`codex queue` no longer offers --thread/--message; Codex's app server offers thread/queue/add, so continuations go through it), and the registry data in force does not verify this build";
const ROUTE_CHECKS_ONLY: &str = "passes its local checks (Codex's app server offers thread/queue/add; `codex queue` no longer offers --thread/--message)";
/// Words the gate can answer that the table does not name: they fall to the checks-only form.
const OTHER_WORDS: &[Option<&str>] = &[None, Some("failed_here"), Some("unknown"), Some("")];

/// The line the watcher and the commands write round the words (maker.rs, cliengine.rs).
fn log_line(version: &str, words: &str) -> String {
    format!(
        "engine {version} {words}. Delivery is still proven per interruption before anything is marked resumed."
    )
}

#[test]
fn the_route_is_said_in_the_designs_words_and_only_there() {
    assert_eq!(ENGINE_LOG_ROUTE_COMPATIBLE, ROUTE_COMPATIBLE);
    assert_eq!(ENGINE_LOG_ROUTE_CHECKS_ONLY, ROUTE_CHECKS_ONLY);
    assert_eq!(
        engine_log_words(Some("structurally_compatible"), true),
        ROUTE_COMPATIBLE
    );
    for word in OTHER_WORDS {
        assert_eq!(engine_log_words(*word, true), ROUTE_CHECKS_ONLY, "{word:?}");
    }
}

#[test]
fn off_the_route_every_word_is_the_references() {
    for (word, said) in TAG {
        assert_eq!(engine_log_words(Some(word), false), *said, "{word}");
    }
    for word in OTHER_WORDS {
        assert_eq!(engine_log_words(*word, false), TAG_CHECKS_ONLY, "{word:?}");
    }
}

#[test]
fn a_word_the_route_cannot_have_is_said_as_it_was() {
    // The route is capped at COMPATIBLE and a registry INCOMPATIBLE still wins: those three say nothing of the queue.
    for word in ["verified", "checked", "incompatible"] {
        assert_eq!(
            engine_log_words(Some(word), true),
            engine_log_words(Some(word), false),
            "{word}"
        );
    }
}

fn reports(version: &str, line: &str) -> i64 {
    let body = evidence::body(version, &[], &[(1.0, line.to_owned())], None, &[]).expect("a body");
    let Value::Object(body) = &body else {
        panic!("{body:?}")
    };
    let Some(Value::Object(local)) = body.get("local_checks") else {
        panic!("no local_checks block")
    };
    match local.get("reports") {
        Some(Value::Int(count)) => count.to_string().parse().expect("a count"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_own_report_places_an_engine_under_each_sentence_the_watcher_can_write() {
    if !car_config::names::IS_CODEX {
        return;
    }
    let version = "codex-cli 0.200.0";
    // The reference's four, and the route's two: each is a line the engine passed its checks on.
    let mut sentences: Vec<&str> = TAG.iter().map(|(_, said)| *said).collect();
    sentences.push(TAG_CHECKS_ONLY);
    sentences.push(ENGINE_LOG_ROUTE_COMPATIBLE);
    sentences.push(ENGINE_LOG_ROUTE_CHECKS_ONLY);
    for said in sentences {
        let line = log_line(version, said);
        if said.starts_with("passes its local checks, but") {
            // The registry marks it incompatible: nothing was accepted on a verdict of the product's own, as before.
            assert_eq!(reports(version, &line), 0, "{said}");
        } else {
            assert_eq!(reports(version, &line), 1, "{said}");
        }
        // Another engine's line does not count for this one.
        assert_eq!(reports("codex-cli 0.201.0", &line), 0, "{said}");
    }
}

#[test]
fn a_sentence_that_is_not_the_watchers_is_not_placed() {
    let version = "codex-cli 0.200.0";
    let near = ROUTE_COMPATIBLE.replace("thread/queue/add", "thread/queue/adds");
    assert_eq!(reports(version, &log_line(version, &near)), 0);
    let near = ROUTE_CHECKS_ONLY.replace("Codex's app server", "Codex's server");
    assert_eq!(reports(version, &log_line(version, &near)), 0);
}

#[test]
fn the_registry_cannot_lift_the_route_above_compatible() {
    if !car_config::names::IS_CODEX {
        return;
    }
    let bundled = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../codex_auto_resume/data/codex_compat.json");
    let bundled = bundled.to_string_lossy().into_owned();
    let nowhere = std::env::temp_dir().join("car-nusurf-no-cache.json");
    let cache = nowhere.to_string_lossy().into_owned();
    // The bundled data marks this build VERIFIED on `codex queue`; a fixed moment inside its validity, so no day of the
    // calendar decides the test.
    let version = Value::from("codex-cli 0.153.4");
    let now = 1_796_083_200.0;
    let on_queue = word_on(&bundled, &cache, &version, "0.6.27", now, false);
    let on_route = word_on(&bundled, &cache, &version, "0.6.27", now, true);
    assert_eq!(on_queue, "verified", "the reference's word for this build");
    assert_eq!(on_route, "structurally_compatible");
    assert_eq!(
        engine_log_words(Some(on_route), true),
        ROUTE_COMPATIBLE,
        "so the log never says verified of an engine reached through the app server"
    );
    // A build the data does not list: nothing to lift either way, the checks-only word.
    let unlisted = Value::from("codex-cli 0.999.0");
    let plain = word_on(&bundled, &cache, &unlisted, "0.6.27", now, false);
    let routed = word_on(&bundled, &cache, &unlisted, "0.6.27", now, true);
    assert_eq!(plain, routed);
    assert_eq!(plain, "structurally_compatible");
}

#[test]
fn nothing_kept_is_not_the_second_route() {
    assert!(!kept_on_app_server());
}
