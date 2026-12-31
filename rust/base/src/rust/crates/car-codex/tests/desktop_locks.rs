//! Exercise the real backend's discovery-to-lock boundary on a scratch engine and synthetic
//! Restart Manager answers. Only --version and queue --help can run here. No real Codex home.

#[path = "support/desktop.rs"]
mod desktop;
#[path = "support/lock_age.rs"]
mod lock_age;
#[path = "support/outside.rs"]
mod outside;
#[path = "support/parent.rs"]
mod parent;
#[path = "support/terminal.rs"]
mod terminal;
#[path = "support/trees.rs"]
mod trees;
#[path = "support/two_mains.rs"]
mod two_mains;

use std::sync::Arc;

use car_codex::transport::Backend;
use desktop::{Stand, home, main_path, row};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version") {
        println!("codex-cli 0.0.0-pairing-test");
        return;
    }
    if args.iter().any(|arg| arg == "--help") && args.iter().any(|arg| arg == "queue") {
        println!("Usage: codex queue --thread <THREAD> --message <MESSAGE>");
        return;
    }
    assert!(!args.iter().any(|arg| arg == "queue" || arg == "app-server"));
    let scratch = home();
    let folder = scratch.join("thread-writer-locks");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join(format!("{THREAD}.lock")), []).unwrap();
    let file = scratch.join("codex.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &file).unwrap();
    let path = file.to_string_lossy();
    let second = scratch.join("UpDaTeD").join("codex.exe");
    std::fs::create_dir(second.parent().unwrap()).unwrap();
    std::fs::copy(&file, &second).unwrap();
    let updated = second.to_string_lossy();
    let app = main_path("26.1215.5372.0");
    let rows = vec![
        row(10, 1, &app, 100, true),
        row(11, 10, &app, 110, true),
        row(21, 10, &path, 120, false),    // exec-server
        row(20, 11, &path, 130, false),    // app-server
        row(22, 1, &path, 140, false),     // separate CLI session
        row(23, 11, &updated, 150, false), // a different build during an update
    ];
    let mut stand = Stand::new(rows, &[20]);
    let lock = folder
        .join(format!("{THREAD}.lock"))
        .to_string_lossy()
        .into_owned();
    stand.signed_engines = vec![path.to_string(), updated.to_string()];
    let stand = Arc::new(stand);
    let mut backend = Backend::new(
        stand.clone(),
        &scratch.to_string_lossy(),
        &path,
        true,
        "0.6.27",
    );
    let identity = backend.app_identity().unwrap().expect("paired app");
    assert_eq!(backend.server_holds, Some(true));
    for (locks, expected) in [
        (vec![(20, 130)], "loaded"),
        (vec![], "notLoaded"),
        (vec![(20, 131)], "unknown"), // reused pid
        (vec![(21, 120)], "loaded"),  // the sibling owns this conversation
        (vec![(20, 130), (21, 120)], "unknown"),
        (vec![(22, 140)], "elsewhere"),
    ] {
        stand.set_lock(&lock, locks.clone());
        assert_eq!(
            backend.loaded(THREAD, &identity).unwrap(),
            expected,
            "{locks:?}"
        );
    }
    stand.set_lock(&lock, vec![(20, 130)]);
    for (pid, born, image) in [
        (20, 131, path.as_ref()),
        (20, 130, updated.as_ref()),
        (10, 101, app.as_str()),
    ] {
        *stand.switch.lock().unwrap() = Some((
            pid,
            car_codex::system::object(vec![
                ("pid", pid.into()),
                ("created", born.into()),
                ("path", image.to_lowercase().as_str().into()),
            ]),
        ));
        assert_eq!(
            backend.loaded(THREAD, &identity).unwrap(),
            "unknown",
            "changed PID {pid}, {born}, {image}"
        );
    }
    assert_eq!(backend.loaded("invalid", &identity).unwrap(), "unknown");
    for holders in [vec![], vec![20, 21], vec![21]] {
        *stand.holders.lock().unwrap() = holders;
        assert_eq!(backend.loaded(THREAD, &identity).unwrap(), "loaded");
    }
    *stand.holders.lock().unwrap() = vec![];
    assert!(backend.app_identity().unwrap().is_none());
    assert_ne!(
        backend.recovery_identity(Some(THREAD)).unwrap(),
        car_machine::json::Value::Null
    );
    let second_home = scratch.join("other");
    std::fs::create_dir_all(second_home.join("thread-writer-locks")).unwrap();
    let mut other = Backend::new(
        stand.clone(),
        &second_home.to_string_lossy(),
        &path,
        true,
        "1",
    );
    assert_eq!(
        other.recovery_identity(Some(THREAD)).unwrap(),
        car_machine::json::Value::Null
    );
    assert_eq!(other.loaded(THREAD, &identity).unwrap(), "unknown");
    *stand.holders.lock().unwrap() = vec![23];
    backend.named_engine = true;
    assert!(backend.app_identity().unwrap().is_none());
    assert_eq!(backend.app_look_why, Some("named_engine"));
    assert_eq!(backend.served_elsewhere, vec![updated.to_string()]);
    assert_eq!(backend.codex_exe, path);
    assert_eq!(backend.loaded(THREAD, &identity).unwrap(), "unknown");
    backend.named_engine = false;
    *stand.holders.lock().unwrap() = vec![20, 23];
    let mixed = backend.app_identity().unwrap().unwrap();
    stand.set_lock(&lock, vec![(23, 150)]);
    assert_eq!(backend.loaded(THREAD, &mixed).unwrap(), "unknown");
    assert_eq!(backend.served_elsewhere, vec![updated.to_string()]);
    let Some(car_machine::json::Value::Object(layout)) = backend.layout.as_deref() else {
        panic!("missing layout")
    };
    assert_eq!(layout.get("database_holders"), Some(&2.into()));
    drop(backend);
    // The exec-server a restart left, alone, with nobody seen holding the databases: paired and not proven. The conversation
    // is loaded only where that very process holds its lock, so the app-server that comes next is never mistaken for it.
    let mut left = Stand::new(
        vec![
            row(10, 1, &app, 100, true),
            row(21, 10, &path, 120, false),
            row(22, 1, &path, 140, false),
        ],
        &[],
    );
    left.signed_engines = vec![path.to_string()];
    let left = Arc::new(left);
    let mut backend = Backend::new(
        left.clone(),
        &scratch.to_string_lossy(),
        &path,
        false, // as the product asks: a holder is wanted, not required
        "0.6.27",
    );
    let identity = backend
        .app_identity()
        .unwrap()
        .expect("the one engine there is");
    assert_eq!(backend.server_holds, Some(false));
    for (locks, expected) in [
        (vec![], "notLoaded"),
        (vec![(20, 130)], "unknown"), // the app-server, started since
        (vec![(22, 140)], "unknown"), // a terminal's session: not told apart without proof
    ] {
        left.set_lock(&lock, locks.clone());
        assert_eq!(
            backend.loaded(THREAD, &identity).unwrap(),
            expected,
            "{locks:?}"
        );
    }
    let result = std::panic::catch_unwind(|| {
        two_mains::check(&scratch, &path, &updated);
        parent::without_outside_proof(&scratch, &path, &updated);
        outside::refreshed_descendants(&scratch, &path, &updated);
        outside::check(&scratch, &path);
        outside::discovery(&scratch, &path);
        terminal::check(&scratch, &path);
        trees::trees(&path);
        lock_age::check(&scratch, &path);
    });
    std::fs::remove_dir_all(scratch).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
    println!("ok   exactly one writer with the paired server identity is loaded");
}
