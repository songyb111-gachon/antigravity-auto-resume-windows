use super::*;

#[test]
fn repair_keeps_the_first_answers_until_the_archive_returns() {
    let _one = held();
    let place = guards("repair-first");
    for fresh in [true, false] {
        let _ = car_platform::startup::uninstall(&registry());
        let home = laid_out(&place, "unanswered");
        fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
        let host = Knobs::new();
        let here = on(&host, &home, car_watcher::api::null);
        assert_eq!(asked(&here, &["disable"]).0, 0);
        let line = if fresh {
            "first stopped-new on "
        } else {
            "first stopped-keep off "
        };
        pending(&home, line);
        let result = asked(&here, &["setup", "--keep-state"]);
        assert!(matches!(result.0, 0 | 2), "{result:?}");
        assert!(!host.launched.lock().unwrap().is_empty());
        assert_eq!(fs::read_to_string(home.join(RECORD)).unwrap(), line);
        let state = || asked(&here, &["--home", home.to_str().unwrap(), "install"]).1;
        assert!(state().contains("auto-resume is disabled"));
        assert!(
            car_platform::startup::current_value(&registry())
                .unwrap()
                .is_none()
        );
        let args: &[&str] = if fresh {
            &["setup"]
        } else {
            &["setup", "--keep-state"]
        };
        let again = asked(&archive(&host, &home), args);
        assert!(matches!(again.0, 0 | 2), "{again:?}");
        assert_eq!(state().contains("auto-resume is enabled"), fresh);
        assert_eq!(
            car_platform::startup::current_value(&registry())
                .unwrap()
                .is_some(),
            fresh
        );
        let saved = fs::read_to_string(home.join(RECORD)).unwrap();
        assert!(
            saved.starts_with(if fresh {
                "standard running on "
            } else {
                "standard running off "
            }),
            "{saved}"
        );
    }
}

#[test]
fn first_setup_replaces_a_cut_off_writing_file() {
    let _one = held();
    let place = guards("repair-first");
    let _ = car_platform::startup::uninstall(&registry());
    let home = laid_out(&place, "stale");
    fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
    pending(&home, "first stopped-new on ");
    let stale = home.join(format!("{RECORD}.writing"));
    fs::write(&stale, b"standard run").unwrap();
    let host = Knobs::new();
    let result = asked(&archive(&host, &home), &["setup"]);
    assert!(matches!(result.0, 0 | 2), "{result:?}");
    assert!(!stale.exists());
    assert!(
        fs::read_to_string(home.join(RECORD))
            .unwrap()
            .starts_with("standard running on ")
    );
    assert!(!host.launched.lock().unwrap().is_empty());
}

#[test]
fn a_lone_tag_carries_no_first_choices() {
    let _one = held();
    let place = guards("repair-first");
    let _ = car_platform::startup::uninstall(&registry());
    let home = laid_out(&place, "lone-tag");
    fs::write(home.join(".owned-by-codex-auto-resume"), "ours").unwrap();
    fs::write(home.join("app").join(RECORD), "").unwrap();
    let host = Knobs::new();
    assert_eq!(
        asked(&on(&host, &home, car_watcher::api::null), &["disable"]).0,
        0
    );
    let here = archive(&host, &home);
    let result = asked(&here, &["setup", "--no-startup"]);
    assert!(matches!(result.0, 0 | 2), "{result:?}");
    assert!(!home.join(RECORD).exists());
    assert!(
        asked(&here, &["--home", home.to_str().unwrap(), "install"])
            .1
            .contains("auto-resume is disabled")
    );
}
