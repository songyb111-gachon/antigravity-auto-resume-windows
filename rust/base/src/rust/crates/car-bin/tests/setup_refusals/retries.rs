use super::*;
use std::fs;
#[test]
fn a_held_uninstaller_refuses_the_pick_until_released() {
    use std::os::windows::fs::OpenOptionsExt;
    let _one = held();
    let place = guards("pick-held");
    let home = laid_out(&place, "older");
    let host = Knobs::new();
    let here = on(&host, &home, car_watcher::api::null);
    let path = home.join("uninstall/install.ps1");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "fixture").unwrap();
    let lock = fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&path)
        .unwrap();
    let result = asked(&here, &["remove-entry"]);
    assert_eq!(result.0, 1, "{result:?}");
    assert!(path.exists());
    drop(lock);
    assert_eq!(asked(&here, &["remove-entry"]).0, 0);
    assert!(!path.exists());
}

#[test]
fn held_start_menu_link_keeps_the_removal_retry() {
    held_link(false);
}
#[test]
fn held_desktop_link_keeps_the_removal_retry() {
    held_link(true);
}

fn held_link(desktop: bool) {
    use car_platform::shortcut;
    use std::os::windows::fs::OpenOptionsExt;
    let _one = held();
    let place = guards("held-link");
    car_platform::startup::unregister_aumid(&registry());
    let home = laid_out(&place, if desktop { "desk" } else { "start" });
    let host = Knobs::new();
    *host.watcher_running.lock().unwrap() = Some(Some(false));
    let outside = Recording::new();
    *outside.desktop_shell.lock().unwrap() = Some(0);
    let here = machine(
        host,
        outside.clone(),
        car_watcher::api::null,
        &[
            (car_bin::setup::ENV_RUNTIME_HOME, home.to_str().unwrap()),
            (car_platform::addremove::KEEP_ENTRY_ENV, "1"),
        ],
    );
    let link = if desktop {
        shortcut::desktop_path().unwrap()
    } else {
        shortcut::shortcut_path()
    };
    assert!(link.starts_with(&place));
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    fs::write(&link, b"stand-in").unwrap();
    let lock = fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&link)
        .unwrap();
    let result = asked(&here, &["uninstall"]);
    assert_eq!(result.0, 1, "{result:?}");
    assert!(outside.called("uninstall_protocol").is_empty());
    assert!(link.is_file());
    drop(lock);
    let second = asked(&here, &["uninstall"]);
    assert_eq!(second.0, 0, "{second:?}");
    assert!(!link.exists());
}

#[test]
fn repair_restores_sign_in_before_retiring_the_failed_removal() {
    use std::os::windows::fs::OpenOptionsExt;
    let _one = held();
    let place = guards("repair-after-removal");
    let _ = car_platform::startup::uninstall(&registry());
    let home = laid_out(&place, "removed");
    fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
    let host = Knobs::new();
    let here = on(&host, &home, car_watcher::api::null);
    assert_eq!(asked(&here, &["disable"]).0, 0);
    let note = home.join(".codex-auto-resume-removing");
    let sign_in = home.join("config/sign-in-left.txt");
    fs::write(
        &note,
        "An uninstall of Codex Auto Resume is under way here.\r\n",
    )
    .unwrap();
    fs::write(&sign_in, "on\r\n").unwrap();
    let repair = || asked(&here, &["setup", "--keep-state", "--watcher-was-stopped"]);
    let lock = fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&note)
        .unwrap();
    assert_eq!(repair().0, 1);
    assert!(note.exists() && sign_in.exists());
    let expected = Some(car_bin::cli::watcher_command(home.to_str().unwrap()));
    assert_eq!(
        car_platform::startup::current_value(&registry()).unwrap(),
        expected
    );
    assert!(host.launched.lock().unwrap().is_empty());
    drop(lock);
    let result = repair();
    assert!(matches!(result.0, 0 | 2), "{result:?}");
    assert!(!note.exists() && !sign_in.exists());
    assert_eq!(
        car_platform::startup::current_value(&registry()).unwrap(),
        expected
    );
    let _ = car_platform::startup::uninstall(&registry());
}

