#![allow(dead_code)]
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub const STOP: &str = env!("CARGO_BIN_EXE_on_stop");
pub const RELAY: &str = env!("CARGO_BIN_EXE_relay");
pub const HOME: &str = "ANTIGRAVITY_AUTO_RESUME_HOME";
pub const FALLBACK: &str = "ANTIGRAVITY_AUTO_RESUME_RELAY_HOME";
pub const ADDRESS: &str = "ANTIGRAVITY_LS_ADDRESS";
pub const ID: &str = "0a1b2c3d-0001-4000-8000-000000000001";
pub const MARK: &str = "[antigravity-auto-resume:abababababababab]";

pub fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap()
}

pub fn hidden(program: impl AsRef<Path>) -> Command {
    let mut cmd = Command::new(program.as_ref());
    cmd.creation_flags(0x08000000).stdin(Stdio::null());
    cmd
}

pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> Self {
        let root = repo()
            .join("rust/target/scratch")
            .join(antigravity_io::nonce().unwrap());
        fs::create_dir_all(&root).unwrap();
        Self(antigravity_io::home::resolved(&root).unwrap())
    }

    pub fn command(&self, program: impl AsRef<Path>) -> Command {
        let mut cmd = hidden(program);
        for key in [
            "USERPROFILE",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
        ] {
            cmd.env(key, &self.0);
        }
        cmd.env_remove(HOME)
            .env_remove(FALLBACK)
            .env_remove(ADDRESS)
            .env("ANTIGRAVITY_HOME", self.0.join("desktop"))
            .current_dir(&self.0);
        cmd
    }

    pub fn python(&self, script: &Path) -> Command {
        let python: std::path::PathBuf = include!("../../../python.in");
        let mut cmd = self.command(python.to_str().unwrap());
        cmd.env("PYTHONUTF8", "1")
            .env("PYTHONNOUSERSITE", "1")
            .env(
                "PYTHONPATH",
                std::env::join_paths([repo().join("src"), repo().join("advanced/src")]).unwrap(),
            )
            .args(["-B", "-s"])
            .arg(script)
            .arg(repo());
        cmd
    }

    pub fn reference(&self, role: &str) -> Command {
        let mut cmd =
            self.python(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference.py"));
        cmd.arg(role);
        cmd
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let claims = self.0.join("relay/claims");
        if let Ok(entries) = fs::read_dir(claims) {
            for item in entries.flatten() {
                if item.file_type().unwrap().is_file() {
                    let mut permissions = item.metadata().unwrap().permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    permissions.set_readonly(false);
                    let _ = fs::set_permissions(item.path(), permissions);
                }
            }
        }
        for _ in 0..250 {
            if fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        if !std::thread::panicking() {
            panic!("scratch cleanup failed");
        }
    }
}

pub fn until(mut yes: impl FnMut() -> bool) {
    let start = Instant::now();
    while !yes() {
        assert!(
            start.elapsed() < Duration::from_secs(90),
            "no answer in time"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub fn publish_retry(
    folders: &antigravity_io::relay::Folders,
    mut make: impl FnMut(
        app_antigravity::relay::document::Identity,
    ) -> app_antigravity::relay::watcher::Draft,
) -> app_antigravity::relay::Outcome {
    use antigravity_io::{
        clock::{Clock, SystemClock},
        relay::watcher::Watcher,
    };
    use app_antigravity::relay::{Outcome, Refusal};
    let watcher = Watcher::new(folders, &SystemClock);
    for attempt in 1..=3 {
        until(|| folders.status(|| SystemClock.wall()).identity().is_some());
        let Some(live) = folders.status(|| SystemClock.wall()).identity() else {
            continue;
        };
        match watcher.publish(make(live), Some(true), 50.0) {
            Ok(wait) => return wait.finish(),
            Err(Outcome::Refused(Refusal::RelayChanged)) if attempt < 3 => continue,
            Err(other) => return other,
        }
    }
    panic!("relay stayed stale across 3 publish attempts");
}
