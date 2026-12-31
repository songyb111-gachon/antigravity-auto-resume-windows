//! `plugin_setup`'s commands where something is in the way: a folder that is somebody's is not claimed, a switch that
//! was not made is not said to be, and an edition that could not be entered starts nothing (REV-INST-1, WCORE-1,
//! REV-INST-3, and `enter-edition` for REV-INST-2). In process on tests/twin_machine's host, outside and private
//! registry, as twin_cli.rs runs the command line.

#[path = "setup_refusals/installation.rs"]
mod installation;
#[path = "setup_refusals/retries.rs"]
mod retries;
#[path = "setup_refusals/sign_in.rs"]
mod sign_in;
mod twin_machine;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use car_bin::cli::{Io, Machine};
use car_policy::plug::{Edition, Guarded, HookFailed, Plug};
use twin_machine::{Knobs, Recording, fresh, guards, machine, registry};

fn held() -> std::sync::MutexGuard<'static, ()> {
    twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A machine whose runtime home is `home`.
fn on(host: &Arc<Knobs>, home: &Path, factory: car_watcher::api::Factory) -> Machine {
    let home = home.to_string_lossy().into_owned();
    machine(
        Arc::clone(host),
        Recording::new(),
        factory,
        &[
            (car_bin::setup::ENV_RUNTIME_HOME, &home),
            (car_bin::setup::ENV_ENGLISH, "1"),
        ],
    )
}

/// `codex-auto-resume <words>` as the installer and the skill start it: (code, stdout, stderr).
fn asked(machine: &Machine, words: &[&str]) -> (i32, String, String) {
    let all: Vec<String> = words.iter().map(|each| (*each).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = {
        let mut io = Io {
            out: &mut out,
            err: &mut err,
            silent: false,
        };
        car_bin::roles::dispatch(machine, &[], &all, &mut io, &mut std::io::empty())
    };
    (
        code,
        String::from_utf8_lossy(&out).replace("\r\n", "\n"),
        String::from_utf8_lossy(&err).replace("\r\n", "\n"),
    )
}

/// What an installation has where `setup` looks for one, and nothing that could run.
fn laid_out(place: &Path, name: &str) -> PathBuf {
    // Setup registers the long path even when Windows gives the runner an 8.3 TEMP.
    let place = car_bin::setup::resolved_root(place.to_str().unwrap());
    let home = fresh(Path::new(&place), name);
    for file in [
        "runtime/python.exe",
        "runtime/pythonw.exe",
        "app/bin/CodexAutoResume.exe",
        "app/src/codex_auto_resume/__init__.py",
    ] {
        let file = home.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, b"").unwrap();
    }
    home
}

#[test]
fn a_new_setup_fixture_inherits_neither_sign_in_nor_the_apps_entry() {
    use car_platform::{addremove, startup};

    let _one = held();
    let place = guards("previous-setup");
    let home = laid_out(&place, "registered");
    let script = addremove::kept_script(&home);
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(script, "# kept").unwrap();
    let here = on(&Knobs::new(), &home, car_watcher::api::null);
    let edition = here.host.edition_name();
    let entries = || {
        (
            startup::current_value(&registry()).unwrap(),
            addremove::read(&registry(), &edition).unwrap(),
        )
    };
    let answer = asked(&here, &["setup"]);
    let (run, apps) = entries();
    assert!(
        run.is_some() && addremove::owned(apps.as_deref(), &home),
        "{answer:?}"
    );

    // The previous test may finish with both entries still installed.
    guards("next-setup");
    assert_eq!(entries(), (None, None));
}

