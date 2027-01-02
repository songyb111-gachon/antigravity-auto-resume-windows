use super::*;

#[test]
fn answers_keep_the_installers_order_and_preserve_startup_on_upgrade() {
    let first = Flow::setup(Facts::default(), &["-SkipStartup"]);
    let persisted = Facts {
        installed: Some(Edition::Standard),
        ..Default::default()
    };
    let upgrade = Flow::setup(persisted.clone(), &["-SkipStartup"]);
    let remove = Flow::setup(persisted.clone(), &["-Uninstall"]);
    let purge = Flow::setup(persisted, &["-Uninstall", "-Purge"]);
    let args = [
        "-Other",
        "-silent",
        "-SkipStartup",
        "-Purge",
        "-Uninstall",
        "-AllowEditionChange",
        "-DeleteSavedAccounts",
        "-OTHER",
        "-Last",
    ];
    assert_eq!(
        first.switches(&args),
        ["-SkipStartup", "-Other", "-Last", "-Silent"]
    );
    assert_eq!(upgrade.switches(&args), ["-Other", "-Last", "-Silent"]);
    assert_eq!(
        remove.switches(&args),
        ["-Uninstall", "-Other", "-Last", "-Silent"]
    );
    assert_eq!(
        purge.switches(&args),
        ["-Uninstall", "-Purge", "-Other", "-Last", "-Silent"]
    );
    #[cfg(not(car_product_file))]
    for script in [
        include_str!("../../../../../setup/rust/install.ps1"),
        include_str!("../../../../../setup/python/install.ps1"),
    ] {
        for name in [
            "Uninstall",
            "Purge",
            "AllowEditionChange",
            "SkipStartup",
            "Silent",
        ] {
            assert!(script.contains(&format!("[switch]${name}")), "{name}");
        }
    }
}

#[test]
fn the_code_and_explanation_agree_with_the_dashboard_offer() {
    for (code, title, why) in [
        (0, "Codex Auto Resume is installed.", "Exit code: 0"),
        (
            1,
            "It did not finish (exit code 1).",
            "The log below is what the installer said.",
        ),
        (
            14,
            "It did not finish (exit code 14).",
            "The other edition is installed here, and it was not changed.",
        ),
        (
            43,
            "It did not finish (exit code 43).",
            "The setup program stopped before the installer ran. The log says why.",
        ),
        (
            -1,
            "The installer could not be started.",
            "The log below is what the installer said.",
        ),
        (
            -2,
            "It is taking longer than usual and is still working in the background. Look at the Dashboard again in a few minutes.",
            "",
        ),
    ] {
        let w = done(Flow::setup(Facts::default(), &[]), code, false);
        let rows = w.rows(Page::Finish);
        assert_eq!(rows[0].text, title);
        if !why.is_empty() {
            assert_eq!(rows[1].text, why);
        }
        assert_eq!(w.open_dashboard(), code == 0);
        assert_eq!(w.enabled(Action::Open), code == 0);
        assert_eq!(
            rows.iter().any(|r| r.text == "Open the Dashboard"),
            code == 0
        );
    }
}

fn notices(w: &Window) -> Vec<String> {
    w.rows(Page::Finish)
        .into_iter()
        .filter(|r| matches!(r.item, Item::Callout))
        .map(|r| r.text)
        .collect()
}

