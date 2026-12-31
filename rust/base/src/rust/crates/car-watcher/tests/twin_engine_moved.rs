//! Rust twin of the pairing's "engine moved" decision in tests/test_doctor_engine_elsewhere.py (seat heldfix, second
//! pass; tests/tag_amendments.json class W-d). The tag's AnotherOfficialEngineTests and StillAProblemTests run `doctor`
//! over stand-ins for Windows' signature answer, the process list and the engines' checks; whether the doctor looks
//! again on another engine is `App.engine_moved()`, and which engine it finds then is discovery's. Both run here on the
//! tag's inputs, unit by unit: car-watcher `enginemoved` (the named rule, the official filter over a [`System`] whose
//! `signer` answers as the tag's `authenticode.signer` stub, the file stamp) and car-config `discover_codex_exe` over a
//! scratch `%LOCALAPPDATA%` (the builds in bin, the engines the app runs, the engine checks). No guarded end-to-end run:
//! every guarded run sets `CODEX_AUTO_RESUME_CODEX_EXE`, which names an engine. What follows the decision - the look
//! again (`pairing_of`, twin_pairing_again.rs) and the doctor's and status' lines (car-bin twin_doctor_elsewhere.rs) -
//! is held where it is run.

use std::path::Path;
use std::sync::{Arc, Mutex};

use car_codex::errors::Result;
use car_codex::pairing::OPENAI_SIGNER;
use car_codex::system::System;
use car_machine::json::Value;
use car_watcher::enginemoved::{Moved, file_stamp, moved, named, served_elsewhere};

type Signer = std::result::Result<String, Option<&'static str>>;

/// Windows as the tag's SignedEngineCase stubs it: the app's package engine signed by OpenAI, every other file
/// unsigned, `refused` the refusal Windows gives a path.
struct World {
    local: String,
    signed: Vec<String>,
    refused: Vec<(String, Signer)>,
    asked: Mutex<Vec<String>>,
}

