//! Settings operations over a scratch installation.

mod twin_common;

use car_control::host::Host;
use std::fs;
use twin_common::made;

#[test]
fn restore_prunes_only_names_it_can_write() {
    let m = made("restore-prune");
    let path = m.control.settings_path();
    fs::write(&path, "{").unwrap();
    let backup = |stamp: &str| path.with_file_name(format!("settings.unreadable-{stamp}.json"));
    let personal = [
        "20260229T101500Z",
        "20260301T101500Z-01",
        "20260301T101500Z-100",
    ];
    for name in personal {
        fs::write(backup(name), "keep").unwrap();
    }
    for i in 1..=5 {
        fs::write(backup(&format!("20260401T101500Z-{i}")), "old").unwrap();
    }
    assert!(m.control.restore_defaults().is_ok());
    for name in personal {
        assert_eq!(fs::read(backup(name)).unwrap(), b"keep");
    }
    assert!(!backup("20260401T101500Z-1").exists());
    assert!(backup("20260401T101500Z-2").exists());
}

use car_machine::json::{Value, from_str};

#[test]
fn restoring_from_codex_keeps_dashboard_only_settings() {
    let m = made("restore-mcp");
    let path = m.control.settings_path();
    let before = r#"{"observe_only":true,"custom_message":"keep","custom_message_timeout":"wait","custom_message_by_thread":{"019a0000-0000-7000-8000-000000000001":"thread"},"codex_exe":"Z:\\private\\codex.exe"}"#;
    fs::write(&path, before).unwrap();
    let call = from_str(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"restore_default_settings","arguments":{}}}"#).unwrap();
    let mut server = car_control::mcp::server::Server::new(&m.control);
    let reply = server.handle(&call.into_object().unwrap()).unwrap();
    assert!(!format!("{reply:?}").contains("private"));
    let saved = m.control.get_settings().unwrap();
    assert_eq!(saved["observe_only"], Value::Bool(false));
    for (key, value) in from_str(before).unwrap().into_object().unwrap() {
        if key.as_str() == Some("codex_exe")
            && car_policy::settings::products::THIS.executable.is_none()
        {
            assert!(!saved.contains_key(&key));
            let disk = from_str(&fs::read_to_string(&path).unwrap())
                .unwrap()
                .into_object()
                .unwrap();
            assert_eq!(disk.get(&key), Some(&value));
        } else if key.as_str() != Some("observe_only") {
            assert_eq!(saved.get(&key), Some(&value), "{key:?}");
        }
    }
    assert_eq!(
        m.control.restore_defaults().unwrap()["custom_message"],
        Value::Null
    );
}

#[test]
fn restore_never_vacates_the_settings_path() {
    let m = made("restore-failure");
    let path = m.control.settings_path();
    fs::write(&path, "{").unwrap();
    let os = m.host.os();
    let copy = car_control::aside::set_aside(&*m.host, &*os, &path, m.host.now())
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(copy).unwrap(), b"{");
    assert_eq!(fs::read(&path).unwrap(), b"{");
    // A reader lets the backup through but not the replacement.
    let held = m.host.open_file(&path).unwrap();
    assert!(m.control.restore_defaults().is_err());
    drop(held);
    assert!(car_policy::settings::read(&*os, &path).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"{");
}

#[test]
fn newer_settings_are_never_lost_to_a_save() {
    let m = made("future-version");
    let path = m.control.settings_path();
    let future = br#"{"config_version":99,"future":true,"observe_only":true,"codex_homes":[{"path":"Z:\\a","alias":"A"}]}"#;
    fs::write(&path, future).unwrap();
    assert_eq!(
        m.control.get_settings().unwrap()["observe_only"],
        Value::Bool(true)
    );
    assert!(m.control.update_settings(&from_str("{}").unwrap()).is_err());
    assert_eq!(fs::read(&path).unwrap(), future);
    // Restore defaults is the way out: the newer file whole beside it, the homes kept.
    let restored = m.control.restore_defaults().unwrap();
    assert_eq!(restored["observe_only"], Value::Bool(false));
    if car_config::names::lacks("homes") {
        assert!(!restored.contains_key("codex_homes"));
        let disk = from_str(&fs::read_to_string(&path).unwrap())
            .unwrap()
            .into_object()
            .unwrap();
        assert!(matches!(&disk["codex_homes"], Value::Array(homes) if homes.len() == 1));
    } else {
        assert!(matches!(&restored["codex_homes"], Value::Array(homes) if homes.len() == 1));
    }
    let beside: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|each| each.to_string_lossy().contains("settings.unreadable-"))
        .collect();
    assert_eq!(beside.len(), 1);
    assert_eq!(fs::read(&beside[0]).unwrap(), future);
}

