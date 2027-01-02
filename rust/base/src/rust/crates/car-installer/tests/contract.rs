use car_installer::{lines::*, *};
// The original installer's English step descriptions and headings, in order.
#[test]
fn every_english_step_has_the_original_words() {
    let w = Words::new("en");
    let steps = include_str!("steps.txt");
    for (stem, n) in [("installer.step.", 18), ("installer.steps.", 17)] {
        let mut checked = 0;
        for line in steps.lines().filter(|s| s.starts_with(stem)) {
            let (key, english) = line.split_once('=').unwrap();
            if car_brand::names::IS_CODEX {
                assert_eq!(w.say(key), english, "{key}");
            } else {
                assert_eq!(
                    w.say(key),
                    car_words::l10n::text(key, "en", &[]).unwrap(),
                    "{key}"
                );
            }
            for &locale in car_words::l10n::OFFERED {
                let said = Words::new(locale).say(key);
                assert!(!said.is_empty() && said != key, "{locale} {key}");
            }
            checked += 1;
        }
        assert_eq!(checked, n)
    }
}

#[test]
fn observed_records_are_bounded_and_do_not_override_a_complete_installation() {
    let mut fact = Facts {
        home: "home".into(),
        installed: Some(Edition::Standard),
        ..Facts::default()
    };
    fact.kept(Some(b"off\r\n"), Some(b"advanced"), true);
    assert_eq!(fact.sign_in_left, Some(false));
    assert!(fact.choices_left);
    fact.kept(
        Some(format!("on{}", " ".repeat(63)).as_bytes()),
        Some(b"advanced"),
        false,
    );
    assert_eq!(fact.sign_in_left, None);
    assert!(!fact.choices_left);
    let marker = Some("first-advanced old on -");
    for (app_pending, manifest, interrupted) in [
        (false, true, false),
        (true, true, true),
        (false, false, true),
    ] {
        fact.pending(marker, app_pending, manifest);
        let f = Flow::setup(fact.clone(), &["-SkipStartup"]);
        assert_eq!(f.upgrade(), !interrupted);
        assert_eq!(f.facts.choices_left, interrupted);
        assert!(!f.answers.sign_in);
    }
    assert_eq!(home_from("picked", "profile").to_str(), Some("picked"));
    assert_eq!(
        home_from(" ", "profile"),
        std::path::Path::new("profile").join(car_brand::names::INSTALL_ROOT)
    );
    let preferred = ["ja-JP".to_owned(), "en".to_owned()];
    assert_eq!(Words::resolve(Some("system"), &preferred).0, "ja");
    assert_eq!(Words::resolve(Some("ko-KR"), &preferred).0, "ko");
    assert_eq!(Words::resolve(Some("missing"), &preferred).0, "en");
}

#[test]
fn startup_and_end_lines_are_distinct_from_script_output() {
    for kind in ["update", "another", "install"] {
        let flow = Flow::progress_window(Facts::default(), &["--setup-progress", kind]).unwrap();
        assert_eq!(flow.another, kind != "update");
        assert!(flow.relay)
    }
    for args in [
        vec![],
        vec!["--setup-progress"],
        vec!["--setup-progress", "remove"],
        vec!["--setup-progress", "another", "extra"],
    ] {
        assert!(Flow::progress_window(Facts::default(), &args).is_none());
    }
    let folder = concat!(
        r"C:\Temp\",
        car_brand::product_text!(slug),
        r"-0123456789abcdef0123456789abcdef\unpacked"
    );
    let line = format!(r"setup: start {folder}\Example\Setup.exe -Handover another");
    assert_eq!(handed_folder(&line), Some(folder));
    for wrong in [
        line.replace("01234", "ABCD0"),
        line.replace("unpacked", "elsewhere"),
        line.replace("-Handover", "-Silent"),
    ] {
        assert!(handed_folder(&wrong).is_none())
    }
    assert_eq!(
        handover_line("", "0.6.29", 14),
        "update: handover - 0.6.29 14"
    );
    for (end, code) in [
        ("0", 0),
        ("+14", 14),
        ("-2", -2),
        ("bad", 1),
        ("2147483648", 1),
    ] {
        let mut log = vec![];
        assert_eq!(
            relay(
                [
                    Ok("one".into()),
                    Ok(format!("{END}{end}")),
                    Ok("late".into())
                ],
                |line| log.push(line.to_string())
            ),
            code
        );
        assert_eq!(log, ["one"])
    }
    assert_eq!(
        relay([Err(std::io::ErrorKind::BrokenPipe.into())], |_| panic!()),
        1
    )
}

#[test]
fn every_notice_comes_from_a_line_and_the_first_blocked_file_wins() {
    let mut n = Notices::default();
    for line in [
        "The watcher could not be confirmed running",
        "The previous version of the watcher was asked to stop",
        "The watcher was not running before this update",
        "The watcher had ended unexpectedly before this repair",
        "[!]  Codex did not answer within 5 minutes",
        "[ok] The Dashboard was opened again on the new version",
        FAILED,
        TAKEN,
    ] {
        n.read(&format!("  {line}."))
    }
    for file in ["First.DLL", "Second.exe"] {
        n.read(&refusal(file, 225, false)[0])
    }
    assert!(n.unconfirmed && n.previous_running && n.started_again && n.left_stopped);
    assert!(n.plugin_left && n.reopened && n.desktop_taken && n.desktop_failed);
    assert_eq!(n.blocked.as_deref(), Some("First.DLL"))
}

#[test]
fn the_built_setup_is_a_windows_program_even_before_it_reads_the_arguments() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_car-setup-carrier")).unwrap();
    let pe = u32::from_le_bytes(program[0x3c..0x40].try_into().unwrap()) as usize;
    assert_eq!(&program[pe..pe + 4], b"PE\0\0");
    let subsystem = pe + 24 + 68;
    assert_eq!(
        &program[subsystem..subsystem + 2],
        &[2, 0],
        "a console opens before the first instruction"
    );
}
