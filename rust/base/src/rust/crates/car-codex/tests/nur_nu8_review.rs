//! Seat nur (a reproducing review of nu-a, nu-b and nu-c before beta.2): NU8 (seat nu-c, `pairing::official_engine`'s
//! `package_signer`) - which codex.exe outside the official folder, NOT signed "OpenAI OpCo, LLC", is trusted.
//!
//! The stand-in is seat nu-c's own (`tests/nu8_package_signer.rs`, copied): every file a scratch file of this test, every
//! signer, package folder and environment value the stand-in's - nothing of this PC's packages or signatures is read.
//! The first test holds what must not change (v0.6.26's exact name first); the others failed where NU8 trusted more
//! than "the same publisher as the Codex app this person installed from the Store" - fixed by seat nufix (NUR-N1, N2),
//! they run by default.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use car_codex::errors::{Error, Result};
use car_codex::pairing::{self, OPENAI_SIGNER};
use car_codex::system::{PackageRecord, System};
use car_machine::json::Value;

const PUBLISHER: &str = "2p2nqsd0c76g0";

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct World {
    program_files: String,
    roots: std::result::Result<Vec<String>, &'static str>,
    signers: HashMap<String, std::result::Result<String, Option<&'static str>>>,
    resolved: HashMap<String, String>,
    clock: f64,
    asked: Vec<String>,
    roots_asked: usize,
    /// Seat nufix: the package manager's records, where the world names them (else its roots, read as the harness does).
    records: Option<Vec<PackageRecord>>,
    /// Seat nufix: whole signer identities by file (else the signer name's alone).
    identities: HashMap<String, String>,
}

struct Stand(Mutex<World>);

impl Stand {
    fn world(&self) -> std::sync::MutexGuard<'_, World> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl System for Stand {
    fn env(&self, name: &str) -> Option<String> {
        name.eq_ignore_ascii_case("ProgramW6432")
            .then(|| self.world().program_files.clone())
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> Result<Value> {
        Err(Error::Os)
    }
    fn signer(&self, path: &str) -> std::result::Result<String, Option<&'static str>> {
        let mut world = self.world();
        world.asked.push(path.to_lowercase());
        world
            .signers
            .get(&path.to_lowercase())
            .cloned()
            .unwrap_or(Err(Some("unsigned")))
    }
    fn own_pid(&self) -> i64 {
        4242
    }
    fn monotonic(&self) -> f64 {
        self.world().clock
    }
    fn resolve(&self, text: &str) -> Option<String> {
        let world = self.world();
        Some(
            world
                .resolved
                .get(&text.to_lowercase())
                .cloned()
                .unwrap_or_else(|| text.to_owned()),
        )
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        let mut world = self.world();
        world.roots_asked += 1;
        world.roots.clone().map_err(Error::Adapter)
    }
    fn package_records(&self, family: &str) -> Result<Vec<PackageRecord>> {
        if let Some(records) = self.world().records.clone() {
            return Ok(records);
        }
        let roots = self.package_roots(family)?;
        Ok(roots
            .into_iter()
            .map(|root| {
                let main = format!("{}\\app\\ChatGPT.exe", root.trim_end_matches('\\'));
                let name = Path::new(&root)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.split('_').next())
                    .unwrap_or("")
                    .to_owned();
                PackageRecord {
                    name,
                    from_store: pairing::package_app(self, &main),
                    root,
                }
            })
            .collect())
    }
    fn signer_identity(&self, path: &str) -> std::result::Result<String, Option<&'static str>> {
        if let Some(identity) = self.world().identities.get(&path.to_lowercase()).cloned() {
            return Ok(identity);
        }
        self.signer(path).map(|name| format!("subject:{name}"))
    }
}

