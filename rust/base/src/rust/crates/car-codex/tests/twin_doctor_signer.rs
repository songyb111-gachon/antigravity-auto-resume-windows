//! Rust twin of what seat amend dropped from tests/test_doctor_engine_elsewhere.py on the Rust core
//! (tests/tag_amendments.json class W-d; DECISIONS.md "Two maintainer answers", 2026-12-01). Its cases stand in for Windows'
//! signature answer (`authenticode.signer`), the process list and the identities the pairing confirms: Python patches no
//! program of the Rust core can reach. car-codex asks each of a [`System`]; here a System of the twin's own answers.
//! The behaviour held: a codex.exe outside the official folder is an official engine by OpenAI's own signature alone
//! (AnotherOfficialEngineTests: the app serving from its signed package is no problem); another signer, or a signature
//! Windows cannot vouch for, is not (StillAProblemTests: a server not signed by OpenAI is still reported); and an
//! answer Windows may change is kept a minute only.

use std::path::Path;

use car_codex::errors::Result;
use car_codex::pairing::{OPENAI_SIGNER, PASSING_SECONDS, official_engine};
use car_codex::system::System;
use car_machine::json::Value;

struct World {
    local: String,
    signer: std::result::Result<String, Option<&'static str>>,
}

impl System for World {
    fn env(&self, name: &str) -> Option<String> {
        name.eq_ignore_ascii_case("LOCALAPPDATA")
            .then(|| self.local.clone())
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> Result<Value> {
        Ok(Value::Null)
    }
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        self.signer.clone()
    }
    fn own_pid(&self) -> i64 {
        4242
    }
    fn monotonic(&self) -> f64 {
        1000.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

/// A codex.exe of its own (each case a file of its own: the answers are kept by file) in a package folder, outside
/// the official one.
fn package_engine(folder: &Path, name: &str) -> String {
    let path = folder
        .join("WindowsApps")
        .join(name)
        .join("app")
        .join("resources")
        .join("codex.exe");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, format!("MZ-{name}")).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn a_codex_outside_the_official_folder_is_official_by_openais_signature_alone() {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-amend-signer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let local = folder.join("local").to_string_lossy().into_owned();
    let world = |signer| World {
        local: local.clone(),
        signer,
    };
    let signed = package_engine(&folder, "signed");
    assert_eq!(
        official_engine(&world(Ok(OPENAI_SIGNER.into())), &signed),
        (true, "openai_signature".into())
    );
    let other = package_engine(&folder, "other");
    assert_eq!(
        official_engine(&world(Ok("Someone Else".into())), &other),
        (false, "wrong_signer".into())
    );
    let untrusted = package_engine(&folder, "untrusted");
    assert_eq!(
        official_engine(&world(Err(Some("signature_untrusted"))), &untrusted),
        (false, "signature_untrusted".into())
    );
    let unreadable = package_engine(&folder, "unreadable");
    assert_eq!(
        official_engine(&world(Err(None)), &unreadable),
        (false, "signature_unreadable".into())
    );
    assert_eq!(PASSING_SECONDS, 60.0);
    let _ = std::fs::remove_dir_all(&folder);
}
