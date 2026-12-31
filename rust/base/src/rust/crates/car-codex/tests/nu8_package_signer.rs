//! Seat nu-c (v0.6.27 beta, NO-UPKEEP-PLAN NU8; DECISIONS.md "The no-upkeep plan's questions" Q8): an engine signed by
//! the same signer as the installed Codex app package's main is official, beside the exact "OpenAI OpCo, LLC" (#58).
//!
//! Every file is a scratch file of this test (`%TEMP%\car-v0627-nu-c-nu8-<pid>`): the "WindowsApps" folder is the
//! scratch folder's (the stand-in's ProgramW6432), the package folders are the stand-in's `package_roots`, and every
//! signer is the stand-in's answer - nothing of this PC's packages, signatures or processes is read. The module state
//! (`pairing::reset`) is shared by the file's tests, so they run one at a time under one lock.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use car_codex::errors::{Error, Result};
use car_codex::pairing::{self, OPENAI_SIGNER, PACKAGE_SIGNER};
use car_codex::system::System;
use car_machine::json::Value;

const PUBLISHER: &str = "2p2nqsd0c76g0";
const RENAMED: &str = "OpenAI, L.L.C.";

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct World {
    program_files: String,
    roots: std::result::Result<Vec<String>, &'static str>,
    signers: HashMap<String, std::result::Result<String, Option<&'static str>>>,
    resolved: HashMap<String, String>,
    clock: f64,
    asked: Vec<String>,
    roots_asked: usize,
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
    // Seat nufix (REVIEW-nu NUR-N1): the stand-in's folders as the package manager would list them - the identity
    // name the folder's name starts with, from the Store where it is a package folder of the app's family in the
    // stand-in's WindowsApps (`pairing::package_app` of its main).
    fn package_records(&self, family: &str) -> Result<Vec<car_codex::system::PackageRecord>> {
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
                car_codex::system::PackageRecord {
                    name,
                    from_store: pairing::package_app(self, &main),
                    root,
                }
            })
            .collect())
    }
    // Seat nufix (REVIEW-nu NUR-N2): the identity of the stand-in's signer name alone.
    fn signer_identity(&self, path: &str) -> std::result::Result<String, Option<&'static str>> {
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
        std::env::temp_dir().join(format!("car-v0627-nu-c-nu8-{}-{name}", std::process::id()));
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

fn package_signer() -> (bool, String) {
    (true, PACKAGE_SIGNER.to_owned())
}

fn wrong() -> (bool, String) {
    (false, "wrong_signer".to_owned())
}

#[test]
fn an_engine_signed_as_the_app_package_main_is_official() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let (_scratch, stand, _package, main, engine) = world("same");
    sign(&stand, &engine, Ok(RENAMED));
    sign(&stand, &main, Ok(RENAMED));
    assert_eq!(official(&stand, &engine), package_signer());
    // The exact name is still the first answer, and asks nothing of the package.
    pairing::reset();
    sign(&stand, &engine, Ok(OPENAI_SIGNER));
    stand.world().roots_asked = 0;
    assert_eq!(
        official(&stand, &engine),
        (true, "openai_signature".to_owned())
    );
    assert_eq!(stand.world().roots_asked, 0);
}

#[test]
fn another_signer_no_package_or_an_unreadable_package_is_the_wrong_signer() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let (_scratch, stand, package, main, engine) = world("other");
    sign(&stand, &engine, Ok(RENAMED));
    sign(&stand, &main, Ok("Someone Else"));
    assert_eq!(official(&stand, &engine), wrong());
    // The main's signer compared exactly: case and a trailing dot are other names.
    for near in ["openai, l.l.c.", "OpenAI, L.L.C", "OpenAI, L.L.C. "] {
        pairing::reset();
        sign(&stand, &main, Ok(near));
        assert_eq!(official(&stand, &engine), wrong(), "{near}");
    }
    // No package, the package manager refusing, a main with no signature or one that cannot be read.
    for roots in [Ok(Vec::new()), Err("package_query_failed")] {
        pairing::reset();
        sign(&stand, &main, Ok(RENAMED));
        stand.world().roots = roots;
        assert_eq!(official(&stand, &engine), wrong());
    }
    stand.world().roots = Ok(vec![package.clone()]);
    for refused in [
        Err(Some("unsigned")),
        Err(Some("signature_untrusted")),
        Err(None),
    ] {
        pairing::reset();
        sign(&stand, &main, refused);
        assert_eq!(official(&stand, &engine), wrong());
    }
    // An empty signer on both sides is no signer.
    pairing::reset();
    sign(&stand, &engine, Ok(""));
    sign(&stand, &main, Ok(""));
    assert_eq!(official(&stand, &engine), wrong());
    // An engine whose signature is refused keeps its own reason; the package is not asked.
    pairing::reset();
    sign(&stand, &engine, Err(Some("unsigned")));
    sign(&stand, &main, Ok(RENAMED));
    stand.world().roots_asked = 0;
    assert_eq!(official(&stand, &engine), (false, "unsigned".to_owned()));
    assert_eq!(stand.world().roots_asked, 0);
}

