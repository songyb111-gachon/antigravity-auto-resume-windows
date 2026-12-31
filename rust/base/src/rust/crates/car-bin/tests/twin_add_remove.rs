//! Rust twins of what seat amend2 dropped from tests/test_add_remove.py on the Rust core (tests/tag_amendments.json
//! class W-d; DECISIONS.md "Two maintainer answers", 2026-12-01): WiringTests `test_the_engines_uninstall_removes_the_entry_
//! and_says_so` and `test_asked_to_keep_the_entry_the_engines_uninstall_leaves_it_for_the_installer` read the Apps entry
//! back from a registry of the test's own (`startup._winreg` patched), which car-core-stub never writes - each of its
//! processes has a private registry of its own. Here car-bin's `uninstall --keep-state` runs in process
//! (tests/twin_machine) over this process's private registry, the entry written by car-platform's own `register`: the
//! uninstall removes it and says so; asked to keep it (CODEX_AUTO_RESUME_KEEP_ENTRY) it leaves it for the installer and
//! says nothing of it, and asked nothing it removes it.

mod twin_machine;

use std::path::Path;

use car_platform::addremove::{KEEP_ENTRY_ENV, read, register};
use twin_machine::{Knobs, Recording, cli, fresh, guards, machine, registry};

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn entry_there() -> bool {
    read(&registry(), "standard")
        .expect("the private registry reads")
        .is_some()
}

#[test]
fn the_engines_uninstall_removes_the_entry_unless_asked_to_keep_it() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("addremove");
    let home = fresh(&place, "home");
    // The kept uninstaller an installation leaves (nothing is registered without it).
    let kept = car_platform::addremove::kept_script(&home);
    std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
    std::fs::write(&kept, b"# the kept uninstaller").unwrap();
    let enter = || {
        register(
            &registry(),
            &home,
            "standard",
            &["standard", "advanced"],
            "1.2.3",
            Some("Codex Auto Resume"),
        )
        .expect("the entry is written");
        assert!(entry_there());
    };
    let uninstall = |extra: &[(&str, &str)]| {
        let asked = machine(
            Knobs::new(),
            Recording::new(),
            car_watcher::api::null,
            extra,
        );
        cli(
            &asked,
            &["--home", &text(&home), "uninstall", "--keep-state"],
        )
    };

    enter();
    let (code, out, _) = uninstall(&[]);
    assert_eq!(code, 0, "{out}");
    assert!(!entry_there(), "{out}");
    assert!(out.contains("entry in Add or remove programs"), "{out}");

    enter();
    let (code, out, _) = uninstall(&[(KEEP_ENTRY_ENV, "1")]);
    assert_eq!(code, 0, "{out}");
    assert!(entry_there(), "the engine removed it early: {out}");
    assert!(!out.contains("entry in Add or remove programs"), "{out}");
    let (code, out, _) = uninstall(&[]);
    assert_eq!(code, 0, "{out}");
    assert!(!entry_there(), "asked nothing, it still removes it: {out}");
    twin_machine::nothing_else_reached(&place);
}
