use super::*;
use std::fs;

#[test]
fn setup_preserves_a_foreign_sign_in_command_until_explicitly_replaced() {
    use car_platform::startup;
    let _one = held();
    let place = guards("setup-wrapper");
    let reg = registry();
    let home = laid_out(&place, "installed");
    let here = on(&Knobs::new(), &home, car_watcher::api::null);
    let wrapper = place.join("My wrapper.exe");
    fs::write(&wrapper, []).unwrap();
    let command = format!(r#""{}" --home "{}" run"#, wrapper.display(), home.display());
    for value in [
        command.as_str(),
        "wrapper.exe --start",
        wrapper.to_str().unwrap(),
    ] {
        startup::install(&reg, value).unwrap();
        let refused = asked(&here, &["setup"]);
        assert_eq!(
            startup::current_value(&reg).unwrap().as_deref(),
            Some(value),
            "{refused:?}"
        );
        assert_eq!(refused.0, 1);
        assert!(refused.1.contains("--replace-existing"));
    }
    let answer = asked(&here, &["setup", "--replace-existing"]);
    assert_eq!(
        startup::current_value(&reg).unwrap(),
        Some(startup::host_command(home.to_str().unwrap())),
        "{answer:?}"
    );
}

#[test]
fn setup_takes_over_its_own_older_launchers() {
    use car_platform::startup;
    let _one = held();
    let place = guards("setup-old-launcher");
    let reg = registry();
    let home = laid_out(&place, "my home");
    let here = on(&Knobs::new(), &home, car_watcher::api::null);
    let current = startup::host_command(home.to_str().unwrap());
    for (python, script, root) in [
        ("python.exe", "watcher-launcher.py", None),
        (
            "pythonw.exe",
            "app/src/auto_resume.py",
            Some(home.as_path()),
        ),
    ] {
        let exe = home.join("runtime").join(python);
        let old = startup::command_line(
            &home.join(script),
            root,
            exe.to_str().unwrap(),
            &startup::NO_REMOTE_DEBUG,
        );
        startup::install(&reg, &old).unwrap();
        let answer = asked(&here, &["setup"]);
        assert_eq!(
            startup::current_value(&reg).unwrap().as_ref(),
            Some(&current),
            "{answer:?}"
        );
    }
}
