use super::*;

#[test]
fn an_answer_of_off_at_first_setup_retires_only_our_earlier_run_value() {
    use car_platform::startup;
    let _one = held();
    let place = guards("setup-off");
    let reg = registry();
    for other in [true, false] {
        let home = laid_out(&place, if other { "foreign" } else { "same" });
        let host = Knobs::new();
        let here = archive(&host, &home);
        let owner = if other {
            place.join("different")
        } else {
            home.clone()
        };
        let value = startup::host_command(owner.to_str().unwrap());
        startup::install(&reg, &value).unwrap();
        pending(&home, "first stopped off ");
        let mut args = vec!["setup", "--no-startup"];
        if other {
            args.push("--replace-existing");
        }
        for _ in 0..2 {
            let result = asked(&here, &args);
            assert!(matches!(result.0, 0 | 2), "{result:?}");
            assert!(
                fs::read_to_string(home.join(RECORD))
                    .unwrap()
                    .contains(" off ")
            );
            assert_eq!(
                startup::current_value(&reg).unwrap().as_ref(),
                other.then_some(&value)
            );
        }
    }
}

#[test]
fn the_first_setup_choice_belongs_to_one_publication_of_the_record() {
    use std::os::windows::fs::MetadataExt;
    let _one = held();
    let place = guards("first-choice");
    for (index, choice, current) in [(0, "new", true), (1, "new", false), (2, "keep", true)] {
        let home = laid_out(&place, &format!("first-{index}"));
        let host = Knobs::new();
        let here = archive(&host, &home);
        assert_eq!(asked(&here, &["disable"]).0, 0);
        pending(&home, "first stopped off ");
        let stamp = fs::metadata(home.join(RECORD)).unwrap().last_write_time();
        let side = home.join(format!("{RECORD}.choice"));
        let saved = if current { stamp } else { stamp - 1 };
        fs::write(&side, format!("{choice} {saved}")).unwrap();
        let answer = asked(&here, &["setup", "--no-startup"]);
        assert!(matches!(answer.0, 0 | 2), "{answer:?}");
        let state = asked(&here, &["--home", &home.to_string_lossy(), "install"]);
        assert_eq!(
            state.1.contains("auto-resume is enabled"),
            current && choice == "new",
            "{state:?}"
        );
        assert!(!side.exists());
    }
}
