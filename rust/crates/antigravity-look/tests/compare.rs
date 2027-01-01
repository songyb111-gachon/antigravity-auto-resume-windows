use std::{os::windows::process::CommandExt, path::Path, process::Command};

fn compare(case: &str) {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.parent().unwrap().parent().unwrap();
    let repo = root.parent().unwrap();
    let scratch = root
        .join("target/scratch")
        .join(format!("look-{case}-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let mut cmd = Command::new(include!("../../python.in"));
    for name in [
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
    ] {
        cmd.env(name, &scratch);
    }
    let result = cmd
        .creation_flags(0x08000000)
        .env("PYTHONUTF8", "1")
        .env("PYTHONNOUSERSITE", "1")
        .env(
            "PYTHONPATH",
            std::env::join_paths([
                repo.join("src"),
                repo.join("advanced/src"),
                repo.join("tests"),
            ])
            .unwrap(),
        )
        .arg("-B")
        .arg(here.join("golden/compare.py"))
        .arg(env!("CARGO_BIN_EXE_antigravity-look"))
        .arg(&scratch)
        .arg(case)
        .output()
        .unwrap();
    std::fs::remove_dir(&scratch).unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
#[test]
fn empty() {
    compare("empty")
}
#[test]
fn live() {
    compare("live")
}
#[test]
fn journals() {
    compare("journals")
}
#[test]
fn damaged() {
    compare("damaged")
}
#[test]
fn populated() {
    compare("populated")
}
#[test]
fn many() {
    compare("many")
}
#[test]
fn unsigned_version() {
    assert!(
        host_proc::antigravity::installed_version(Path::new(env!(
            "CARGO_BIN_EXE_antigravity-look"
        )))
        .is_none()
    );
}
#[test]
fn ownership() {
    compare("ownership")
}
#[test]
fn conflict() {
    compare("conflict")
}
