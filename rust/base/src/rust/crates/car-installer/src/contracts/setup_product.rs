use super::*;
use car_brand::{names, product_text};

fn sample() -> bool {
    matches!(product_text!(report_version, ""), "sample_version")
}

#[test]
fn pages_and_lines() {
    let w = make(Flow::setup(Facts::default(), &[]));
    let plugin = names::IS_CODEX || matches!(product_text!(setup_plugin, ""), "yes");
    if sample() {
        assert!(plugin)
    }
    for (page, key) in [
        (Page::Options, "installer.options.plugin"),
        (Page::Options, "installer.options.plugin_name"),
        (Page::Confirm, "installer.uninstall.what"),
    ] {
        assert_eq!(
            w.rows(page).iter().any(|r| r.text == w.words.say(key)),
            plugin
        );
    }
    for (mode, expected) in [
        (
            Mode::Install,
            vec![
                ("Checking the Example plugin", 0.27, "plugin_check"),
                ("Copying the Example plugin", 0.62, "plugin"),
            ],
        ),
        (
            Mode::Update,
            vec![
                ("Checking the Example plugin", 0.40, "prepare"),
                ("Copying the Example plugin", 0.68, "plugin"),
            ],
        ),
        (
            Mode::Uninstall,
            vec![("Removing the Example plugin", 0.40, "remove_plugin")],
        ),
    ] {
        let lines = progress::milestones(mode);
        assert!(lines.windows(2).all(|pair| pair[0].1 <= pair[1].1));
        if sample() || names::IS_CODEX {
            for line in expected {
                assert_eq!(lines.contains(&line), sample());
            }
            assert_eq!(lines.iter().any(|m| m.0.contains("Codex")), names::IS_CODEX);
        }
    }
    let mut progress = progress::Progress::new(&w.flow);
    progress.line(Mode::Update, "Installing program files");
    assert_eq!(progress.at, 0.35);
}

fn callout(w: &Window, key: &str) -> bool {
    w.rows(Page::Finish)
        .iter()
        .any(|r| matches!(r.item, Item::Callout) && r.text == w.words.say(key))
}

#[test]
fn only_a_preflight_failure_can_restart() {
    if !sample() && !names::IS_CODEX {
        return;
    }
    let c = Clock::at_moment(Duration::ZERO);
    for f in work::routes() {
        let (mut line, mut other) = (
            "[x]  Example held before changes",
            "Close Example before removing",
        );
        if f.mode == Mode::Uninstall {
            std::mem::swap(&mut line, &mut other);
        }
        for (said, code) in [
            (line, 0),
            (other, 1),
            (line, NOT_STARTED),
            (line, STILL_RUNNING),
            ("files held", 1),
        ] {
            let mut w = work::running(f.clone(), &c);
            w.hear(&c, said);
            w.ended(&c, code, false);
            assert!(!w.held());
        }
        let mut late = work::running(f.clone(), &c);
        late.hear(&c, "Closing the Dashboard");
        late.hear(&c, line);
        late.ended(&c, 1, false);
        assert!(!late.held());
        let mut w = work::running(f, &c);
        let answers = w.flow.answers.clone();
        w.unpack(&c, 1.);
        w.hear(&c, "Without Example tools available");
        w.hear(&c, &format!("  {line}."));
        assert!(!w.held());
        w.ended(&c, 1, false);
        assert_eq!(callout(&w, "installer.done.blocked"), sample());
        assert!(!callout(&w, "installer.done.unconfirmed"));
        assert_eq!(w.enabled(Action::Cancel), sample());
        if !sample() {
            continue;
        }
        assert_eq!(
            w.buttons(),
            vec![
                (Action::Forward, w.words.say("action.install")),
                (Action::Cancel, w.words.say("action.close"))
            ]
        );
        let log = w.log.clone();
        assert_eq!(w.press(Action::Forward, &c), Effect::Start);
        assert_eq!(w.press(Action::Forward, &c), Effect::None);
        assert_eq!(w.flow.answers, answers);
        assert_eq!(
            (w.page, w.progress.step, w.code),
            (Page::Progress, "starting", None)
        );
        assert_eq!(w.bar.shown(&c), 0.);
        assert!(!w.notices.held && !w.notices.without);
        w.hear(&c, line);
        w.ended(&c, 1, false);
        assert!(w.log.starts_with(&log));
        assert_eq!(w.press(Action::Cancel, &c), Effect::Closed);
    }
}

#[test]
fn success_with_missing_tools() {
    let c = Clock::at_moment(Duration::ZERO);
    let mut w = work::running(Flow::setup(Facts::default(), &[]), &c);
    w.hear(&c, "Without Example tools available");
    w.visibility(false);
    w.ended(&c, 0, false);
    assert_eq!(w.page, Page::Finish);
    if sample() || names::IS_CODEX {
        assert_eq!(callout(&w, "installer.done.unconfirmed"), sample());
    }
}
