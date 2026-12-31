use car_installer::{
    progress::milestones,
    runner::{Delivery, Run, ScriptClock},
    window::{Action, Close, Effect, Window},
    *,
};
use car_ui::{
    clock::{Clock, Motion},
    light::State,
};
use std::time::Duration;

fn ready(f: Flow, c: &Clock) -> Window {
    let mut w = Window::new(f, Words::new("en"));
    let mut effect = w.shown(c);
    for _ in 0..2 {
        if effect == Effect::Start {
            break;
        }
        if w.enabled(Action::Change) {
            w.press(Action::Change, c);
        }
        effect = w.press(Action::Forward, c)
    }
    assert_eq!(effect, Effect::Start);
    assert_eq!(w.shown(c), Effect::None);
    assert_eq!(w.page, Page::Progress);
    assert!(!w.enabled(Action::Cancel));
    w
}

fn play(w: &mut Window, c: &Clock, events: &[Delivery]) {
    let mut run = Run::default();
    for event in events {
        run.tell(event.clone())
    }
    while run.waiting() {
        assert!(w.running() && !w.closed);
        run.hear(w, c);
    }
}

#[test]
fn fail_close_and_shutdown_at_each_step() {
    use Delivery::*;
    let c = Clock::at_moment(Duration::ZERO);
    let repair = Facts {
        installed: Some(Edition::Standard),
        version: "0.6.28".into(),
        from: "0.6.28".into(),
        ..Facts::default()
    };
    let switch = Facts {
        installed: Some(Edition::Advanced),
        accounts: true,
        ..Facts::default()
    };
    let flows = [
        Flow::setup(Facts::default(), &[]),
        Flow::setup(repair, &[]),
        Flow::setup(switch, &[]),
        Flow::setup(Facts::default(), &["-Uninstall"]),
        Flow::new(Mode::Uninstall, Facts::default()),
        Flow::update(Facts::default(), false),
        Flow::update(Facts::default(), true),
    ];
    for f in flows {
        let mut events = vec![];
        let mut stops = vec![(0, "starting")];
        if f.unpacks {
            events.push(Unpacked(0.5));
            events.push(Unpacked(1.));
            stops.push((events.len(), "unpack"));
        }
        for &(prefix, _, step) in milestones(f.mode) {
            if stops.last().unwrap().1 == step {
                continue;
            }
            events.push(Line(format!("  {prefix}...")));
            events.push(Line(format!("  progress: {step} 1/2")));
            stops.push((events.len(), step));
        }
        for (stop, step) in stops {
            for shutdown in [true, false] {
                let mut w = ready(f.clone(), &c);
                play(&mut w, &c, &events[..stop]);
                assert_eq!(w.progress.step, step);
                assert!(!w.log.contains("progress:"));
                let at = w.progress.at;
                assert_eq!(w.bar.shown(&c), at);
                assert!(at < 1.);
                w.press(Action::Toggle, &c);
                assert!(!w.enabled(Action::Log));
                assert_eq!(w.close(Close::User), Effect::None);
                assert!(w.warning && w.running() && !w.closed);
                if shutdown {
                    let old = w.log.clone();
                    assert_eq!(w.close(Close::Shutdown), Effect::Closed);
                    w.hear(&c, "late");
                    assert_eq!(w.ended(&c, 0, false), Effect::None);
                    assert_eq!(w.log, old);
                    assert_eq!(w.code, None);
                } else {
                    play(
                        &mut w,
                        &c,
                        &[
                            Line("failure".into()),
                            Ended {
                                code: 42,
                                shortcut: false,
                            },
                        ],
                    );
                    assert_eq!(w.page, Page::Finish);
                    assert_eq!(w.state(), State::Idle);
                    assert!(w.enabled(Action::Log) && !w.enabled(Action::Toggle));
                    assert!(w.log.ends_with("failure\r\nExit code: 42\r\n"));
                    assert_eq!(w.progress.at, at);
                    assert!(!w.open_dashboard());
                    assert_eq!(w.press(Action::Forward, &c), Effect::Closed);
                }
            }
        }
    }
}

