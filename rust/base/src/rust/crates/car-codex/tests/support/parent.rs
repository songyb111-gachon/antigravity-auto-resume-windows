//! Answers and reasons of 97a6cfe67^ with no independent outside evidence.
//! Keep this replay usable on that parent as well as the current backend.
use super::{
    THREAD,
    desktop::{Stand, main_path, row},
};
use car_codex::{system::System, transport::Backend};
use car_machine::json::Value;
use std::{path::Path, sync::Arc};

pub fn without_outside_proof(home: &Path, engine: &str, other: &str) {
    let lock = home
        .join("thread-writer-locks")
        .join(format!("{THREAD}.lock"));
    let lock = lock.to_string_lossy();
    let mut backend = Backend::new(
        Arc::new(Stand::new(vec![], &[])),
        &home.to_string_lossy(),
        engine,
        false,
        "1",
    );
    // The old desktop stands: two children, a helper, competing builds,
    // the lone survivor of a restart and a terminal with the same image.
    for (version, helper) in [
        ("26.930.2377.0", false),
        ("26.1117.4957.0", true),
        ("26.1215.5372.0", true),
    ] {
        let main = main_path(version);
        for (shape, holders, required, pinned, look, why) in [
            ("pair", &[20][..], false, false, "matched", None),
            ("pair", &[20, 21], true, false, "matched", None),
            ("pair", &[], false, false, "matched", None),
            ("pair", &[], true, false, "unmatched", None),
            ("one", &[], false, false, "matched", None),
            ("one", &[22], false, false, "unmatched", None),
            ("outside", &[22], false, false, "unmatched", None),
            (
                "update",
                &[23],
                true,
                true,
                "unmatched",
                Some("named_engine"),
            ),
            ("update", &[20, 23], true, false, "matched", None),
        ] {
            let mut rows = vec![row(10, 1, &main, 100, true), row(22, 1, engine, 140, false)];
            if helper {
                rows.push(row(11, 10, &main, 110, true));
            }
            if shape != "outside" {
                rows.push(row(21, 10, engine, 120, false));
            }
            if matches!(shape, "pair" | "update") {
                rows.push(row(20, if helper { 11 } else { 10 }, engine, 130, false));
            }
            if shape == "update" {
                rows.push(row(23, 10, other, 150, false));
            }
            let mut stand = Stand::new(rows, holders);
            stand.signed_engines = vec![engine.into(), other.into()];
            let app = stand.process_identity(&10.into()).unwrap();
            let stand = Arc::new(stand);
            backend.system = stand.clone();
            backend.require_holder = required;
            backend.named_engine = pinned;
            backend.served_elsewhere.clear();
            for (owners, answer) in [
                (
                    vec![],
                    if look == "matched" {
                        "notLoaded"
                    } else {
                        "unknown"
                    },
                ),
                (
                    vec![(20, 130)],
                    if matches!(shape, "pair" | "update") && !pinned {
                        "loaded"
                    } else {
                        "unknown"
                    },
                ),
                (
                    vec![(21, 120)],
                    if shape != "outside" && !pinned {
                        "loaded"
                    } else {
                        "unknown"
                    },
                ),
                (vec![(20, 131)], "unknown"),
                (vec![(20, 130), (21, 120)], "unknown"),
                (
                    vec![(22, 140)],
                    if holders.contains(&20) {
                        "elsewhere"
                    } else {
                        "unknown"
                    },
                ),
                (vec![(23, 150)], "unknown"),
            ] {
                stand.set_lock(&lock, owners.clone());
                let paired = backend.app_identity().unwrap();
                assert_eq!(paired.is_some(), look == "matched");
                let word = backend
                    .loaded(THREAD, paired.as_ref().unwrap_or(&app))
                    .unwrap();
                let reason = if pinned {
                    "app_server_unmatched:named_engine"
                } else {
                    "app_server_unmatched"
                };
                assert_eq!(
                    (
                        word,
                        backend.app_look,
                        backend.app_look_why,
                        backend.app_unmatched_reason()
                    ),
                    (answer, Some(look), why, reason),
                    "{version} {shape} {holders:?} {owners:?}"
                );
                let hint = shape == "update" && (pinned || owners == [(23, 150)]);
                assert_eq!(
                    backend.served_elsewhere,
                    if hint { vec![other] } else { vec![] },
                    "{shape} {holders:?} {owners:?}"
                );
            }
        }
    }
    // The same writer cannot prove a second home without its own lock.
    let other_home = home.join("other");
    let mut stand = Stand::new(
        vec![
            row(10, 1, &main_path("26.1215.5372.0"), 100, true),
            row(20, 10, engine, 130, false),
        ],
        &[],
    );
    stand.signed_engines.push(engine.into());
    stand.set_lock(&lock, vec![(20, 130)]);
    let mut second = Backend::new(
        Arc::new(stand),
        &other_home.to_string_lossy(),
        engine,
        true,
        "1",
    );
    assert_eq!(second.recovery_identity(Some(THREAD)).unwrap(), Value::Null);
    assert_eq!(second.app_unmatched_reason(), "app_server_unmatched");
}