#[test]
fn repair_leaves_a_non_file_removal_note_and_unrelated_sign_in_alone() {
    let _one = held();
    let place = guards("repair-directory");
    let _ = car_platform::startup::uninstall(&registry());
    let home = laid_out(&place, "directory");
    fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
    let here = on(&Knobs::new(), &home, car_watcher::api::null);
    assert_eq!(asked(&here, &["disable"]).0, 0);
    let note = home.join(".codex-auto-resume-removing");
    let sign_in = home.join("config/sign-in-left.txt");
    fs::create_dir(&note).unwrap();
    fs::write(&sign_in, "on").unwrap();
    let result = asked(&here, &["setup", "--keep-state", "--watcher-was-stopped"]);
    assert_eq!(result.0, 0, "{result:?}");
    assert!(note.is_dir() && sign_in.exists());
    assert!(
        car_platform::startup::current_value(&registry())
            .unwrap()
            .is_none()
    );
}

#[test]
fn explicit_stop_retires_only_an_untagged_owed_start() {
    let _one = held();
    let home = laid_out(&guards("owed-stop"), "watcher");
    fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
    let host = Knobs::new();
    *host.watcher_running.lock().unwrap() = Some(Some(false));
    let here = on(&host, &home, car_watcher::api::null);
    let record = home.join(".codex-auto-resume-installing");
    let tag = home.join("app/.codex-auto-resume-installing");
    let paths = here.paths(home.to_str()).unwrap();
    let control = here.control(paths);
    for dashboard in [false, true] {
        let stop = || {
            if dashboard {
                control.stop_watcher().unwrap();
            } else {
                assert_eq!(
                    asked(&here, &["--home", home.to_str().unwrap(), "stop"]).0,
                    0
                );
            }
        };
        fs::write(&record, "standard running off 1.2.3").unwrap();
        fs::write(&tag, "").unwrap();
        stop();
        assert!(record.is_file());
        fs::remove_file(&tag).unwrap();
        stop();
        assert!(!record.exists());
        stop();
        for text in [
            "first stopped-new on ",
            "standard stopped off 1.2.3",
            "damaged",
        ] {
            fs::write(&record, text).unwrap();
            stop();
            assert_eq!(fs::read_to_string(&record).unwrap(), text);
        }
    }
}

#[test]
fn a_replacement_with_the_same_name_and_version_is_not_the_confirmed_app() {
    use car_platform::files::file_identity;
    let _one = held();
    let home = laid_out(&guards("remove-confirmed"), "named");
    fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
    let app = home.join("app");
    let (vol, root) = file_identity(&home).unwrap();
    let (_, program) = file_identity(&app).unwrap();
    let proof = format!("{vol}-{root}-{program}|0|0|standard|1|0|1");
    let here = machine(
        Knobs::new(),
        Recording::new(),
        car_watcher::api::null,
        &[
            (car_bin::setup::ENV_RUNTIME_HOME, home.to_str().unwrap()),
            ("CODEX_AR_REMOVE_CONFIRM", &proof),
        ],
    );
    assert_eq!(asked(&here, &["verify-home"]).0, 0);
    fs::rename(&app, home.join("former")).unwrap();
    fs::create_dir(&app).unwrap();
    assert_eq!(asked(&here, &["verify-home"]).0, 1);
}

#[test]
fn a_refused_pick_restores_apps_without_starting_a_stopped_watcher_with_sign_in_on() {
    let _one = held();
    let home = laid_out(&guards("pick-restore"), "stopped");
    let host = Knobs::new();
    *host.watcher_running.lock().unwrap() = Some(Some(false));
    let here = on(&host, &home, car_watcher::api::null);
    let reg = registry();
    let edition = here.host.edition_name();
    let command = car_bin::cli::watcher_command(home.to_str().unwrap());
    car_platform::startup::install(&reg, &command).unwrap();
    let path = car_platform::addremove::kept_script(&home);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "# kept").unwrap();
    fs::write(
        home.join(".codex-auto-resume-pick.json"),
        format!(
            r#"{{"installed":"{}","stopped":true,"before":[]}}"#,
            here.host.version()
        ),
    )
    .unwrap();
    let _ = car_platform::registry::Registry::delete_key(
        &reg,
        car_platform::registry::Root::CurrentUser,
        &car_platform::addremove::key_path(&edition),
    );
    let result = asked(&here, &["setup", "--keep-state", "--watcher-was-stopped"]);
    let unchanged = car_platform::startup::current_value(&reg).unwrap();
    let _ = car_platform::startup::uninstall(&reg);
    assert!(host.launched.lock().unwrap().is_empty(), "{result:?}");
    assert_eq!(result.0, 0, "{result:?}");
    assert_eq!(unchanged, Some(command));
    assert!(car_platform::addremove::owned(
        car_platform::addremove::read(&reg, &edition)
            .unwrap()
            .as_deref(),
        &home
    ));
}