#[test]
fn a_folder_with_somebodys_app_in_it_is_not_claimed_however_it_is_spelled() {
    let _one = held();
    let place = guards("refusals");
    let host = Knobs::new();
    for name in ["app", "App", "Runtime", "runtimes", "Accounts", "LOGS"] {
        let home = fresh(&place, "claimed");
        let theirs = home.join(name).join("notes.txt");
        std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        std::fs::write(&theirs, b"somebody's").unwrap();
        let (code, out, _) = asked(&on(&host, &home, car_watcher::api::null), &["claim-home"]);
        assert_eq!(code, 1, "{name}: {out}");
        assert!(out.starts_with("not-owned\n"), "{name}: {out}");
        assert!(out.ends_with(&format!("\n{name}\n")), "{name}: {out}");
        assert!(!home.join(".owned-by-codex-auto-resume").exists(), "{name}");
    }
    // A folder with files of somebody's that no installation touches is claimed, as before.
    let home = fresh(&place, "claimed");
    std::fs::write(home.join("notes.txt"), b"somebody's").unwrap();
    let (code, out, _) = asked(&on(&host, &home, car_watcher::api::null), &["claim-home"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("claimed\n"), "{out}");
}

#[test]
fn standalone_setup_claims_before_the_first_launcher_write() {
    let _one = held();
    let place = guards("refusals");
    let host = Knobs::new();
    let home = laid_out(&place, "no-marker");
    let marker = home.join(".owned-by-codex-auto-resume");
    std::fs::create_dir(&marker).unwrap();
    let here = on(&host, &home, car_watcher::api::null);
    let (code, out, err) = asked(&here, &["setup", "--keep-state"]);
    assert!(!home.join("runtime.json").exists(), "{out}{err}");
    assert_ne!(code, 0);
    assert!(host.launched.lock().unwrap().is_empty());
    std::fs::remove_dir(marker).unwrap();
    std::fs::create_dir(home.join("runtime.json")).unwrap();
    let (code, _, _) = asked(&here, &["setup", "--keep-state"]);
    assert_ne!(code, 0);
    assert!(home.join(".owned-by-codex-auto-resume").is_file());
}

#[test]
fn a_switch_that_was_refused_is_not_said_to_be_made() {
    let _one = held();
    let place = guards("refusals");
    let host = Knobs::new();
    // The state cannot be opened: a folder where the database should be.
    let home = fresh(&place, "unopened");
    std::fs::create_dir_all(home.join("config").join("state.sqlite")).unwrap();
    let here = on(&host, &home, car_watcher::api::null);
    for (word, said) in [
        ("disable", "Auto resume is off"),
        ("enable", "Auto resume is on"),
    ] {
        let (code, out, err) = asked(&here, &[word]);
        assert_eq!(code, 1, "{word}: {out}{err}");
        assert!(!out.contains(said), "{word}: {out}");
        assert!(err.starts_with("error: "), "{word} says why: {err}");
    }
    assert!(
        host.launched.lock().unwrap().is_empty(),
        "no watcher starts"
    );
    // Where the switch is made it is said, as before.
    let home = fresh(&place, "opened");
    let here = on(&host, &home, car_watcher::api::null);
    let (code, out, err) = asked(&here, &["disable"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Auto resume is off"), "{out}");
}

#[test]
fn an_uninstall_leaves_the_sign_in_choice_before_it_takes_the_start_away() {
    let _one = held();
    let place = guards("refusals");
    let registry = registry();
    let host = Knobs::new();
    let home = fresh(&place, "sign-in");
    let words = home.to_string_lossy().into_owned();
    let here = on(&host, &home, car_watcher::api::null);
    let installed = asked(
        &here,
        &["--home", &words, "--quiet", "install", "--startup"],
    );
    assert_eq!(installed.0, 0, "{installed:?}");
    let note = home.join("config").join("sign-in-left.txt");
    // install.ps1 never hears of this uninstall: the PC restarted. What it reads the next time is there already.
    let (code, out, _) = asked(&here, &["uninstall"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("removed: login autostart value"), "{out}");
    assert_eq!(std::fs::read(&note).unwrap(), b"on\r\n");
    assert_eq!(
        car_platform::startup::current_value(&registry).unwrap(),
        None
    );
    // Run again, it finds no value of its own and leaves the note as it is.
    assert_eq!(asked(&here, &["uninstall"]).0, 0);
    assert_eq!(std::fs::read(&note).unwrap(), b"on\r\n");
    assert!(!home.join(".codex-auto-resume-removing").exists());
}

#[test]
fn setup_recognizes_a_kept_removal_cut_before_powershell_resumes() {
    let _one = held();
    let place = guards("car-v0629-fixb3-removal");
    let registry = registry();
    let host = Knobs::new();
    for choice in ["on", "off"] {
        let home = fresh(&place, choice);
        let words = home.to_string_lossy().into_owned();
        let here = machine(
            Arc::clone(&host),
            Recording::new(),
            car_watcher::api::null,
            &[
                (car_bin::setup::ENV_RUNTIME_HOME, &words),
                (car_bin::setup::ENV_ENGLISH, "1"),
                (car_platform::addremove::KEEP_ENTRY_ENV, "1"),
            ],
        );
        assert_eq!(asked(&here, &["claim-home"]).0, 0);
        let mut args = vec!["--home", &words, "--quiet", "install"];
        if choice == "on" {
            args.push("--startup");
        }
        assert_eq!(asked(&here, &args).0, 0);
        std::fs::create_dir_all(home.join("app")).unwrap();
        assert_eq!(
            car_platform::startup::current_value(&registry)
                .unwrap()
                .is_some(),
            choice == "on"
        );
        let note = home.join(".codex-auto-resume-removing");
        assert!(!note.exists());
        for attempt in 0..2 {
            let (code, out, err) = asked(&here, &["uninstall"]);
            assert_eq!(code, 0, "{out}{err}");
            assert_eq!(
                car_platform::startup::current_value(&registry).unwrap(),
                None
            );
            // install.ps1 would see app and take the update path without this ordinary file.
            assert!(home.join("app").is_dir());
            assert!(note.is_file(), "setup would mistake {choice} for an update");
            assert_eq!(
                std::fs::read_to_string(home.join("config/sign-in-left.txt"))
                    .unwrap()
                    .trim(),
                choice
            );
            if attempt == 0 {
                std::fs::write(&note, b"already here").unwrap();
            }
        }
        assert_eq!(std::fs::read(&note).unwrap(), b"already here");
    }
}

#[test]
fn a_purge_takes_the_state_that_was_on_its_way_back() {
    let _one = held();
    let place = guards("refusals");
    let host = Knobs::new();
    let home = fresh(&place, "restoring");
    let words = home.to_string_lossy().into_owned();
    let here = on(&host, &home, car_watcher::api::null);
    assert_eq!(asked(&here, &["--home", &words, "--quiet", "install"]).0, 0);
    let logs = home.join("logs");
    let startup = ["launcher.log", "codex-start.log", "unsupervised.txt"];
    for name in startup.into_iter().chain(["launcher.log.personal"]) {
        std::fs::write(logs.join(name), b"keep until purge").unwrap();
    }
    let left = home.join("config").join("state.sqlite.restoring");
    std::fs::write(&left, b"the whole recovery history").unwrap();
    assert_eq!(asked(&here, &["uninstall"]).0, 0);
    assert!(left.is_file(), "the settings and the history were kept");
    let (code, out, _) = asked(&here, &["uninstall", "--purge"]);
    assert_eq!(code, 0, "{out}");
    assert!(!left.exists(), "{out}");
    for name in startup {
        assert!(!logs.join(name).exists(), "{name}: {out}");
    }
    assert!(logs.join("launcher.log.personal").is_file());
    assert!(
        !home.join("config").exists(),
        "nothing was left in it: {out}"
    );
}

static TOLD: Mutex<Vec<Edition>> = Mutex::new(Vec::new());

struct Entered {
    fails: bool,
}

impl Plug for Entered {
    fn edition(&self) -> Edition {
        Edition::Advanced
    }
    fn badge(&self) -> &'static str {
        "Advanced"
    }
    fn edition_changed(&self, previous: Edition) -> Result<(), HookFailed> {
        if self.fails {
            return Err(HookFailed);
        }
        TOLD.lock().unwrap().push(previous);
        Ok(())
    }
}

fn entered(_paths: &car_config::Paths) -> Guarded {
    Guarded::new(Box::new(Entered { fails: false }))
}

fn failing(_paths: &car_config::Paths) -> Guarded {
    Guarded::new(Box::new(Entered { fails: true }))
}

#[test]
fn an_edition_that_could_not_be_entered_registers_and_starts_nothing() {
    let _one = held();
    let place = guards("refusals");
    let registry = registry();
    let _ = car_platform::startup::uninstall(&registry);
    let host = Knobs::new();
    let home = laid_out(&place, "not-entered");
    let words = ["setup", "--edition-from", "standard"];
    let (code, out, err) = asked(&on(&host, &home, failing), &words);
    assert_eq!(code, 1, "{out}{err}");
    assert!(err.contains("could not be set up"), "{err}");
    assert!(
        host.launched.lock().unwrap().is_empty(),
        "the watcher would run the features left armed"
    );
    assert_eq!(
        car_platform::startup::current_value(&registry).unwrap(),
        None,
        "and so would the next sign-in"
    );
}

#[test]
fn enter_edition_tells_the_plug_and_does_nothing_else() {
    let _one = held();
    let place = guards("refusals");
    let host = Knobs::new();
    let home = fresh(&place, "entering");
    let words = ["enter-edition", "standard"];
    // Not this program's folder: nothing there is touched.
    let (code, _, err) = asked(&on(&host, &home, entered), &words);
    assert_eq!(code, 1, "{err}");
    assert!(TOLD.lock().unwrap().is_empty());
    std::fs::write(home.join(".owned-by-codex-auto-resume"), b"").unwrap();
    let (code, out, err) = asked(&on(&host, &home, entered), &words);
    assert_eq!(
        (code, out.as_str()),
        (0, concat!("entered: advanced", "\n")),
        "{err}"
    );
    assert_eq!(*TOLD.lock().unwrap(), vec![Edition::Standard]);
    let (code, _, err) = asked(&on(&host, &home, failing), &words);
    assert_eq!(code, 1);
    assert!(err.contains("could not be set up"), "{err}");
    assert_eq!(asked(&on(&host, &home, entered), &["enter-edition"]).0, 2);
    assert!(host.launched.lock().unwrap().is_empty());
}

fn removing(home: &Path) -> Machine {
    machine(
        Knobs::new(),
        Recording::new(),
        car_watcher::api::null,
        &[
            (car_bin::setup::ENV_RUNTIME_HOME, &home.to_string_lossy()),
            (car_platform::addremove::KEEP_ENTRY_ENV, "1"),
            (car_bin::setup::ENV_ENGLISH, "1"),
        ],
    )
}

#[test]
fn retry_without_the_installed_package_keeps_the_edition_that_left() {
    let _one = held();
    let place = guards("setup-hunt");
    for (left, archive) in [("standard", "advanced"), ("advanced", "standard")] {
        let home = fresh(&place, left);
        let mut here = removing(&home);
        assert_eq!(asked(&here, &["claim-home"]).0, 0);
        assert_eq!(asked(&here, &["disable"]).0, 0);
        let note = home.join("config/edition-left.txt");
        std::fs::write(&note, left).unwrap();
        let payload = fresh(&place, "payload");
        if archive == "advanced" {
            let package = payload
                .join("src")
                .join(car_policy::plug::edition::ADVANCED_PACKAGE);
            std::fs::create_dir_all(&package).unwrap();
            std::fs::write(package.join("__init__.py"), "").unwrap();
        }
        for root in [payload, home.join("app")] {
            here.project_root = root.to_string_lossy().into_owned();
            assert_eq!(asked(&here, &["uninstall"]).0, 0);
            assert_eq!(std::fs::read_to_string(&note).unwrap().trim(), left);
        }
    }
}

#[test]
fn a_purge_is_known_before_plugin_removal() {
    let _one = held();
    let home = fresh(&guards("setup-hunt"), "purge");
    let here = removing(&home);
    assert_eq!(asked(&here, &["claim-home"]).0, 0);
    let words = home.to_string_lossy();
    assert_eq!(
        asked(
            &here,
            &["--home", &words, "--quiet", "install", "--startup"]
        )
        .0,
        0
    );
    let db = home.join("config/state.sqlite");
    assert!(db.exists());
    assert_eq!(asked(&here, &["uninstall", "--purge"]).0, 0);
    assert!(!db.exists());
    assert!(home.join(".codex-auto-resume-removing").is_file());
}

#[test]
fn an_update_before_removal_is_no_longer_pending() {
    let _one = held();
    let home = fresh(&guards("setup-hunt"), "later");
    let here = removing(&home);
    assert_eq!(asked(&here, &["claim-home"]).0, 0);
    let pending = home.join(".codex-auto-resume-installing");
    std::fs::write(&pending, "standard running on 0.6.28").unwrap();
    assert_eq!(asked(&here, &["uninstall"]).0, 0);
    assert!(home.join(".codex-auto-resume-removing").is_file());
    assert!(!pending.exists());
}

#[test]
fn purge_keeps_the_proof_for_a_database_that_cannot_be_deleted() {
    use std::os::windows::fs::OpenOptionsExt;
    let _one = held();
    let home = fresh(&guards("setup-hunt"), "held");
    let here = removing(&home);
    assert_eq!(asked(&here, &["claim-home"]).0, 0);
    assert_eq!(asked(&here, &["disable"]).0, 0);
    let db = home.join("config/state.sqlite");
    let file = std::fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&db)
        .unwrap();
    let purge = ["uninstall", "--purge"];
    let (_, out, _) = asked(&here, &purge);
    assert!(out.contains("could not delete") && db.exists(), "{out}");
    assert!(home.join("config/.owned-by-codex-auto-resume").is_file());
    drop(file);
    assert_eq!(asked(&here, &purge).0, 0);
    assert!(!db.exists());
}

/// A removal that kept the data and did not finish, then a purge that could not delete it: the note says what was asked for
/// last, so a later installation does not switch recovery on over the state that was to go.
#[test]
fn a_purge_after_an_unfinished_removal_is_the_one_noted() {
    use std::os::windows::fs::OpenOptionsExt;
    let _one = held();
    let home = fresh(&guards("setup-hunt"), "then-purge");
    let here = removing(&home);
    assert_eq!(asked(&here, &["claim-home"]).0, 0);
    assert_eq!(asked(&here, &["disable"]).0, 0);
    let note = home.join(".codex-auto-resume-removing");
    assert_eq!(asked(&here, &["uninstall"]).0, 0);
    assert_ne!(std::fs::read(&note).unwrap(), b"purge\r\n");
    let db = std::fs::File::options()
        .read(true)
        .share_mode(3)
        .open(home.join("config/state.sqlite"))
        .unwrap();
    let _ = asked(&here, &["uninstall", "--purge"]);
    assert_eq!(std::fs::read(&note).unwrap(), b"purge\r\n");
    drop(db);
}

#[test]
fn repair_after_remove_entry_restores_the_kept_script_before_registering() {
    use car_platform::addremove;
    let _one = held();
    let place = guards("setup-hunt");
    let home = laid_out(&place, "repair");
    let host = Knobs::new();
    let here = on(&host, &home, car_watcher::api::null);
    let edition = here.host.edition_name();
    let version = here.host.version();
    let script = addremove::kept_script(&home);
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(&script, "# kept").unwrap();
    let repair = ["setup", "--keep-state", "--watcher-was-stopped"];
    let _ = asked(&here, &repair);
    let entry = || addremove::read(&registry(), &edition).unwrap();
    assert!(addremove::owned(entry().as_deref(), &home));
    std::fs::copy(
        &script,
        home.join(".codex-auto-resume-pick-uninstaller.ps1"),
    )
    .unwrap();
    assert_eq!(asked(&here, &["remove-entry"]).0, 0);
    assert!(!script.exists() && entry().is_none());
    for was in ["other", &version] {
        std::fs::write(
            home.join(".codex-auto-resume-pick.json"),
            format!(r#"{{"installed":"{was}","stopped":true,"before":[]}}"#),
        )
        .unwrap();
        let _ = asked(&here, &repair);
        assert_eq!(script.exists(), was == version);
        assert_eq!(addremove::owned(entry().as_deref(), &home), was == version);
    }
    assert_eq!(std::fs::read_to_string(script).unwrap(), "# kept");
}

#[test]
fn reinstalling_over_kept_state_does_not_enable_it() {
    let _one = held();
    let place = guards("kept-pause");
    let home = laid_out(&place, "kept");
    let host = Knobs::new();
    let here = on(&host, &home, car_watcher::api::null);
    assert_eq!(asked(&here, &["disable"]).0, 0);
    let answer = asked(&here, &["setup", "--no-startup"]);
    assert!(matches!(answer.0, 0 | 2), "{answer:?}");
    let db = car_store::Store::open(&home.join("config"), here.host.links()).unwrap();
    assert_eq!(
        db.settings().unwrap().get("enabled"),
        Some(&car_machine::json::Value::Bool(false))
    );
}

#[test]
fn another_registered_installation_without_sign_in_is_not_overwritten() {
    use car_platform::{addremove, startup};
    let _one = held();
    let place = guards("seconds");
    let other = laid_out(&place, "first-home");
    let script = addremove::kept_script(&other);
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(script, "# kept").unwrap();
    addremove::register(
        &registry(),
        &other,
        "standard",
        &["standard", "advanced"],
        "1.0.0",
        None,
    )
    .unwrap();
    assert_eq!(startup::current_value(&registry()).unwrap(), None);
    let home = fresh(&place, "second-home");
    let here = on(&Knobs::new(), &home, car_watcher::api::null);
    let result = asked(&here, &["claim-home"]);
    assert_eq!(result.0, 1, "{result:?}");
    assert!(result.1.contains("first-home"));
    assert!(!home.join(".owned-by-codex-auto-resume").exists());
    std::fs::rename(&other, fresh(&place, "retired").join("old")).unwrap();
    assert_eq!(asked(&here, &["claim-home"]).0, 0);
}

#[test]
fn a_gone_startup_target_is_not_a_second_installation() {
    let _one = held();
    let place = guards("stale-start");
    let other = fresh(&place, "empty");
    let cmd = car_bin::cli::watcher_command(other.to_str().unwrap());
    car_platform::startup::install(&registry(), &cmd).unwrap();
    let home = laid_out(&place, "real");
    let here = on(&Knobs::new(), &home, car_watcher::api::null);
    let answer = asked(&here, &["setup", "--no-startup"]);
    assert!(
        !answer.1.contains("Remove the other installation first"),
        "{answer:?}"
    );
    assert!(home.join("runtime.json").is_file(), "{answer:?}");
}