#[test]
fn notes_are_the_only_question_during_an_update() {
    let c = Clock::at_moment(Duration::ZERO);
    for another in [true, false] {
        let mut w = ready(Flow::update(Facts::default(), another), &c);
        w.ask(&c, None);
        if another {
            assert_eq!(w.page, Page::Progress);
            assert!(!w.enabled(Action::Notes));
        } else {
            assert_eq!(w.page, Page::Notes);
            assert_eq!(w.press(Action::Cancel, &c), Effect::Answer(false));
            assert_eq!(w.press(Action::Forward, &c), Effect::None);
            assert_eq!(w.ended(&c, LATER, false), Effect::Closed);
            assert!(w.log.is_empty())
        }
    }
    let mut w = ready(Flow::update(Facts::default(), false), &c);
    w.ask(&c, Some("## v0.6.28".into()));
    assert_eq!(w.press(Action::Forward, &c), Effect::Answer(true));
    assert_eq!(w.page, Page::Progress);
    assert_eq!(w.ended(&c, HANDED_OVER, false), Effect::Closed);
    assert!(w.log.is_empty());
    let mut t = ScriptClock::default();
    let sec = Duration::from_secs;
    t.pause(sec(10));
    t.pause(sec(20));
    assert!(!t.over(sec(4000)));
    t.resume(sec(4010));
    t.resume(sec(9999));
    assert!(!t.over(sec(5799)));
    assert!(t.over(sec(5800)));
}

#[test]
fn the_clock_follows_work_and_success_waits_for_the_fill() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let c = Clock::new(Motion::All);
    let mut w = ready(Flow::setup(Facts::default(), &[]), &c);
    let mut last = 0.;
    for n in 0..=120 {
        c.tick(Duration::from_millis(n * 16));
        match n {
            1 => w.unpack(&c, 0.5),
            2 => w.unpack(&c, 0.4),
            3 => w.hear(&c, "Copying the program files into place"),
            5 => w.hear(&c, "progress: files 1/2"),
            8 => w.hear(&c, "progress: files 0/2"),
            _ => {}
        }
        let shown = w.bar.shown(&c);
        assert!((last..=w.progress.at).contains(&shown));
        assert!(shown <= 0.55);
        last = shown;
    }
    assert_eq!(last, 0.55);
    w.ended(&c, 0, true);
    assert_eq!(w.page, Page::Progress);
    c.tick(c.now() + car_ui::controls::progress::FINISH);
    w.tick(&c);
    assert_eq!(w.bar.shown(&c), 1.);
    assert_eq!(w.page, Page::Finish);
    assert!(w.open_dashboard());
    w.press(Action::Open, &c);
    assert!(!w.open_dashboard());
    assert!(w.flow.answers.shortcut);
    w.press(Action::Shortcut, &c);
    assert_eq!(
        w.press(Action::Forward, &c),
        Effect::Shortcut(Shortcut::Remove)
    );
    assert_eq!(w.changed(&c, 3, "failed"), Effect::None);
    assert!(w.notices.desktop_taken && w.log.contains("    failed\r\n"));
    assert_eq!(w.press(Action::Forward, &c), Effect::Closed);
}

#[test]
fn maintenance_back_and_disabled_consent_cannot_start_removal_or_switch() {
    let c = Clock::at_moment(Duration::ZERO);
    let facts = Facts {
        installed: Some(Edition::Standard),
        version: "1".into(),
        from: "1".into(),
        ..Facts::default()
    };
    let mut w = Window::new(Flow::setup(facts.clone(), &[]), Words::new("en"));
    w.press(Action::Remove, &c);
    assert_eq!(w.press(Action::Forward, &c), Effect::None);
    assert_eq!(w.page, Page::Confirm);
    w.press(Action::Purge, &c);
    w.press(Action::Back, &c);
    w.press(Action::Repair, &c);
    assert_eq!(w.press(Action::Forward, &c), Effect::Start);
    assert_eq!(w.flow.switches(&[]), ["-Silent"]);
    let switch = Facts {
        edition: Edition::Advanced,
        ..facts
    };
    let mut w = Window::new(Flow::setup(switch, &[]), Words::new("en"));
    w.language("ko");
    assert_eq!(w.words.0, "ko");
    w.press(Action::Forward, &c);
    assert_eq!(w.focus, Some(Action::Change));
    assert_eq!(w.press(Action::Forward, &c), Effect::None);
    w.press(Action::Change, &c);
    assert_eq!(w.press(Action::Forward, &c), Effect::Start);
}

