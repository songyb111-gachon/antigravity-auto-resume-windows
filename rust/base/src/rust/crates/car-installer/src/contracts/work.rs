use super::*;
use car_ui::{
    clock::{Motion, Pace},
    controls::step::Stage::{Done, Now, Todo},
};

pub(super) fn running(f: Flow, c: &Clock) -> Window {
    let mut w = make(f);
    w.shown(c);
    for _ in 0..2 {
        if w.running() {
            break;
        }
        w.press(Action::Forward, c);
    }
    assert!(w.running());
    w
}

#[test]
fn hiding_catches_up_even_a_throttled_bar() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    for motion in [Motion::All, Motion::Nothing] {
        let c = Clock::new(motion);
        let mut w = running(Flow::setup(Facts::default(), &[]), &c);
        w.unpack(&c, 0.2);
        w.unpack(&c, 0.5);
        assert!(w.bar.shown(&c) < 0.125);
        c.take_pace();
        w.visibility(false);
        assert_eq!(w.bar.shown(&c), 0.125);
        w.unpack(&c, 1.);
        assert_eq!(w.bar.shown(&c), 0.25);
        w.hear(&c, "Copying the program files into place");
        w.hear(&c, "progress: files 1/2");
        w.visibility(true);
        assert_eq!(w.bar.shown(&c), 0.55);
        assert!(!w.bar.is_moving(&c));
        assert_eq!(w.bar.wakes(), None);
        assert_eq!(c.take_pace(), Pace::Still);
        w.visibility(false);
        w.ended(&c, 0, false);
        assert_eq!(w.page, Page::Finish);
        assert_eq!(w.bar.shown(&c), 1.);
    }
}

pub(super) fn routes() -> [Flow; 4] {
    [
        Flow::setup(Facts::default(), &[]),
        Flow::setup(
            Facts {
                installed: Some(Edition::Standard),
                ..Default::default()
            },
            &[],
        ),
        Flow::update(Facts::default(), false),
        Flow::setup(Facts::default(), &["-Uninstall"]),
    ]
}

#[test]
fn every_success_fills_by_four_hundred_milliseconds() {
    for f in routes() {
        let c = Clock::new(Motion::All);
        let mut w = running(f, &c);
        assert!(w.bar.shown(&c) < 1.);
        w.ended(&c, 0, false);
        assert_eq!(w.page, Page::Progress);
        c.tick(Duration::from_millis(400));
        w.tick(&c);
        assert_eq!(w.bar.shown(&c), 1.);
        assert!(!w.bar.is_moving(&c));
        assert_eq!(w.page, Page::Finish);
    }
}

#[cfg(not(car_product_file))]
#[test]
fn both_scripts_read_the_requested_counts() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    for script in [
        include_str!("../../../../../../scripts/bootstrap.ps1"),
        include_str!("../../../../../setup/rust/install.ps1"),
    ] {
        assert!(script.contains(&format!("= $env:{} -ceq '1'", progress::VARIABLE)));
    }
}

