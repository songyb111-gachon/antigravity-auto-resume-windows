//! Every sentence of the log is the one 0.1.4 writes: our file laid over the shared table, and the table under it.
use car_config::logbook::{Clock, render, skipped};
use car_machine::{
    json::{self, Value},
    pyval,
};
use std::{os::windows::process::CommandExt, path::Path, process::Command};

// Each row: thread, code, reason, detail, the line. A skip's code is null: turn, reason and kind come after it.
const ORACLE: &str = r#"
import json
from antigravity_auto_resume import logbook as L
T = "0a1b2c3d-1f6b-4c3d-9e21-5b7a90c4d112"
rows = [[t, c, r, d, L.render(t, c, r, d)] for c, r in [*L._MESSAGES, ("resumed", "odd_reason"), ("odd", None)]
        for t, d in ((T, "abcdef0123456789"), (None, 7)) if "detail_time" not in L._MESSAGES.get((c, r), "")]
rows += [[T, None, r, k, L.skipped(T, T, r, k)] for r in [*L.SKIP_WORDS, None, "odd"] for k in (None, "originator x")]
print(json.dumps(rows))
"#;

struct Utc;
impl Clock for Utc {
    fn now(&self) -> f64 {
        0.0
    }
    fn utc_offset(&self, _: i64) -> Option<i32> {
        Some(0)
    }
}

#[test]
fn every_line_of_the_log_is_the_published_one() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap()
        .join("src");
    let done = Command::new(include!("../../../python.in"))
        .args(["-B", "-c", ORACLE])
        .env("PYTHONUTF8", "1")
        .env("PYTHONPATH", source)
        .creation_flags(0x0800_0000)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{said}");
    let rows = json::from_slice(&done.stdout)
        .unwrap()
        .into_array()
        .unwrap();
    assert!(rows.len() > 180, "{}", rows.len());
    for row in rows {
        let row = row.into_array().unwrap();
        let [thread, code, reason, detail, line] = &row[..] else {
            panic!("{row:?}")
        };
        let ours = if matches!(code, Value::Null) {
            skipped(thread, thread, reason, detail)
        } else {
            render(thread, code, reason, detail, &Utc)
        };
        let ours = ours.unwrap();
        let lower = ours.to_ascii_lowercase();
        for word in ["codex", "openai", "chatgpt"] {
            assert!(!lower.contains(word), "{code:?} {reason:?}");
        }
        assert_eq!(ours, pyval::text(line).unwrap(), "{code:?} {reason:?}");
    }
    // The two the watcher writes by itself (0.1.4's runtime/loop.py); the shared core holds its lines to these rows.
    let row = |key| {
        car_config::names::THIS
            .entries()
            .find(|(name, _)| *name == key)
            .map(|(_, v)| v)
    };
    assert_eq!(row("log_home"), Some("this Desktop home"));
    assert_eq!(row("log_adapter"), Some("initialising Antigravity adapter"));
}

// Include the inherited rows too. A new sentence may have no Python counterpart yet.
#[rustfmt::skip]
#[path = "../../../../base/src/rust/crates/car-config/src/logbook_gen.rs"]
mod inherited;

#[test]
fn inherited_log_entries_cannot_name_another_product() {
    let clean = |line: String| {
        let lower = line.to_ascii_lowercase();
        for word in ["codex", "openai", "chatgpt"] {
            assert!(!lower.contains(word), "{line}");
        }
    };
    let empty = Value::Null;
    for &(code, reason, _) in inherited::MESSAGES {
        let reason = reason.map_or(Value::Null, Value::from);
        clean(render(&empty, &code.into(), &reason, &1.into(), &Utc).unwrap());
    }
    for &(reason, _) in inherited::SKIP_WORDS {
        clean(skipped(&empty, &empty, &reason.into(), &empty).unwrap());
    }
}
