//! Seat ci83: the saved accounts folder's `confined` under a parent written in its 8.3 spelling, as a GitHub runner's
//! TEMP (C:\Users\RUNNER~1\...) and many people's are. v0.6.26's `authfile.confined` resolves the folder and its parent
//! with `Path.resolve()` (non-strict `os.path.realpath`): both come back long, a missing tail as written, so a folder
//! that is not there yet under a short-spelled parent is confined. Rust's std canonicalize failed on the missing folder
//! and fell back to the short spelling as written, against a parent resolved long: False (rustdiff
//! diffs_advaccount_files.AuthFileActsDiff, owned-folder case "missing", on CI run 47724252353).

use std::path::PathBuf;

use car_adv_codex::codex::authfile::confined;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The 8.3 spelling of the existing `path`, as cmd's `%~sI` gives it, or None where the volume keeps none (a ReFS or Dev
/// Drive, or 8.3 names turned off) and the answer is the path as written. Asked of cmd, not of the Windows API: a test
/// makes no Windows call of its own (car-platform holds them) and adds no `unsafe` line for the ratchet.
fn short_path(path: &std::path::Path) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let shown = std::process::Command::new("cmd")
        .raw_arg(format!(
            "/d /c for %I in (\"{}\") do @echo %~sI",
            path.display()
        ))
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .expect("cmd answers");
    let short = PathBuf::from(String::from_utf8_lossy(&shown.stdout).trim());
    (shown.status.success() && short.as_os_str() != path.as_os_str() && short.exists())
        .then_some(short)
}

#[test]
fn a_folder_under_a_short_spelled_parent_is_confined_whether_or_not_it_is_there() {
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "car-ci83 accounts parent with a long name {}",
        std::process::id()
    )));
    std::fs::create_dir_all(scratch.0.join("there")).expect("a scratch folder");
    // The long spelling holds on any volume.
    assert!(confined(&scratch.0.join("missing")));
    assert!(confined(&scratch.0.join("there")));
    let Some(short) = short_path(&scratch.0) else {
        eprintln!(
            "no 8.3 name for {:?}: this volume keeps none, so only the long spelling was held",
            scratch.0
        );
        return;
    };
    assert!(
        confined(&short.join("missing")),
        "a missing folder under {short:?}"
    );
    assert!(
        confined(&short.join("there")),
        "a folder that is there under {short:?}"
    );
    // The tag's own answer for a folder whose LAST name is short: it resolves to its long name, which is not the name it
    // stands under, so it is not confined (the same False the reference gives).
    assert!(!confined(&short), "the short-spelled folder itself");
}
