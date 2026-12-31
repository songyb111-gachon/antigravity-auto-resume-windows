mod support;
use antigravity_plugin::holders::{Kind, holders};
use std::{fs, process::Stdio};
use support::*;

#[test]
fn running_starter_and_spawned_core_are_both_reported() {
    let test = Scratch::new();
    let home = test.0.join("home");
    let plugin = test.0.join("plugin");
    let starter = plugin.join(r"mcp\run_mcp.exe");
    fs::create_dir_all(starter.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_mcp"), &starter).unwrap();
    let core = home.join(r"app\bin\antigravity-auto-resume.exe");
    fs::create_dir_all(core.parent().unwrap()).unwrap();
    assert!(
        hidden("rustc")
            .arg("--edition=2024")
            .arg("tests/support/core.rs")
            .arg("-o")
            .arg(&core)
            .env("TMP", &test.0)
            .env("TEMP", &test.0)
            .status()
            .unwrap()
            .success()
    );
    let mut child = test
        .command(&starter)
        .arg(&home)
        .env("TEST_MODE", "wait")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    until(|| home.join("ready").exists());
    // On a busy PC programs come and go while the list is made, and one look may stay incomplete: setup asks again too.
    let mut found = None;
    until(|| {
        found = holders(&home, &plugin);
        found.is_some()
    });
    fs::write(home.join("release"), b"").unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(37));
    let found = found.expect("Windows could not complete the holder inventory");
    for path in [starter, core] {
        assert!(
            found
                .iter()
                .any(|h| h.program == path && h.id.created > 0 && h.kind == Kind::Antigravity),
            "{found:?}"
        );
    }
}
