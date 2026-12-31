use super::*;
use std::fs;

const RECORD: &str = ".codex-auto-resume-installing";

fn pending(home: &Path, record: &str) {
    fs::write(home.join(RECORD), record).unwrap();
    fs::write(home.join("app").join(RECORD), "").unwrap();
}

#[test]
fn reinstall_keeps_pause_independently_of_sign_in() {
    let _one = held();
    let place = guards("reinstall");
    let registry = registry();
    for edition in ["standard", "advanced"] {
        for startup in [false, true] {
            let _ = car_platform::startup::uninstall(&registry);
            let host = Knobs::new();
            *host.edition.lock().unwrap() = Some(edition.into());
            let home = laid_out(&place, edition);
            let here = on(&host, &home, car_watcher::api::null);
            fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
            assert_eq!(
                asked(&here, &["--home", &home.to_string_lossy(), "enable"]).0,
                0
            );
            assert_eq!(
                asked(&here, &["--home", &home.to_string_lossy(), "disable"]).0,
                0
            );
            assert_eq!(asked(&here, &["uninstall"]).0, 0);
            pending(
                &home,
                if startup {
                    "first stopped on "
                } else {
                    "first stopped off "
                },
            );
            let mut args = vec!["setup"];
            if !startup {
                args.push("--no-startup");
            }
            let answer = asked(&here, &args);
            assert!(matches!(answer.0, 0 | 2), "{answer:?}");
            let state = asked(&here, &["--home", &home.to_string_lossy(), "install"]);
            assert!(state.1.contains("auto-resume is disabled"), "{state:?}");
            assert_eq!(
                car_platform::startup::current_value(&registry)
                    .unwrap()
                    .is_some(),
                startup
            );
        }
    }
}

