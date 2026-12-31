//! Rust twin of what seat amend2 dropped from tests/test_desktop_shortcut.py on the Rust core (tests/tag_amendments.json
//! class W-d; DECISIONS.md "Two maintainer answers", 2026-12-01): EngineTests
//! `test_uninstall_leaves_anothers_and_goes_on_past_one_it_cannot_read` patches `pwsh.run` to answer 1, so the shortcut
//! cannot be read, and car-core-stub cannot see that patch. Here car-bin's `uninstall --keep-state` runs in process
//! (tests/twin_machine) and the Desktop removal is car-platform's own `uninstall_desktop` with a shell that answers
//! 1 (the patch's answer, nothing read): another installation's shortcut is left as it is, and a shortcut that
//! cannot be read is a warning the uninstall goes on past (exit 0), never a removal.

mod twin_machine;

use std::path::Path;

use twin_machine::{Knobs, Recording, cli, fresh, guards, machine};

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn uninstall_leaves_anothers_and_goes_on_past_one_it_cannot_read() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("desktop");
    let desktop = place.join("Desktop");
    std::fs::create_dir_all(&desktop).unwrap();
    let link = car_platform::shortcut::desktop_path().expect("the scratch Desktop");
    assert!(
        link.starts_with(&desktop),
        "not on a scratch Desktop: {link:?}"
    );
    // Another's shortcut at the name: one that opens a program of another installation.
    let theirs = fresh(&place, "theirs");
    let program = theirs.join("program.exe");
    std::fs::write(&program, b"MZ").unwrap();
    car_platform::shortcut::install_desktop(
        &car_platform::shortcut::SystemShell,
        &theirs,
        &program,
        "",
        None,
        None,
        "theirs",
    )
    .expect("another's shortcut is made");
    let before = std::fs::read(&link).unwrap();
    let home = fresh(&place, "home");

    let outside = Recording::new();
    let asked = machine(Knobs::new(), outside.clone(), car_watcher::api::null, &[]);
    let (code, out, _) = cli(
        &asked,
        &["--home", &text(&home), "uninstall", "--keep-state"],
    );
    assert_eq!(
        (code, std::fs::read(&link).unwrap()),
        (0, before.clone()),
        "{out}"
    );
    assert!(!out.contains("desktop shortcut"), "{out}");

    *outside.desktop_shell.lock().unwrap() = Some(1);
    let (code, out, _) = cli(
        &asked,
        &["--home", &text(&home), "uninstall", "--keep-state"],
    );
    assert_eq!((code, std::fs::read(&link).unwrap()), (0, before), "{out}");
    assert!(out.contains("warning:"), "{out}");
    assert!(
        out.contains("ChatGPT/Codex files and repositories were not touched"),
        "it went on: {out}"
    );
    assert_eq!(outside.called("desktop_uninstall").len(), 2);
    twin_machine::nothing_else_reached(&place);
}
