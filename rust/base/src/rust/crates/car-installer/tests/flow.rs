use Edition::*;
use Mode::*;
use Page::*;
use car_installer::{
    lines::*,
    progress::{counted, milestones},
    *,
};
use car_ui::controls::step::Stage;

// Hand-transcribed InstallerFlow.Pages, Choose, Switches and SetupWindow.FlowFor.
fn facts(installed: Option<Edition>) -> Facts {
    Facts {
        installed,
        from: "0.6.27".into(),
        version: "0.6.28".into(),
        accounts: true,
        ..Facts::default()
    }
}
#[test]
fn routes_and_answers() {
    let mut first = Flow::setup(facts(None), &[]);
    assert_eq!(first.pages(), [Welcome, Options, Progress, Finish]);
    assert_eq!(
        first.switches(&[
            "-SkipStartup",
            "-Uninstall",
            "-Purge",
            "-Silent",
            "-Extra",
            "-extra"
        ]),
        ["-Extra", "-Silent"]
    );
    first.answers.sign_in = false;
    assert_eq!(first.switches(&[]), ["-SkipStartup", "-Silent"]);
    let mut change = Flow::setup(
        facts(Some(Advanced)),
        &["-SkipStartup", "-DeleteSavedAccounts"],
    );
    assert!(!change.can_start());
    assert_eq!(change.switches(&[]), ["-Silent"]);
    change.answers.change = true;
    assert_eq!(
        change.switches(&[]),
        if car_brand::names::IS_CODEX {
            vec!["-AllowEditionChange", "-DeleteSavedAccounts", "-Silent"]
        } else {
            vec!["-AllowEditionChange", "-Silent"]
        }
    );
    change.facts.accounts = false;
    assert_eq!(change.switches(&[]), ["-AllowEditionChange", "-Silent"]);
    let upgrading = Flow::setup(facts(Some(Standard)), &[]);
    assert!(upgrading.updates_installed());
    let mut same = facts(Some(Standard));
    same.version.clone_from(&same.from);
    let mut f = Flow::setup(same, &[]);
    assert!(f.repair());
    assert_eq!(f.pages(), [Maintain, Confirm, Progress, Finish]);
    f.choose(true);
    f.answers.purge = true;
    assert_eq!(f.switches(&[]), ["-Uninstall", "-Purge", "-Silent"]);
    f.choose(false);
    assert_eq!(f.switches(&[]), ["-Silent"]);
    assert_eq!(
        Flow::setup(facts(None), &["-uninstall"]).pages(),
        [Confirm, Progress, Finish]
    );
    assert_eq!(
        Flow::update(facts(None), false).pages(),
        [Progress, Notes, Finish]
    );
    assert_eq!(Flow::update(facts(None), true).pages(), [Progress, Finish]);
}
#[test]
fn interrupted_first_and_kept_choices() {
    let mut f = facts(Some(Standard));
    f.edition = Advanced;
    f.interrupted = Some("first-advanced old off -".into());
    let first = Flow::setup(f, &[]);
    assert!(first.choices_come_back() && !first.upgrade() && !first.answers.sign_in);
    for (left, args, on) in [
        (None, vec![], true),
        (Some(true), vec!["-skipstartup"], false),
        (Some(false), vec![], false),
    ] {
        let mut f = facts(None);
        f.sign_in_left = left;
        assert_eq!(Flow::setup(f, &args).answers.sign_in, on)
    }
    assert_eq!(version(r#"{"version":"0.6.26"}"#), "0.6.26");
    assert_eq!(version(r#"{"version":1}"#), "");
}
#[test]
fn the_three_tables_match_the_original_prefixes_places_and_steps_in_order() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    // Preserve the original mode boundaries and spaces at the ends of prefixes.
    let mut actual = vec![];
    for (name, mode) in [
        ("install", Install),
        ("update", Update),
        ("uninstall", Uninstall),
    ] {
        for &(prefix, at, step) in milestones(mode) {
            actual.push(format!("{name} {at:.2} {step} {prefix:?}"));
        }
    }
    assert_eq!(
        actual,
        include_str!("milestones.txt").lines().collect::<Vec<_>>()
    );
}
#[test]
fn unpack_does_not_swallow_removal_steps_and_counts_are_local() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let f = Flow::setup(facts(Some(Standard)), &["-Uninstall"]);
    let mut p = progress::Progress::new(&f);
    p.unpack(1.);
    for (line, step, at) in [
        ("Closing the Dashboard", "dashboard", 0.25),
        ("Removing the watcher, autostart", "unregister", 0.25),
        ("Asking Codex which plugins it has", "codex_wait", 0.3),
    ] {
        p.line(f.mode, line);
        assert_eq!((p.step, p.at), (step, at));
    }
    assert_eq!(p.listed(&f)[2], ("unregister", Stage::Done));
    for invalid in [
        "progress: files 1/0",
        "progress: files 3/2",
        "progress: f  2/2",
        "progress: a +1/3",
        "progress: _ 0/2147483648",
        "progress: A 1/2",
    ] {
        assert!(counted(invalid).is_none())
    }
    assert!(p.line(f.mode, " progress: setup 1/1"));
    assert_eq!(p.at, 0.3);
    p.line(f.mode, "progress: codex_wait 1/2");
    assert_eq!(p.at, 0.35);
    p.line(f.mode, "Removed");
    p.line(f.mode, "progress: finishing 1/1");
    assert_eq!(p.at, 0.99);
}
#[test]
fn counted_progress_has_a_ceiling_and_keeps_the_step_that_earned_it() {
    let f = Flow::update(Facts::default(), true);
    let mut p = progress::Progress::new(&f);
    let first = p.at;
    let mut line = |s: &str| (p.line(f.mode, s), p.at);
    // A count of a step that is not under way moves nothing, and is no line of the log either.
    assert_eq!(line("progress: download 2/2"), (true, first));
    assert_eq!(line("Downloading v2"), (false, 0.1));
    for wrong in [
        "progress: download 20/10",
        "progress: download 0/0",
        "progress: A 1/1",
        "progress: download +1/4",
        "progress: download 2/2147483648",
    ] {
        assert_eq!(line(wrong), (false, 0.1), "{wrong}");
    }
    assert_eq!(line("progress: verify 1/1"), (true, 0.1));
    let (heard, at) = line("progress: download 1/2");
    assert!(heard && (at - 0.175).abs() < 1e-9);
    assert_eq!(line("progress: download 2/2"), (true, 0.25));
    line("Asking github.com which release is newest");
    assert_eq!(line("progress: download 1/2"), (true, 0.25));
    line("Checking the installation");
    assert_eq!(line("progress: check 9/9"), (true, 0.99));
}
#[test]
fn refusal_and_notes() {
    for error in [0, 2, 3, 5, 225, 226, 1260, 4551, 77] {
        let lines = refusal(r"D:\Example\Setup.EXE", error, true);
        assert_eq!(blocked_file(lines[0].trim()), Some("Setup.EXE"));
        assert!(lines[1].ends_with("goes on."));
    }
    let part = notes::section(
        "## v1.20\nno\n## v1.2 - Changes\n\n- **One**\n   more\n* [Two](link) here\n* [only](link)\n## v1.1\nold",
        "1.2",
    )
    .unwrap();
    assert_eq!(
        notes::readable(&part),
        "v1.2 - Changes\r\n\r\n• One more\r\n• Two here"
    );
    assert_eq!(notes::brief(&part, 2), "v1.2 - Changes\r\nOne more");
    let part = notes::section(
        "## v2.3\nwrong\n## v2 release\n\n- **One**\n  wrapped\n- [A](url) + `*`\n## v1\nold",
        "2",
    );
    assert_eq!(
        notes::readable(&part.unwrap()),
        "v2 release\r\n\r\n• One wrapped\r\n• A + *"
    );
    assert_eq!(relay([Ok(format!("{END}-2"))], |_| panic!()), -2);
    assert_eq!(relay([], |_| panic!()), 1);
}
#[test]
fn codes_and_languages() {
    let f = Flow::setup(facts(None), &[]);
    let en = Words::new("en");
    assert_eq!(en.headline(&f, 47), "It did not finish (exit code 47).");
    for code in 0..=47 {
        assert_eq!(
            en.explain(code).is_some(),
            code == 14 || (40..=46).contains(&code)
        )
    }
    for &locale in car_words::l10n::OFFERED {
        let w = Words::new(locale);
        assert_eq!(w.0, locale);
        for mode in [Install, Update, Uninstall] {
            for &(_, _, step) in milestones(mode) {
                // A names table tried without its product's catalog: its own steps have no text to hold here.
                let text =
                    |part| car_words::l10n::text(&format!("installer.{part}.{step}"), locale, &[]);
                if !car_brand::names::IS_CODEX
                    && car_words::l10n::LEFT_OUT.is_empty()
                    && text("step").is_none()
                    && text("steps").is_none()
                {
                    continue;
                }
                assert_ne!(w.step(step), w.step("starting"));
                assert!(
                    !w.say(&format!("installer.steps.{step}"))
                        .starts_with("installer.")
                );
            }
        }
    }
}