// Independent script transcripts. Positions are in hundredths.
pub(super) fn transcript(mode: Mode) -> &'static [(&'static str, u8, &'static str)] {
    match mode {
        Mode::Install => &[
            ("edition: standard", 27, "codex"),
            ("[ok] Found Codex", 30, "prepare"),
            ("Installing program files", 33, "prepare"),
            ("Updating program files", 33, "prepare"),
            ("Stopping the running watcher", 40, "watcher"),
            ("Closing the Dashboard", 45, "dashboard"),
            ("Copying the program files into place", 50, "files"),
            ("[ok] Bundled Python", 60, "plugin"),
            ("[ok] The program files are in place", 60, "plugin"),
            ("Registering the Codex plugin", 62, "plugin"),
            ("Setting up the watcher", 78, "setup"),
            ("Checking the installation", 92, "check"),
        ],
        Mode::Update => &[
            ("Asking github.com which release is newest", 5, "ask"),
            ("Downloading v1", 10, "download"),
            ("SHA-256 ok", 25, "verify"),
            ("[ok] Archive contents verified", 30, "verify"),
            ("Installing", 35, "prepare"),
            ("[ok] Found Codex", 40, "prepare"),
            ("Updating program files", 45, "prepare"),
            ("Stopping the running watcher", 50, "watcher"),
            ("Closing the Dashboard", 53, "dashboard"),
            ("Copying the program files into place", 57, "files"),
            ("[ok] Bundled Python", 65, "plugin"),
            ("Registering the Codex plugin", 68, "plugin"),
            ("Setting up the watcher", 80, "setup"),
            ("Checking the installation", 92, "check"),
        ],
        Mode::Uninstall => &[
            ("Closing the Dashboard", 5, "dashboard"),
            ("Removing the watcher, autostart", 15, "unregister"),
            ("Asking Codex which plugins it has", 30, "codex_wait"),
            ("Removing the Codex plugin", 40, "remove_plugin"),
            ("Removing the marketplace", 50, "remove_plugin"),
            ("Removing program files", 60, "remove_files"),
            ("Releasing the files", 70, "remove_files"),
            ("Removed", 95, "finishing"),
        ],
    }
}
#[test]
fn counts_share_only_the_gap_to_the_next_higher_position() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    for f in routes() {
        let table = progress::milestones(f.mode);
        assert!(table.windows(2).all(|p| p[0].1 <= p[1].1));
        assert!(table.last().unwrap().1 < 1.);
        let lines = transcript(f.mode);
        for &(line, start, key) in lines {
            let mut p = progress::Progress::new(&f);
            assert!(!p.line(f.mode, line));
            let end = lines.iter().find(|r| r.1 > start).map_or(100, |r| r.1);
            let mut last = p.at;
            for n in 0..=7 {
                assert!(p.line(f.mode, &format!("progress: {key} {n}/7")));
                let expected =
                    (f64::from(start) + f64::from(end - start) * f64::from(n) / 7.) / 100.;
                assert!(
                    (p.at - expected.min(0.99)).abs() < 1e-10,
                    "{line} {n}: {}",
                    p.at
                );
                assert!(p.at >= last && p.at <= 0.99);
                last = p.at;
            }
            p.line(f.mode, &format!("progress: {key} 0/7"));
            assert_eq!(p.at, last);
        }
    }
}