struct Scratch {
    root: PathBuf,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn file(path: &Path, bytes: &[u8]) -> String {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(path, bytes).expect("the file");
    text(path)
}

/// A scratch world: an engine outside the official folder, and one installed package whose main is a file.
fn world(name: &str) -> (Scratch, Stand, String, String, String) {
    let root =
        std::env::temp_dir().join(format!("car-v0627-nur-nu8-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let program_files = root.join("pf");
    let package = program_files
        .join("WindowsApps")
        .join(format!("OpenAI.Codex_26.1200.1.0_x64__{PUBLISHER}"));
    let main = file(&package.join("app").join("ChatGPT.exe"), b"main");
    let engine = file(&root.join("elsewhere").join("codex.exe"), b"engine");
    let stand = Stand(Mutex::new(World {
        program_files: text(&program_files),
        roots: Ok(vec![text(&package)]),
        signers: HashMap::new(),
        resolved: HashMap::new(),
        clock: 1000.0,
        asked: Vec::new(),
        roots_asked: 0,
        records: None,
        identities: HashMap::new(),
    }));
    pairing::reset();
    (Scratch { root }, stand, text(&package), main, engine)
}

fn sign(stand: &Stand, path: &str, signer: std::result::Result<&str, Option<&'static str>>) {
    stand
        .world()
        .signers
        .insert(path.to_lowercase(), signer.map(str::to_owned));
}

fn official(stand: &Stand, engine: &str) -> (bool, String) {
    pairing::official_engine(stand, engine)
}

#[test]
fn the_package_signer_follows_the_declared_application() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let (_scratch, stand, package, old, engine) = world("moved");
    let root = Path::new(&package);
    let main = file(&root.join(r"desktop\New.exe"), b"main");
    file(
        &root.join("AppxManifest.xml"),
        br#"<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
      <Applications><Application Id="App" Executable="desktop\New.exe"/></Applications></Package>"#,
    );
    sign(&stand, &old, Ok("Other"));
    sign(&stand, &main, Ok("Current"));
    sign(&stand, &engine, Ok("Current"));
    assert_eq!(
        official(&stand, &engine),
        (true, pairing::PACKAGE_SIGNER.into())
    );
    assert!(!pairing::app_signed_by(&stand, "subject:Other"));
}

/// Holds (no finding): the exact OpenAI name is the first answer and asks nothing of any package; a resembling name on
/// the engine alone is the wrong signer.
#[test]
fn the_exact_openai_rule_is_first_and_unchanged() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let (_scratch, stand, _package, main, engine) = world("exact");
    sign(&stand, &main, Ok("Someone Else"));
    sign(&stand, &engine, Ok(OPENAI_SIGNER));
    stand.world().roots = Err("package_query_failed");
    assert_eq!(
        official(&stand, &engine),
        (true, "openai_signature".to_owned())
    );
    assert_eq!(stand.world().roots_asked, 0);
    for near in [
        "OpenAI OpCo LLC",
        "OpenAI OpCo, LLC ",
        "openai opco, llc",
        "OpenAI OpCo, LLC.",
    ] {
        pairing::reset();
        stand.world().roots = Ok(Vec::new());
        sign(&stand, &engine, Ok(near));
        assert_eq!(
            official(&stand, &engine),
            (false, "wrong_signer".to_owned()),
            "{near}"
        );
    }
}

/// NUR-N1 (fixed by seat nufix; DECISIONS.md "REVIEW-nu's findings"): the trust rests on the package manager's own
/// record - the app's identity name, installed from the Store (not a developer-mode registration, not sideloaded:
/// install.ps1's filter), its folder as the package manager names it - never on a WindowsApps folder an environment
/// variable names.
#[test]
fn a_package_folder_named_only_by_the_environment_does_not_make_any_signer_official() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let (scratch, stand, package, main, engine) = world("environment");
    sign(&stand, &main, Ok("Any Code Signing Customer Ltd"));
    sign(&stand, &engine, Ok("Any Code Signing Customer Ltd"));
    let program_files = stand.world().program_files.clone();
    assert!(
        !program_files
            .to_lowercase()
            .starts_with(r"c:\program files")
    );
    let record = |name: &str, root: &str, from_store: bool| PackageRecord {
        name: name.to_owned(),
        root: root.to_owned(),
        from_store,
    };
    // The folder the environment's WindowsApps names, registered in developer mode or sideloaded: never.
    stand.world().records = Some(vec![record("OpenAI.Codex", &package, false)]);
    assert_eq!(
        official(&stand, &engine),
        (false, "wrong_signer".to_owned()),
        "trusted through a WindowsApps folder that only the environment names ({program_files})"
    );
    // Another app's Store package of the family's listing: never.
    pairing::reset();
    stand.world().records = Some(vec![record("Some.OtherApp", &package, true)]);
    assert_eq!(
        official(&stand, &engine),
        (false, "wrong_signer".to_owned())
    );
    // The Store's package whose main resolves outside its folder (a link): never.
    pairing::reset();
    let elsewhere = file(
        &scratch.root.join("elsewhere-main").join("ChatGPT.exe"),
        b"other",
    );
    sign(&stand, &elsewhere, Ok("Any Code Signing Customer Ltd"));
    stand.world().records = Some(vec![record("OpenAI.Codex", &package, true)]);
    stand
        .world()
        .resolved
        .insert(main.to_lowercase(), elsewhere.clone());
    assert_eq!(
        official(&stand, &engine),
        (false, "wrong_signer".to_owned())
    );
    // The Store's own package of the app, its main inside it: trusted wherever the environment points - the package
    // manager names the folder (a Store app moved to another drive included).
    pairing::reset();
    stand.world().resolved.clear();
    stand.world().program_files = text(&scratch.root.join("somewhere-else"));
    assert_eq!(
        official(&stand, &engine),
        (true, pairing::PACKAGE_SIGNER.to_owned())
    );
    // The package manager unable to answer: never.
    pairing::reset();
    stand.world().records = None;
    stand.world().roots = Err("package_query_failed");
    assert_eq!(
        official(&stand, &engine),
        (false, "wrong_signer".to_owned())
    );
}