#[test]
fn only_the_main_of_a_package_folder_counts() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let (scratch, stand, package, main, engine) = world("places");
    sign(&stand, &engine, Ok(RENAMED));
    // The main is not there.
    std::fs::remove_file(&main).expect("removed");
    sign(&stand, &main, Ok(RENAMED));
    assert_eq!(official(&stand, &engine), wrong());
    // A folder that is no Codex package folder in WindowsApps: another publisher, no version, outside WindowsApps.
    let pf = scratch.root.join("pf").join("WindowsApps");
    for folder in [
        pf.join("OpenAI.Codex_26.1200.1.0_x64__0000000000000"),
        pf.join(format!("OpenAI.Codex_x64__{PUBLISHER}")),
        pf.join(format!("OpenAI.Codex_26.1200.1.0_ia64__{PUBLISHER}")),
        scratch
            .root
            .join("elsewhere")
            .join(format!("OpenAI.Codex_26.1200.1.0_x64__{PUBLISHER}")),
    ] {
        pairing::reset();
        let other = file(&folder.join("app").join("ChatGPT.exe"), b"main");
        sign(&stand, &other, Ok(RENAMED));
        stand.world().roots = Ok(vec![text(&folder)]);
        assert_eq!(official(&stand, &engine), wrong(), "{}", folder.display());
    }
    // The main resolves somewhere else (a junction out of the package folder).
    pairing::reset();
    let main = file(Path::new(&main), b"main");
    let outside = file(&scratch.root.join("outside").join("ChatGPT.exe"), b"main");
    sign(&stand, &main, Ok(RENAMED));
    sign(&stand, &outside, Ok(RENAMED));
    stand.world().roots = Ok(vec![package.clone()]);
    stand
        .world()
        .resolved
        .insert(main.to_lowercase(), outside.clone());
    assert_eq!(official(&stand, &engine), wrong());
    // A folder outside WindowsApps whose main resolves into the package folder: named, it is no package's main.
    pairing::reset();
    stand.world().resolved.clear();
    let linked = scratch
        .root
        .join("linked")
        .join(format!("OpenAI.Codex_26.1200.1.0_x64__{PUBLISHER}"));
    let linked_main = file(&linked.join("app").join("ChatGPT.exe"), b"main");
    sign(&stand, &linked_main, Ok(RENAMED));
    stand.world().roots = Ok(vec![text(&linked)]);
    stand
        .world()
        .resolved
        .insert(linked_main.to_lowercase(), main.clone());
    assert_eq!(official(&stand, &engine), wrong());
    // Two packages (an update leaves the old one a while): either main's signer will do.
    pairing::reset();
    stand.world().resolved.clear();
    let old = pf.join(format!("OpenAI.Codex_26.1100.1.0_arm64__{PUBLISHER}"));
    let old_main = file(&old.join("app").join("ChatGPT.exe"), b"old main");
    sign(&stand, &old_main, Ok("Someone Else"));
    stand.world().roots = Ok(vec![text(&old), package]);
    assert_eq!(official(&stand, &engine), package_signer());
}

#[test]
fn the_engine_is_read_once_and_the_package_followed_on_every_ask() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let (_scratch, stand, package, main, engine) = world("cache");
    sign(&stand, &engine, Ok(RENAMED));
    sign(&stand, &main, Ok(RENAMED));
    assert_eq!(official(&stand, &engine), package_signer());
    assert_eq!(official(&stand, &engine), package_signer());
    let engine_reads = |stand: &Stand| {
        stand
            .world()
            .asked
            .iter()
            .filter(|each| **each == engine.to_lowercase())
            .count()
    };
    let main_reads = |stand: &Stand| {
        stand
            .world()
            .asked
            .iter()
            .filter(|each| **each == main.to_lowercase())
            .count()
    };
    // Seat nufix (REVIEW-nu NUR-N2): the engine's signature is read twice on the first ask - its signer's name for
    // the exact OpenAI rule, then its whole identity - and never again while its file stays the same.
    assert_eq!((engine_reads(&stand), main_reads(&stand)), (2, 1));
    // The app removed: the next ask says so, with no new read of the engine.
    stand.world().roots = Ok(Vec::new());
    assert_eq!(official(&stand, &engine), wrong());
    // Installed again: official again, the engine still not read again.
    stand.world().roots = Ok(vec![package]);
    assert_eq!(official(&stand, &engine), package_signer());
    assert_eq!(engine_reads(&stand), 2);
    // A main whose signature cannot be read yet is asked again after a minute, not before.
    pairing::reset();
    sign(&stand, &main, Err(Some("signature_unreadable")));
    assert_eq!(official(&stand, &engine), wrong());
    sign(&stand, &main, Ok(RENAMED));
    stand.world().clock += 30.0;
    assert_eq!(official(&stand, &engine), wrong());
    stand.world().clock += 31.0;
    assert_eq!(official(&stand, &engine), package_signer());
    // A main signed by someone else is kept with the file: a changed answer is not seen until the file changes.
    pairing::reset();
    sign(&stand, &main, Ok("Someone Else"));
    assert_eq!(official(&stand, &engine), wrong());
    sign(&stand, &main, Ok(RENAMED));
    stand.world().clock += 120.0;
    assert_eq!(official(&stand, &engine), wrong());
    std::fs::write(&main, b"a newer main").expect("rewritten");
    assert_eq!(official(&stand, &engine), package_signer());
}
