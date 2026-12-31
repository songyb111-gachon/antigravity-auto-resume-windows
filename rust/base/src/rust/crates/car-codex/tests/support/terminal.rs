//! A terminal client keeps its own conversation, even with the same binary,
//! package family, databases, account and desktop session.
use super::{
    THREAD,
    desktop::{Stand, main_path, row},
};
use car_codex::{system::System, transport::Backend};
use std::{path::Path, sync::Arc};

pub fn shell_parent(stand: &mut Stand, pid: i64) {
    stand
        .rows
        .push(row(pid, 1, r"C:\Windows\System32\cmd.exe", 80, false));
    stand.unlisted = Some(pid); // shells aren't part of the desktop inventory
}

pub fn check(home: &Path, path: &str) {
    let main = main_path("26.1218.6710.0");
    let lock = home
        .join("thread-writer-locks")
        .join(format!("{THREAD}.lock"));
    let mut errors = Vec::new();
    for (case, alias, server, client) in [
        ("app listens", false, false, true),
        ("shared databases", true, true, false),
        ("alias alone", true, false, false),
        ("alias connects to app", true, false, true),
        ("exited shell", true, false, false),
        ("service", true, false, false),
    ] {
        let mut rows = vec![row(10, 1, &main, 100, true), row(20, 50, path, 90, alias)];
        if case == "service" {
            rows.push(row(50, 1, r"C:\Windows\System32\services.exe", 80, false));
        }
        if server {
            rows.push(row(21, 10, path, 120, false));
        }
        let mut stand = Stand::new(rows, if server { &[20, 21] } else { &[20] });
        if !matches!(case, "service" | "exited shell") {
            shell_parent(&mut stand, 50);
        } else {
            stand.unlisted = Some(50);
        }
        stand.signed_engines.push(path.into());
        stand.set_lock(&lock.to_string_lossy(), vec![(20, 90)]);
        if client {
            stand.client_listener = Some((20, 10));
        }
        let app = stand.process_identity(&10.into()).unwrap();
        let mut backend = Backend::new(Arc::new(stand), &home.to_string_lossy(), path, true, "1");
        let word = backend.loaded(THREAD, &app).unwrap();
        let paired = backend.recovery_identity(Some(THREAD)).unwrap();
        if word != if server { "elsewhere" } else { "unknown" }
            || (paired != car_machine::json::Value::Null) != server
            || backend.app_look != Some(if server { "matched" } else { "unmatched" })
            || backend.app_unmatched_reason() != "app_server_unmatched"
        {
            errors.push((case, word, backend.app_look, backend.app_unmatched_reason()));
        }
    }
    assert!(errors.is_empty(), "{errors:?}");
}
