//! The command line's own `uninstall` keeps settings, history and logs, as the setup's does, and deletes them only where
//! `--purge` is given (STANDARDS D10; the maintainer, 2026-12-27). Until v0.6.28 it deleted all of them unless it was told
//! `--keep-state`.

mod twin_machine;

use std::path::{Path, PathBuf};

use twin_machine::{Knobs, Recording, cli, fresh, guards, machine};

/// What `words` answered on a fresh installation with settings, a record file and a log, and which of the three are left.
fn uninstalled(place: &Path, name: &str, words: &[&str]) -> (i32, String, String, [bool; 3]) {
    let home = fresh(place, name);
    let text = home.to_string_lossy().into_owned();
    let asked = machine(Knobs::new(), Recording::new(), car_watcher::api::null, &[]);
    let (code, out, _) = cli(&asked, &["--quiet", "--home", &text, "install"]);
    assert_eq!(code, 0, "{out}");
    let files: [PathBuf; 3] = [
        home.join("config").join("settings.json"),
        home.join("config").join("state.sqlite"),
        home.join("logs").join("auto-resume.log"),
    ];
    std::fs::write(&files[0], b"{}").unwrap();
    std::fs::write(&files[2], b"a line").unwrap();
    assert!(files[1].is_file());
    let mut argv = vec!["--quiet", "--home", &text, "uninstall"];
    argv.extend_from_slice(words);
    let (code, out, err) = cli(&asked, &argv);
    (code, out, err, files.map(|each| each.is_file()))
}

#[test]
fn an_uninstall_keeps_the_data_unless_it_is_told_to_purge() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("keeps");
    for (name, words, left) in [
        ("plain", &[][..], [true, true, true]),
        ("keep-state", &["--keep-state"][..], [true, true, true]),
        ("keep-logs", &["--keep-logs"][..], [true, true, true]),
        ("both", &["--keep-state", "--keep-logs"][..], [true; 3]),
        ("purge", &["--purge"][..], [false, false, false]),
        (
            "purge-but-logs",
            &["--purge", "--keep-logs"][..],
            [false, false, true],
        ),
    ] {
        let (code, out, err, found) = uninstalled(&place, name, words);
        assert_eq!((code, found), (0, left), "{name}: {out}{err}");
        assert_eq!(
            out.contains("kept your settings and pending recoveries in "),
            left[1],
            "{name}: {out}"
        );
    }
    // Both answers at once: refused with exit 2 before anything is removed, in either order.
    for (name, words) in [
        ("purge-keep", ["--purge", "--keep-state"]),
        ("keep-purge", ["--keep-state", "--purge"]),
    ] {
        let (code, out, err, found) = uninstalled(&place, name, &words);
        assert_eq!((code, found), (2, [true; 3]), "{name}: {out}{err}");
        assert!(
            err.contains("argument --purge: not allowed with argument --keep-state"),
            "{name}: {err}"
        );
        assert!(!out.contains("removed:"), "{name}: {out}");
    }
    twin_machine::nothing_else_reached(&place);
}