#[test]
fn plain_lines_and_unpacking_alone_advance_the_sheet() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    for (f, keys) in routes().into_iter().zip([
        "unpack codex prepare files plugin setup check",
        "unpack codex prepare watcher dashboard files plugin setup check",
        "ask download verify prepare watcher dashboard files plugin setup check",
        "unpack dashboard unregister codex_wait remove_plugin remove_files finishing",
    ]) {
        let c = Clock::at_moment(Duration::ZERO);
        let mut w = running(f, &c);
        let mut list: Vec<_> = keys.split_whitespace().map(|k| (k, Todo)).collect();
        assert_eq!(w.progress.listed(&w.flow), list);
        if w.flow.mode == Mode::Update {
            w.hear(&c, "edition: standard");
            assert_eq!((w.progress.step, w.progress.at), ("starting", 0.));
        }
        let mut at: f64 = 0.;
        if w.flow.unpacks {
            for share in [0., 0.5, 1.] {
                w.unpack(&c, share);
                at = share / 4.;
                assert_eq!(w.bar.shown(&c), at);
            }
            list[0].1 = Now;
        }
        if w.flow.mode == Mode::Uninstall {
            // The real script prints these non-milestone replies between steps.
            w.hear(&c, "Codex Auto Resume");
            assert_eq!(w.progress.step, "unpack");
        }
        for &(line, n, step) in transcript(w.flow.mode) {
            if !keys.split_whitespace().any(|k| k == step) {
                continue;
            }
            w.hear(&c, line);
            if step == "dashboard" {
                w.hear(&c, "  [ok] The Dashboard closed");
                assert_eq!(w.progress.step, "dashboard");
            }
            w.hear(&c, line);
            w.hear(&c, "작업 중");
            at = at.max(f64::from(n) / 100.);
            assert_eq!(
                (w.progress.step, w.progress.at, w.bar.shown(&c)),
                (step, at, at)
            );
            for (key, mark) in &mut list {
                *mark = if *key == step {
                    Now
                } else if *mark == Now {
                    Done
                } else {
                    *mark
                };
            }
            assert_eq!(w.progress.listed(&w.flow), list);
            let rows = w.rows(Page::Progress);
            assert_eq!(rows[1].text, w.words.step(step));
            let labels: Vec<_> = rows
                .iter()
                .filter_map(|r| match &r.item {
                    Item::Step(mark, _) => Some((r.text.clone(), *mark)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                labels,
                list.iter()
                    .map(|(k, m)| (w.words.say(&format!("installer.steps.{k}")), *m))
                    .collect::<Vec<_>>()
            );
        }
        w.hear(&c, "edition: standard");
        assert_eq!(w.progress.at, at);
        assert!((0.9..1.).contains(&at));
    }
}

#[test]
fn a_clock_cannot_complete_a_step_and_skipped_steps_vanish() {
    for f in routes().into_iter().skip(1) {
        let c = Clock::new(Motion::All);
        let mut w = running(f, &c);
        w.unpack(&c, 1.);
        let before = w.progress.listed(&w.flow);
        c.tick(Duration::from_secs(2));
        w.tick(&c);
        assert_eq!(w.progress.listed(&w.flow), before);
        w.hear(
            &c,
            if w.flow.mode == Mode::Uninstall {
                "Removing the watcher, autostart"
            } else {
                "Copying the program files into place"
            },
        );
        let after = w.progress.listed(&w.flow);
        assert!(before.contains(&("dashboard", Todo)));
        assert!(
            after
                .iter()
                .all(|r| !matches!(r.0, "watcher" | "dashboard"))
        );
        assert_eq!(after.contains(&("unpack", Done)), w.flow.unpacks);
        c.tick(Duration::from_secs(30));
        w.tick(&c);
        assert_eq!(w.progress.listed(&w.flow), after);
    }
}

#[cfg(not(car_product_file))]
#[test]
fn the_plugin_question_precedes_the_wait_and_a_timeout_ends_the_calls() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let script = include_str!("../../../../../setup/rust/install.ps1");
    let defs = script
        .lines()
        .filter(|s| {
            s.starts_with("function Step ")
                || s.starts_with("function Warn ")
                || s.starts_with("$CodexListSeconds =")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let start = script.find("Step 'Asking Codex which plugins").unwrap();
    let block = script[start..]
        .split_once("        if ($script:CodexTimedOut) { }")
        .unwrap()
        .0;
    for timeout in [false, true] {
        let probe = format!(
            r#"
$ErrorActionPreference='Stop'
{defs}
$PluginName='sample'
$MarketplaceName='local'
$codex='stub'
$script:CodexTimedOut=$false
function Get-InstalledPluginSource {{
    Write-Host 'listing'
    Start-Sleep -Milliseconds 30
    $script:CodexTimedOut=[bool]{flag}
    return ''
}}
function Invoke-Codex {{ throw 'unexpected removal' }}
function Get-MarketplaceRoot {{ Write-Host 'marketplace' }}
{block}
"#,
            flag = u8::from(timeout)
        );
        let powershell = format!(
            r"{}\System32\WindowsPowerShell\v1.0\powershell.exe",
            std::env::var("SystemRoot").unwrap()
        );
        let asked = [
            &powershell,
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &probe,
        ];
        let (done, out, errors) = ran(&asked, &temp());
        assert!(done, "{errors}");
        let mut lines = out.lines().map(str::trim).filter(|s| !s.is_empty());
        let c = Clock::at_moment(Duration::ZERO);
        let mut w = running(Flow::setup(Facts::default(), &["-Uninstall"]), &c);
        w.hear(&c, lines.next().unwrap());
        assert_eq!((w.progress.step, w.progress.at), ("codex_wait", 0.30));
        assert_eq!(lines.next(), Some("listing"));
        for line in lines {
            w.hear(&c, line)
        }
        assert_eq!(out.lines().filter(|s| s.trim() == "listing").count(), 1);
        assert_eq!(
            out.contains("Codex did not answer within 5 minutes"),
            timeout
        );
        assert_eq!(
            out.lines().any(|line| line.trim() == "marketplace"),
            !timeout
        );
        for cmd in [
            "codex plugin remove sample@local",
            "codex plugin marketplace remove local",
        ] {
            assert_eq!(out.contains(cmd), timeout);
        }
        assert_eq!(w.notices.plugin_left, timeout);
        w.ended(&c, 0, false);
        let calls = w
            .rows(Page::Finish)
            .into_iter()
            .filter(|r| matches!(r.item, Item::Callout))
            .map(|r| r.text)
            .collect::<Vec<_>>();
        let warning = w
            .words
            .fill("installer.done.plugin_left", &[("minutes", "5")]);
        assert!(
            warning.contains('5') && warning.contains("two"),
            "{warning}"
        );
        assert_eq!(calls, if timeout { vec![warning] } else { vec![] });
    }
}
