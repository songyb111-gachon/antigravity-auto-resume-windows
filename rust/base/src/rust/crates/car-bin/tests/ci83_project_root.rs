//! Seat ci83: the project root car-bin finds from its own program is spelled as v0.6.26's `config.PROJECT_ROOT` is - the
//! module's path through `Path.resolve()`, so the long names. std's `current_exe` (GetModuleFileNameW) gives the path the
//! program was started by, an 8.3 one where it was started through one: on a GitHub runner, whose TEMP is
//! C:\Users\RUNNER~1\..., runtime.json's `plugin_root`, setup's lines and the Dashboard's path came out short in Rust and
//! long in the reference (rustdiff SetupDiff, DeepManifest, ActivateDiff on run 47724252353).

use std::path::PathBuf;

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

fn long(path: &std::path::Path) -> String {
    let found = std::fs::canonicalize(path).expect("the folder is there");
    let found = found.to_string_lossy();
    found.strip_prefix(r"\\?\").unwrap_or(&found).to_owned()
}

#[test]
fn the_root_of_a_program_started_by_its_short_spelling_is_the_long_one() {
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "car-ci83 an installation with a long name {}",
        std::process::id()
    )));
    let bin = scratch.0.join("app").join("bin");
    std::fs::create_dir_all(&bin).expect("a scratch installation");
    let exe = bin.join("codex-auto-resume.exe");
    std::fs::write(&exe, b"MZ").expect("a stand-in program");
    let want = long(&scratch.0.join("app"));
    assert_eq!(
        car_bin::setup::project_root_of(&exe).to_string_lossy(),
        want.as_str()
    );
    let Some(short) = short_path(&exe) else {
        eprintln!(
            "no 8.3 name for {:?}: this volume keeps none, so only the long spelling was held",
            scratch.0
        );
        return;
    };
    assert_eq!(
        car_bin::setup::project_root_of(&short).to_string_lossy(),
        want.as_str(),
        "the root of {short:?}"
    );
    assert_eq!(car_bin::setup::resolved_root(""), "", "no root given");
}