#[test]
fn the_relay_takes_up_the_bootstraps_last_milestone_and_keeps_every_step() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    use car_ui::controls::step::Stage::{Done, Now, Todo};
    let script = include_str!("../../../../../scripts/bootstrap.ps1");
    let (before, _) = script
        .split_once("if ($handover) { Ok ('The archive asks")
        .unwrap();
    let verified = before
        .rsplit_once("Ok ('")
        .unwrap()
        .1
        .split_once('\'')
        .unwrap()
        .0;
    let c = Clock::at_moment(Duration::ZERO);
    let mut bootstrap = ready(Flow::update(Facts::default(), false), &c);
    bootstrap.hear(&c, &format!("[ok] {verified}0.6.29"));
    assert_eq!(
        (bootstrap.progress.step, bootstrap.progress.at),
        ("verify", 0.30)
    );

    for kind in ["install", "another", "update"] {
        let mut w = ready(Flow::handover(Facts::default(), kind).unwrap(), &c);
        assert_eq!(w.progress.at, bootstrap.progress.at);
        let steps = [
            "ask",
            "download",
            "verify",
            "prepare",
            "watcher",
            "dashboard",
            "files",
            "plugin",
            "setup",
            "check",
        ];
        for (i, line) in [
            None,
            Some("Stopping the running watcher"),
            Some("Closing the Dashboard"),
            Some("Copying the program files into place"),
            Some("[ok] The program files are in place"),
            Some("Setting up the watcher"),
            Some("Checking the installation"),
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(line) = line {
                let at = w.progress.at;
                w.hear(&c, line);
                assert!(w.progress.at > at);
            }
            let mut expected = [Todo; 10];
            expected[..i + 3].fill(Done);
            expected[i + 3] = Now;
            assert_eq!(
                w.progress.listed(&w.flow),
                steps.into_iter().zip(expected).collect::<Vec<_>>()
            );
        }
        assert_eq!(w.ended(&c, 9, false), Effect::None);
        assert_eq!(w.page, Page::Finish);
        assert!(!w.closed);
    }
}

#[test]
fn handover_opens_after_verify_and_the_owner_cannot_dismiss_a_modal_finish() {
    let c = Clock::at_moment(Duration::ZERO);
    for kind in ["install", "another", "update"] {
        let mut w = ready(Flow::handover(Facts::default(), kind).unwrap(), &c);
        assert_eq!(w.progress.step, "prepare");
        assert_eq!(w.progress.at, 0.30);
        assert_eq!(w.ended(&c, 0, false), Effect::Closed);
    }
    for (code, state) in [
        (STILL_RUNNING, State::Checking),
        (NOT_STARTED, State::Idle),
        (0, State::Attention),
    ] {
        let mut w = ready(Flow::update(Facts::default(), true), &c);
        w.modal = true;
        w.hear(&c, "The previous version of the watcher was asked to stop");
        w.ended(&c, code, false);
        assert_eq!(w.state(), state);
        assert_eq!(w.log.contains("Exit code:"), code == 0);
        assert_eq!(w.close(Close::Owner), Effect::None);
        assert_eq!(w.close(Close::TaskManager), Effect::None);
        assert_eq!(w.close(Close::User), Effect::Closed);
    }
}

#[test]
fn the_rust_installers_last_word_reports_a_watcher_started_again() {
    use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};
    let script = include_str!("../../../../setup/rust/install.ps1");
    let block = |from: &str, to: &str| {
        let start = script.find(from).unwrap();
        script[start..].split_once(to).unwrap().0
    };
    let call = block(
        "$SETUP_UNCONFIRMED = 2",
        "if ($code -ne 0 -and -not $watcherUnconfirmed",
    );
    let word = block(
        "$keptLine = if ($repair)",
        "Write-Host 'To change anything:",
    );
    let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    for (repair, action, kept) in [(false, "update", "Updated"), (true, "repair", "Repaired")] {
        let probe = format!(
            r#"
$ErrorActionPreference = 'Stop'
function Invoke-Setup {{
    if ($env:CODEX_AUTO_RESUME_SETUP_SAYS_STARTED_AGAIN -ne '1') {{ throw 'not asked' }}
    return 5
}}
function Get-MissingWatcherFile {{ return $null }}
$setupArgs = @('setup','--keep-state','--watcher-was-stopped')
$upgrade = $true
$repair = [bool]{flag}
$previousWatcherStillRunning = $false
{call}
if ($code -ne 0 -or !$watcherStartedAgain -or $watcherLeftStopped -or $env:CODEX_AUTO_RESUME_SETUP_SAYS_STARTED_AGAIN) {{ throw 'setup answer' }}
{word}
"#,
            flag = u8::from(repair)
        );
        let output = Command::new(&shell)
            .args(["-NoProfile", "-NonInteractive", "-Command", &probe])
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(
            said.contains(&format!(
                "{kept}. Your settings and pending recoveries were kept."
            )),
            "{said}"
        );
        assert!(said.contains(&format!("The watcher had ended unexpectedly before this {action} (in this sign-in, not by a stop or a restart), so it was started again and is running.")), "{said}");
        assert!(!said.contains("The watcher was not running") && !said.contains("left stopped"));
    }
}