impl World {
    fn new(local: &str) -> World {
        World {
            local: local.to_owned(),
            signed: Vec::new(),
            refused: Vec::new(),
            asked: Mutex::new(Vec::new()),
        }
    }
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
    fn signer(&self, path: &str) -> Signer {
        self.asked.lock().unwrap().push(path.to_owned());
        if let Some((_, answer)) = self.refused.iter().find(|(each, _)| each == path) {
            return answer.clone();
        }
        if self.signed.iter().any(|each| each == path) {
            return Ok(OPENAI_SIGNER.to_owned());
        }
        Err(Some("unsigned"))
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

fn scratch(name: &str) -> std::path::PathBuf {
    let folder =
        std::env::temp_dir().join(format!("car-heldfix-moved-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    // The long spelling, never TEMP's 8.3 one (a runner's RUNNER~1): the app's engines come from its process list, whose
    // image paths are long, and v0.6.26 compares them with the resolved builds in bin by normcase alone.
    let long = std::fs::canonicalize(&folder).unwrap();
    let long = long.to_string_lossy();
    std::path::PathBuf::from(long.strip_prefix(r"\\?\").unwrap_or(&long))
}

fn write(path: &Path, bytes: &str) -> String {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
    path.to_string_lossy().into_owned()
}

/// The app's package engine (`package_engine`): a codex.exe of its own in a WindowsApps folder, outside the official
/// one (the official engine answers are kept by file, so each case has its own).
fn package(folder: &Path, name: &str) -> String {
    write(
        &folder
            .join("WindowsApps")
            .join(format!("OpenAI.Codex_26.1027.3384.0_x64__{name}"))
            .join("app")
            .join("resources")
            .join("codex.exe"),
        &format!("MZ-{name}"),
    )
}

/// A build in `%LOCALAPPDATA%\OpenAI\Codex\bin\<hex>`.
fn build(local: &Path, hex: &str) -> String {
    write(
        &local
            .join("OpenAI")
            .join("Codex")
            .join("bin")
            .join(hex)
            .join("codex.exe"),
        &format!("MZ-{hex}"),
    )
}

fn nothing_named(_name: &str) -> Option<String> {
    None
}

#[test]
fn an_official_package_the_app_serves_from_moves_the_engine() {
    // test_the_app_serving_from_its_signed_package_is_no_problem, test_status_says_the_same
    let folder = scratch("official");
    let local = folder.join("local");
    let first = build(&local, "0123456789abcdef");
    let served = package(&folder, "signed");
    let mut world = World::new(&local.to_string_lossy());
    world.signed.push(served.clone());
    assert!(!named(None, &nothing_named), "no engine named");
    let elsewhere = served_elsewhere(&world, vec![served.clone()], false, &file_stamp);
    let stamp = file_stamp(&served).expect("the package's stamp");
    assert_eq!(
        elsewhere.into_iter().collect::<Vec<_>>(),
        vec![(served.to_lowercase(), stamp)]
    );
    let kept = file_stamp(&first);
    let found = moved(kept, kept, || {
        !served_elsewhere(&world, vec![served.clone()], false, &file_stamp).is_empty()
    });
    assert_eq!(found, Some(Moved::Elsewhere));
    assert_eq!(
        found.unwrap().line(),
        "the ChatGPT app runs its Codex server from another official Codex engine than the one found earlier; \
         looking for it again"
    );
    // test_an_app_serving_from_the_engine_found_says_what_it_always_said: no server elsewhere, nothing moved.
    assert_eq!(
        moved(kept, kept, || !served_elsewhere(
            &world,
            Vec::new(),
            false,
            &file_stamp
        )
        .is_empty()),
        None
    );
    // A served engine that cannot be stamped any more is left out.
    let gone = |_: &str| None;
    assert!(served_elsewhere(&world, vec![served.clone()], false, &gone).is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_server_not_signed_by_openai_does_not_move_it() {
    // test_a_server_not_signed_by_openai_is_still_reported (and SetupsLastWordTests.test_an_unofficial_one_still_warns:
    // the unsigned package found, no engine named): each refusal Windows gives, and another signer.
    let folder = scratch("unofficial");
    let local = folder.join("local");
    let first = build(&local, "0123456789abcdef");
    let kept = file_stamp(&first);
    let mut world = World::new(&local.to_string_lossy());
    let answers: [(&str, Signer); 5] = [
        ("unsigned", Err(Some("unsigned"))),
        ("invalid", Err(Some("signature_invalid"))),
        ("unreadable", Err(None)),
        ("engineunreadable", Err(Some("engine_unreadable"))),
        ("othersigner", Ok("Someone Else".to_owned())),
    ];
    for (name, answer) in answers {
        let served = package(&folder, name);
        world.refused.push((served.clone(), answer));
        let elsewhere = served_elsewhere(&world, vec![served.clone()], false, &file_stamp);
        assert!(elsewhere.is_empty(), "{name}: {elsewhere:?}");
        assert!(
            world.asked.lock().unwrap().contains(&served),
            "{name}: its signature was read"
        );
        assert_eq!(
            moved(kept, kept, || {
                !served_elsewhere(&world, vec![served.clone()], false, &file_stamp).is_empty()
            }),
            None,
            "{name}"
        );
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_named_engine_is_never_second_guessed() {
    // test_a_named_engine_is_never_second_guessed: `--codex-exe` (or CODEX_AUTO_RESUME_CODEX_EXE) names the build.
    let folder = scratch("named");
    let local = folder.join("local");
    let first = build(&local, "0123456789abcdef");
    let served = package(&folder, "signednamed");
    let mut world = World::new(&local.to_string_lossy());
    world.signed.push(served.clone());
    assert!(named(Some(&first), &nothing_named));
    let environment =
        |name: &str| (name == car_config::paths::ENV_CODEX_EXE).then(|| first.clone());
    assert!(named(None, &environment), "the environment names it too");
    assert!(
        !named(Some(""), &|_: &str| Some(String::new())),
        "an empty one names nothing"
    );
    let elsewhere = served_elsewhere(&world, vec![served.clone()], true, &file_stamp);
    assert!(elsewhere.is_empty());
    assert!(
        world.asked.lock().unwrap().is_empty(),
        "a named engine's served elsewhere is not even looked at"
    );
    let kept = file_stamp(&first);
    assert_eq!(
        moved(kept, kept, || {
            !served_elsewhere(&world, vec![served.clone()], true, &file_stamp).is_empty()
        }),
        None
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_engine_found_gone_or_replaced_moves_it_before_anything_is_asked() {
    let kept = Some((10, 20));
    for now in [Some((11, 20)), Some((10, 21)), None] {
        let found = moved(now, kept, || panic!("the app is not asked"));
        assert_eq!(found, Some(Moved::Replaced));
        assert_eq!(
            found.unwrap().line(),
            "the Codex engine found earlier is gone or was replaced; looking for it again"
        );
    }
}

/// discover_codex_exe as cliengine's `discover` calls it, over the scratch `%LOCALAPPDATA%`: the engines the app runs
/// (`running`), the engine checks (`failing` fail), asked of the app where `ask_app` (a second look after a move).
fn discovered(
    local: &Path,
    running: &[String],
    failing: &[String],
    ask_app: bool,
) -> std::result::Result<String, String> {
    let local = local.to_string_lossy().into_owned();
    let env = move |name: &str| (name == "LOCALAPPDATA").then(|| local.clone());
    let compatible = |path: &str| -> std::result::Result<(), String> {
        if failing.iter().any(|each| each.eq_ignore_ascii_case(path)) {
            Err("the engine failed its checks".to_owned())
        } else {
            Ok(())
        }
    };
    let listed = running.to_vec();
    let asked = move || Some(listed.clone());
    let os = car_config::Os::here(false, Arc::new(car_watcher::app::Probe));
    car_config::codex::discover_codex_exe(None, &compatible, Some(&asked), ask_app, true, &env, &os)
        .map_err(|error| format!("{error:?}"))
}

#[test]
fn discovery_itself_drives_the_build_in_bin_the_app_runs() {
    if !car_config::names::IS_CODEX {
        return;
    }
    // test_another_official_build_in_bin_is_found_by_discovery_itself: two builds in bin pass; the app runs the second.
    let folder = scratch("discovery");
    let local = folder.join("local");
    let first = build(&local, "0123456789abcdef");
    let other = build(&local, "fedcba9876543210");
    let chosen = discovered(&local, std::slice::from_ref(&other), &[], false).unwrap();
    assert!(chosen.eq_ignore_ascii_case(&other), "{chosen}");
    let chosen = discovered(&local, std::slice::from_ref(&first), &[], false).unwrap();
    assert!(chosen.eq_ignore_ascii_case(&first), "{chosen}");
    // Neither run by the app: ambiguous, refused.
    let refused = discovered(&local, &[], &[], false).unwrap_err();
    assert!(refused.contains("ambiguous"), "{refused}");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_signed_package_failing_its_engine_checks_leaves_the_build_that_passes() {
    if !car_config::names::IS_CODEX {
        return;
    }
    // test_a_signed_server_that_fails_its_engine_checks_is_still_reported: the engine moved (signed, unnamed), and
    // discovery asked again keeps the build in bin, so the app's server is still not matched.
    let folder = scratch("failing");
    let local = folder.join("local");
    let first = build(&local, "0123456789abcdef");
    let served = package(&folder, "signedfailing");
    let mut world = World::new(&local.to_string_lossy());
    world.signed.push(served.clone());
    let kept = file_stamp(&first);
    assert_eq!(
        moved(kept, kept, || {
            !served_elsewhere(&world, vec![served.clone()], false, &file_stamp).is_empty()
        }),
        Some(Moved::Elsewhere)
    );
    let again = discovered(
        &local,
        std::slice::from_ref(&served),
        std::slice::from_ref(&served),
        true,
    )
    .unwrap();
    assert!(again.eq_ignore_ascii_case(&first), "{again}");
    // Passing its checks, the package is the one found again.
    let again = discovered(&local, std::slice::from_ref(&served), &[], true).unwrap();
    assert!(again.eq_ignore_ascii_case(&served), "{again}");
    let _ = std::fs::remove_dir_all(&folder);
}