#[test]
fn disconnected_homes_can_be_removed_one_at_a_time() {
    if car_config::names::lacks("homes") {
        return;
    }
    let m = made("restore-offline");
    let both = r#"{"codex_homes":[{"path":"Z:\\absent-a","alias":"A"},{"path":"Z:\\absent-b","alias":"B"}]}"#;
    fs::write(m.control.settings_path(), both).unwrap();
    let b = from_str(r#"{"codex_homes":[{"path":"Z:\\absent-b","alias":"B"}]}"#).unwrap();
    assert!(m.control.update_settings(&b).is_ok());
    assert!(
        m.control
            .update_settings(&from_str(r#"{"codex_homes":[]}"#).unwrap())
            .is_ok()
    );
    assert!(m.control.update_settings(&b).is_err());
}

#[test]
fn stale_home_lists_cannot_replace_the_current_one() {
    if car_config::names::lacks("homes") {
        return;
    }
    use car_control::{bridge::Command, commands};
    let m = made("stale-list");
    let original = r#"{"codex_homes":[{"path":"Z:\\absent-a","alias":"A"}]}"#;
    fs::write(m.control.settings_path(), original).unwrap();
    let update = |text| {
        let map = from_str(text).unwrap().into_object().unwrap();
        commands::run(&m.control, Command::Update, &map)
    };
    assert!(update(r#"{"expected_codex_homes":[],"codex_homes":[]}"#).is_err());
    assert_eq!(
        fs::read_to_string(m.control.settings_path()).unwrap(),
        original
    );
    assert!(
        update(
            r#"{"expected_codex_homes":[{"path":"Z:\\absent-a","alias":"A"}],"codex_homes":[]}"#
        )
        .is_ok()
    );
}

/// The list of homes goes with a file nobody can read, and that is said beside it until a person saves a list again -
/// never by a save of anything else, and never for a file that could be read, whose homes stay.
#[test]
fn a_restore_says_that_the_list_of_homes_was_lost_until_one_is_saved() {
    if car_config::names::lacks("homes") {
        return;
    }
    let m = made("restore-homes");
    let path = m.control.settings_path();
    let lost = path.with_file_name(car_policy::settings::homes::LOST);
    let listed = r#"{"codex_homes":[{"path":"Z:\\absent","alias":"A"}]}"#;
    fs::write(&path, listed).unwrap();
    let kept = m.control.restore_defaults().unwrap();
    assert!(matches!(&kept["codex_homes"], Value::Array(homes) if homes.len() == 1));
    assert!(!lost.exists());
    fs::write(&path, "{").unwrap();
    m.control.restore_defaults().unwrap();
    assert!(lost.exists());
    let update = |said: &str| m.control.update_settings(&from_str(said).unwrap()).unwrap();
    update(r#"{"observe_only":true}"#);
    assert!(lost.exists());
    update(r#"{"codex_homes":[]}"#);
    assert!(!lost.exists());
}

/// Where the restore does not come about the word that the homes are lost goes again - unless it stood before.
#[test]
fn a_restore_that_fails_does_not_say_that_the_homes_were_lost() {
    let m = made("restore-undone");
    let path = m.control.settings_path();
    let lost = path.with_file_name(car_policy::settings::homes::LOST);
    fs::write(&path, "{").unwrap();
    for stood in [false, true] {
        if stood {
            fs::write(&lost, "").unwrap();
        }
        // A reader that lets the backup through but not the replacement.
        let held = m.host.open_file(&path).unwrap();
        assert!(m.control.restore_defaults().is_err());
        drop(held);
        assert_eq!(lost.exists(), stood);
    }
}

/// A read-only word goes with the list a person saves. One another program holds refuses the save before anything is
/// written.
#[test]
fn a_saved_list_takes_the_word_away_or_is_not_saved() {
    if car_config::names::lacks("homes") {
        return;
    }
    use std::os::windows::fs::OpenOptionsExt;
    let m = made("homes-word");
    let path = m.control.settings_path();
    let lost = path.with_file_name(car_policy::settings::homes::LOST);
    let listed = r#"{"codex_homes":[{"path":"Z:\\absent","alias":"A"}]}"#;
    fs::write(&path, listed).unwrap();
    let none = from_str(r#"{"codex_homes":[]}"#).unwrap();
    fs::write(&lost, "").unwrap();
    let mut only = fs::metadata(&lost).unwrap().permissions();
    only.set_readonly(true);
    fs::set_permissions(&lost, only.clone()).unwrap();
    assert!(m.control.update_settings(&none).is_ok());
    assert!(!lost.exists());
    fs::write(&path, listed).unwrap();
    fs::write(&lost, "").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&lost)
        .unwrap();
    assert!(m.control.update_settings(&none).is_err());
    assert_eq!(fs::read(&path).unwrap(), listed.as_bytes());
    let other = from_str(r#"{"observe_only":true}"#).unwrap();
    assert!(m.control.update_settings(&other).is_ok());
    drop(held);
    assert!(m.control.update_settings(&none).is_ok());
    assert!(!lost.exists());
}

#[test]
fn editor_read_refuses_an_unavailable_file_until_the_same_file_opens() {
    use car_control::{bridge::Command, commands};
    use std::os::windows::fs::OpenOptionsExt;
    let m = made("editor-read");
    let path = m.control.settings_path();
    let args = from_str(r#"{"editing":true}"#)
        .unwrap()
        .into_object()
        .unwrap();
    let read = || commands::run(&m.control, Command::Settings, &args);
    assert!(read().is_ok());
    fs::write(&path, r#"{"observe_only":true}"#).unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert!(read().is_err());
    assert_eq!(
        m.control.get_settings().unwrap()["observe_only"],
        Value::Bool(false)
    );
    drop(held);
    let reply = read().unwrap().into_value().into_object().unwrap();
    let Value::Object(settings) = &reply["settings"] else {
        panic!()
    };
    assert_eq!(settings["observe_only"], Value::Bool(true));
}

#[test]
fn dashboard_marks_an_unreadable_message_instead_of_an_empty_one() {
    use car_control::{bridge::Command, commands};
    use std::os::windows::fs::OpenOptionsExt;
    let m = made("editor-snapshot");
    let path = m.control.settings_path();
    let args = from_str(r#"{"editing":true}"#)
        .unwrap()
        .into_object()
        .unwrap();
    let status = || {
        let reply = commands::run(&m.control, Command::Dashboard, &args)
            .unwrap()
            .into_value()
            .into_object()
            .unwrap();
        reply["status"].clone().into_object().unwrap()
    };
    let thread = "0a1b2c3d-0001-7000-8000-000000000001";
    fs::write(
        &path,
        format!(r#"{{"custom_message_by_thread":{{"{thread}":"A"}}}}"#),
    )
    .unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert_eq!(
        status().get("settings_unreadable"),
        Some(&Value::Bool(true))
    );
    drop(held);
    let recovered = status();
    assert!(!recovered.contains_key("settings_unreadable"));
    let Value::Object(settings) = &recovered["settings"] else {
        panic!()
    };
    let Value::Object(messages) = &settings["custom_message_by_thread"] else {
        panic!()
    };
    assert_eq!(messages[thread], Value::from("A"));
}
