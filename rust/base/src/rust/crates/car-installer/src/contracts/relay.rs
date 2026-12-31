use super::*;
use car_ui::{
    access::Value,
    controls::step::Stage::{Done, Now, Todo},
    tree::NodeId,
};

#[test]
fn the_relay_opens_at_verification_and_only_success_closes_it() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let c = Clock::at_moment(Duration::ZERO);
    for &locale in car_words::l10n::OFFERED {
        sheets::measure(locale, 1., |layout, _| {
            for kind in ["install", "another", "update"] {
                let facts = Facts {
                    version: "2".into(),
                    from: "1".into(),
                    ..Default::default()
                };
                let mut ordinary = work::running(Flow::update(facts.clone(), kind != "update"), &c);
                ordinary.words = Words::new(locale);
                assert_eq!(ordinary.bar.shown(&c), 0.);
                let room = layout.build(&ordinary).room;
                assert_eq!(room.width, 600);
                assert!(room.height >= 600);
                for code in [0, 9] {
                    let f =
                        Flow::progress_window(facts.clone(), &["--setup-progress", kind]).unwrap();
                    let mut w = work::running(f, &c);
                    w.words = Words::new(locale);
                    assert_eq!(layout.build(&w).room, room, "{locale} {kind}");
                    for (line, at) in [("", 0.30), ("[ok] Found Codex", 0.40)] {
                        if !line.is_empty() {
                            w.hear(&c, line);
                        }
                        assert_eq!(
                            (w.progress.at, w.bar.shown(&c), w.progress.step),
                            (at, at, "prepare")
                        );
                        assert_eq!(
                            w.progress.listed(&w.flow),
                            [
                                ("ask", Done),
                                ("download", Done),
                                ("verify", Done),
                                ("prepare", Now),
                                ("watcher", Todo),
                                ("dashboard", Todo),
                                ("files", Todo),
                                ("plugin", Todo),
                                ("setup", Todo),
                                ("check", Todo)
                            ]
                        );
                    }
                    w.hear(&c, "Stopping the running watcher");
                    assert_eq!(
                        w.progress.listed(&w.flow)[3..5],
                        [("prepare", Done), ("watcher", Now)]
                    );
                    w.ended(&c, code, false);
                    assert_eq!(w.closed, code == 0);
                    assert_eq!(w.page == Page::Finish, code != 0);
                }
                ordinary.ended(&c, 0, false);
                assert!(!ordinary.closed);
                assert_eq!(ordinary.page, Page::Finish);
            }
        });
    }
}

#[test]
fn only_well_formed_counts_disappear_from_the_log() {
    let c = Clock::at_moment(Duration::ZERO);
    let mut w = work::running(Flow::setup(Facts::default(), &[]), &c);
    for (line, expected) in [
        ("progress: files 3/10", ("files", 3, 10)),
        ("    progress: setup 1/7", ("setup", 1, 7)),
        ("progress: remove_files 0/4", ("remove_files", 0, 4)),
        ("progress: check 8/8", ("check", 8, 8)),
    ] {
        assert_eq!(progress::counted(line), Some(expected));
        w.hear(&c, line);
    }
    assert!(w.log.is_empty());
    for line in [
        "progress: files 11/10",
        "progress: files 3/0",
        "progress: files -1/10",
        "progress: Files 3/10",
        "progress: files 3/10 more",
        "progress:files 3/10",
        "progress: files 3-10",
        "progress: files 3/x",
        "  Copying the program files into place",
        "",
        "progress: 3/10",
    ] {
        assert_eq!(progress::counted(line), None);
        let before = w.log.len();
        w.hear(&c, line);
        assert_eq!(&w.log[before..], format!("{line}\r\n"));
    }
}

#[test]
fn a_completed_count_does_not_swallow_the_next_step_at_the_same_percent() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let c = Clock::at_moment(Duration::ZERO);
    sheets::measure("en", 1., |layout, _| {
        let mut w = work::running(Flow::setup(Facts::default(), &[]), &c);
        for (line, step, percent) in [
            ("Copying the program files into place", "files", 50),
            ("progress: files 1/4", "files", 52),
            ("progress: files 2/4", "files", 55),
            ("progress: setup 1/7", "files", 55),
            ("progress: files 4/4", "files", 60),
            (
                "[ok] Bundled Python 3.13 (no system Python needed)",
                "plugin",
                60,
            ),
            ("Registering the Codex plugin", "plugin", 62),
            ("progress: plugin 2/3", "plugin", 73),
            ("progress: plugin 3/3", "plugin", 78),
            ("Setting up the watcher", "setup", 78),
            ("progress: setup 3/7", "setup", 84),
            ("Checking the installation", "check", 92),
            ("progress: check 8/8", "check", 99),
        ] {
            w.hear(&c, line);
            assert_eq!(w.progress.step, step);
            let view = layout.build(&w);
            let nodes = view.read(&w, &c).0;
            let bar = nodes
                .iter()
                .find(|n| Some(NodeId::of(n.key)) == view.bar)
                .unwrap();
            assert_eq!(bar.said.help, format!("{percent}%"), "{line}");
            assert!(matches!(bar.said.value,Value::Range{at,..} if at==f64::from(percent)));
        }
    });
}