/// NUR-N2 (fixed by seat nufix): the signer is compared as a whole - the certificate's entire subject and its chain to
/// a trusted root (car-platform `authenticode::signer_identity`) - so a certificate that only carries the main's common
/// name ("Microsoft Corporation" here) is not the main's signer.
#[test]
fn a_main_signed_by_a_platform_signer_does_not_make_that_signers_files_official() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let (scratch, _stand, package, main, _engine) = world("platform");
    let renamed = file(
        &scratch.root.join("tools").join("codex.exe"),
        b"a renamed platform tool",
    );
    let stand = Stand(Mutex::new(World {
        program_files: text(&scratch.root.join("pf")),
        roots: Ok(vec![package]),
        signers: HashMap::new(),
        resolved: HashMap::new(),
        clock: 1000.0,
        asked: Vec::new(),
        roots_asked: 0,
        records: None,
        identities: HashMap::new(),
    }));
    sign(&stand, &main, Ok("Microsoft Corporation"));
    sign(&stand, &renamed, Ok("Microsoft Corporation"));
    let mut cases = vec![
        // another organisation's certificate with the same common name, the same chain
        (
            "O=Elsewhere, CN=Microsoft Corporation/CN=Some CA/CN=Some Root",
            false,
        ),
        // the same subject through another chain (another issuer, another root)
        (
            "O=Microsoft Corporation, CN=Microsoft Corporation/CN=Other CA/CN=Other Root",
            false,
        ),
        // the same subject, a chain one link short
        (
            "O=Microsoft Corporation, CN=Microsoft Corporation/CN=Some Root",
            false,
        ),
    ];
    // Only the very same subject through the very same chain is the main's signer (by design: then it is).
    cases.push((
        "O=Microsoft Corporation, CN=Microsoft Corporation/CN=Some CA/CN=Some Root",
        true,
    ));
    for (identity, official_now) in cases {
        pairing::reset();
        stand.world().identities.insert(
            main.to_lowercase(),
            "O=Microsoft Corporation, CN=Microsoft Corporation/CN=Some CA/CN=Some Root".to_owned(),
        );
        stand
            .world()
            .identities
            .insert(renamed.to_lowercase(), identity.to_owned());
        assert_eq!(
            official(&stand, &renamed).0,
            official_now,
            "a file of the main's common name, signed as {identity}"
        );
    }
}