#[test]
fn progress_and_finish_describe_the_same_job_and_only_one_watcher_outcome() {
    let clock = Clock::at_moment(Duration::ZERO);
    let facts = |from: &str, installed| Facts {
        installed,
        version: "2".into(),
        from: from.into(),
        ..Default::default()
    };
    let same = Some(Edition::Standard);
    let setup = |from: &str| Flow::setup(facts(from, same), &[]);
    let install = [
        "Installing",
        "Codex Auto Resume is installed.",
        "설치 중",
        "Codex Auto Resume이 설치되었습니다.",
    ];
    let update = [
        "Updating",
        "Codex Auto Resume is updated.",
        "업데이트 중",
        "Codex Auto Resume이 업데이트되었습니다.",
    ];
    for (f, words) in [
        (Flow::setup(facts("", None), &[]), install),
        (setup("1"), update),
        (setup("3"), update),
        (setup("unreadable"), update),
        (setup(""), update),
        (
            setup("2"),
            [
                "Repairing",
                "Codex Auto Resume is repaired.",
                "복구하는 중",
                "Codex Auto Resume이 복구되었습니다.",
            ],
        ),
        (
            Flow::setup(
                facts("1", Some(Edition::Advanced)),
                &["-AllowEditionChange"],
            ),
            install,
        ),
        (
            Flow::update(facts("1", same), false),
            [
                "Updating",
                "Updated to v2",
                "업데이트 중",
                "v2 버전으로 업데이트되었습니다",
            ],
        ),
        (
            Flow::update(facts("1", same), true),
            [
                "Installing another version",
                "Installed v2",
                "다른 버전 설치 중",
                "v2 버전이 설치되었습니다",
            ],
        ),
    ] {
        for (locale, i, stopped, again) in [
            (
                "en",
                0,
                "The watcher was not running before, so it was left stopped and nothing is being watched yet. Start it with Start watcher on the Dashboard, or open Codex Auto Resume from the Start menu and start it there.",
                "The watcher had ended unexpectedly before, so it was started again and is running.",
            ),
            (
                "ko",
                2,
                "워처가 이전에 실행 중이 아니었으므로 멈춘 채로 두었으며, 아직 아무것도 감시하지 않고 있습니다. 대시보드의 '워처 시작'을 누르거나, 시작 메뉴에서 Codex Auto Resume을 열어 거기서 시작하세요.",
                "워처가 이전에 예기치 않게 끝나 있었으므로 다시 시작했고, 지금 실행 중입니다.",
            ),
        ] {
            let left = "The watcher was not running before this update";
            let started = "The watcher had ended unexpectedly before this repair";
            for (lines, notice, state) in [
                ([started, ""], again, State::Monitoring),
                ([left, ""], stopped, State::Idle),
                ([started, left], stopped, State::Idle),
                ([left, started], stopped, State::Idle),
            ] {
                let mut w = Window::new(f.clone(), Words::new(locale));
                w.shown(&clock);
                for _ in 0..2 {
                    if !w.running() {
                        w.press(Action::Forward, &clock);
                    }
                }
                assert_eq!(w.page, Page::Progress);
                assert_eq!(w.rows(w.page)[0].text, words[i]);
                for line in lines {
                    w.hear(&clock, line);
                }
                w.ended(&clock, 0, false);
                assert_eq!(w.page, Page::Finish);
                assert_eq!(w.rows(w.page)[0].text, words[i + 1]);
                assert_eq!(notices(&w), [notice]);
                sheets::header(&w, state);
            }
        }
    }
}

#[test]
fn warnings_name_the_file_or_give_both_remedies_after_removal() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let clock = Clock::at_moment(Duration::ZERO);
    for (line, file) in [
        (
            "  [x]  A security program on this PC stopped or removed core.dll (Windows error 225).",
            "core.dll",
        ),
        (
            "  [x]  A security program on this PC, or a policy set on it, stopped or removed App.exe (Windows error 1260).",
            "App.exe",
        ),
        (
            "[x]  A security program on this PC may have stopped or removed Example.exe: access denied",
            "Example.exe",
        ),
    ] {
        let mut w = make(Flow::setup(Facts::default(), &[]));
        w.hear(&clock, line);
        w.ended(&clock, 1, false);
        assert_eq!(
            notices(&w),
            [format!(
                "A security program on this PC may have stopped or removed {file}. The log below says whether anything was changed, and where to read more."
            )]
        );
    }
    let mut w = make(Flow::setup(Facts::default(), &["-Uninstall"]));
    w.hear(&clock, "[!]  Codex did not answer within 5 minutes");
    w.ended(&clock, 0, false);
    assert_eq!(
        w.rows(Page::Finish)[0].text,
        "Codex Auto Resume is removed."
    );
    assert!(!w.open_dashboard());
    assert_eq!(
        notices(&w),
        [
            "Codex did not answer within 5 minutes, so its plugin may still be registered there and point at the removed folder. When Codex answers again, remove the plugin in Codex, or run the two commands in the log below."
        ]
    );
}