#[test]
fn first_answers_are_committed_before_launch_or_no_watcher_runs() {
    use std::os::windows::fs::OpenOptionsExt;
    let _one = held();
    let place = guards("first-start");
    let registry = registry();
    for blocked in [true, false] {
        let _ = car_platform::startup::uninstall(&registry);
        let host = Knobs::new();
        let home = laid_out(&place, "first");
        let here = on(&host, &home, car_watcher::api::null);
        fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
        pending(&home, "first stopped-new off ");
        let path = home.join(RECORD);
        let lock = blocked.then(|| {
            fs::File::options()
                .read(true)
                .share_mode(3)
                .open(&path)
                .unwrap()
        });
        let answer = asked(&here, &["setup", "--no-startup"]);
        if blocked {
            assert!(host.launched.lock().unwrap().is_empty(), "{answer:?}");
            assert_eq!(answer.0, 1);
            assert_eq!(fs::read_to_string(&path).unwrap(), "first stopped-new off ");
            drop(lock);
            assert!(matches!(asked(&here, &["setup", "--no-startup"]).0, 0 | 2));
        }
        assert!(!host.launched.lock().unwrap().is_empty());
        let read = fs::read_to_string(&path).unwrap();
        assert!(read.starts_with("standard running off "), "{read}");
        let status = || asked(&here, &["--home", &home.to_string_lossy(), "install"]).1;
        assert!(status().contains("auto-resume is enabled"));
        assert_eq!(
            asked(&here, &["--home", &home.to_string_lossy(), "disable"]).0,
            0
        );
        let retry = asked(&here, &["setup", "--keep-state"]);
        assert!(matches!(retry.0, 0 | 2), "{retry:?}");
        assert!(status().contains("auto-resume is disabled"));
        assert!(
            car_platform::startup::current_value(&registry)
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn repair_retires_a_failed_removal_and_refuses_a_held_note() {
    use std::os::windows::fs::OpenOptionsExt;
    let _one = held();
    let place = guards("repair-removal");
    let _ = car_platform::startup::uninstall(&registry());
    let home = laid_out(&place, "intact");
    fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
    let host = Knobs::new();
    let here = on(&host, &home, car_watcher::api::null);
    assert_eq!(asked(&here, &["disable"]).0, 0);
    let note = home.join(".codex-auto-resume-removing");
    let sign_in = home.join("config/sign-in-left.txt");
    fs::write(&note, "unfinished").unwrap();
    fs::write(&sign_in, "off").unwrap();
    let repair = || asked(&here, &["setup", "--keep-state"]);
    let held = fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&note)
        .unwrap();
    let failed = repair();
    assert_eq!(failed.0, 1, "{failed:?}");
    assert!(note.exists() && sign_in.exists());
    assert!(host.launched.lock().unwrap().is_empty());
    drop(held);
    let answer = repair();
    assert!(matches!(answer.0, 0 | 2), "{answer:?}");
    assert!(!note.exists());
    assert!(!sign_in.exists());
}

#[test]
fn archive_finishing_a_kept_install_commits_before_starting_too() {
    let _one = held();
    let place = guards("repair-first");
    let _ = car_platform::startup::uninstall(&registry());
    let home = laid_out(&place, "first");
    fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
    let host = Knobs::new();
    let here = archive(&host, &home);
    assert_eq!(asked(&here, &["disable"]).0, 0);
    pending(&home, "first stopped-new on ");
    let answer = asked(&here, &["setup", "--keep-state"]);
    assert!(matches!(answer.0, 0 | 2), "{answer:?}");
    assert!(!host.launched.lock().unwrap().is_empty());
    let record = fs::read_to_string(home.join(RECORD)).unwrap();
    assert!(record.starts_with("standard running off "), "{record}");
}

#[test]
fn retry_distinguishes_a_fresh_database_from_a_stopped_repair() {
    let _one = held();
    let place = guards("retry-install");
    for fresh in [true, false] {
        let _ = car_platform::startup::uninstall(&registry());
        let home = laid_out(&place, "retry");
        fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
        let host = Knobs::new();
        let here = archive(&host, &home);
        let state = |cmd| asked(&here, &["--home", &home.to_string_lossy(), cmd]);
        assert_eq!(state("disable").0, 0);
        if fresh {
            pending(&home, "first stopped-new off ");
            let answer = asked(&here, &["setup", "--no-startup"]);
            assert!(matches!(answer.0, 0 | 2), "{answer:?}");
            assert!(state("install").1.contains("auto-resume is enabled"));
        } else {
            pending(&home, "first stopped-keep off ");
            let answer = asked(&here, &["setup", "--keep-state", "--watcher-was-stopped"]);
            assert_eq!(answer.0, 0, "{answer:?}");
            assert!(host.launched.lock().unwrap().is_empty());
            let record = fs::read_to_string(home.join(RECORD)).unwrap();
            assert!(record.starts_with("standard stopped off "), "{record}");
        }
    }
}

// The installer promises a final watcher check. A standalone repair cannot make that promise.
fn archive(host: &Arc<Knobs>, home: &Path) -> Machine {
    machine(
        Arc::clone(host),
        Recording::new(),
        car_watcher::api::null,
        &[
            (car_bin::setup::ENV_RUNTIME_HOME, home.to_str().unwrap()),
            (car_bin::setup::ENV_ENGLISH, "1"),
            (car_bin::setup::ENV_WILL_LOOK_AGAIN, "1"),
        ],
    )
}

#[path = "choices.rs"]
mod choices;
#[path = "first.rs"]
mod first;

#[test]
fn verified_appdata_installs_can_still_be_maintained() {
    const MARKER: &str = ".owned-by-codex-auto-resume";
    let _one = held();
    let place = guards("existing-location");
    for parent in ["AppData", "local", "roaming"] {
        let base = place.join(parent);
        for proof in [MARKER, "config/.owned-by-codex-auto-resume", "runtime.json"] {
            let home = fresh(&base, "existing");
            let here = removing(&home);
            assert_ne!(asked(&here, &["claim-home"]).0, 0);
            fs::create_dir_all(home.join("config")).unwrap();
            let value = if proof == "runtime.json" {
                format!(
                    r#"{{"home":"{}"}}"#,
                    home.to_string_lossy().replace('\\', "/")
                )
            } else {
                "ours".into()
            };
            fs::write(home.join(proof), value).unwrap();
            for args in [
                &["verify-home"][..],
                &["claim-home"],
                &["disable"],
                &["uninstall", "--purge"],
            ] {
                let result = asked(&here, args);
                assert_eq!(result.0, 0, "{parent} {proof} {args:?}: {result:?}");
            }
        }
    }
}
