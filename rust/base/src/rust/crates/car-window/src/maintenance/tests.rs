//! No live starts or writes. The simulated child owns one reply channel per run.
use super::*;
use crate::{
    data::{Data, tests::golden},
    pages::statistics::audit::matrix,
};
use car_ui::audit::Checks;
use std::{path::Path, sync::mpsc};

fn fake(job: Job) -> Receiver<Event> {
    let (tx, rx) = mpsc::channel();
    let event = match job {
        Job::Repair => Event::Repaired(Repair::parse(2, "state: kept", "")),
        Job::Check => Event::Checked(Update::parse(
            10,
            "compatibility: refreshed 23\nupdate: available 1 2",
            "",
        )),
    };
    tx.send(event).unwrap();
    rx
}
struct Page {
    d: Data,
    work: Maintenance,
    compat: Compatibility,
    reads: Supplements,
}
impl Page {
    fn new() -> Self {
        let mut d = Data::new();
        d.now = 1800000000.;
        d.still_shift = Some(0.);
        Self {
            d,
            work: Maintenance {
                launch: Some(fake),
                ..Default::default()
            },
            compat: Default::default(),
            reads: Default::default(),
        }
    }
    fn send(&mut self, m: Message) -> Vec<Effect> {
        let mut out = vec![];
        self.work.receive(
            m,
            &Words {
                locale: "en",
                data: &self.d,
            },
            &mut self.compat,
            &mut self.reads,
            &mut out,
        );
        out
    }
}
/// The update a person said yes to, as the shell is asked to run it.
fn offered(p: &mut Page) -> crate::page::Setup {
    p.send(Message::Press("action.check_updates"));
    p.send(Message::Tick);
    p.send(Message::Reply("live", golden("compatibility")));
    assert!(p.send(answer("update", false)).len() == 1);
    p.send(Message::Press("action.check_updates"));
    p.send(Message::Tick);
    p.send(Message::Reply("live", golden("compatibility")));
    let mut out = p.send(answer("update", true));
    let Some(Effect::Setup("install", setup)) = out.pop() else {
        panic!()
    };
    assert!(out.is_empty());
    setup
}
/// The window's worker ends as `code` and `said`, and the window closes.
fn ended(p: &mut Page, code: i32, said: &str, dashboard: bool, taken: bool) -> Vec<Effect> {
    let run = &p.work.installing.as_ref().unwrap().run;
    let result = Update::parse(code, said, "");
    let code = result.ending();
    run.complete(result);
    assert!(p.work.installing() && p.work.working() && p.work.busy());
    let out = p.send(Message::Answered(
        "install",
        ResultOf::Setup(Ended {
            code: Some(code),
            dashboard,
            taken,
            ..Ended::default()
        }),
    ));
    assert!(!p.work.installing());
    out
}
fn answer(k: Key, yes: bool) -> Message {
    Message::Answered(
        k,
        ResultOf::Dialog(
            if yes {
                Outcome::Accept
            } else {
                Outcome::Cancel
            },
            None,
        ),
    )
}
#[test]
fn save_asks_once_and_never_overwrites() {
    let mut p = Page::new();
    let open = || Message::Press("action.export");
    let path = || {
        Message::Answered(
            "export",
            ResultOf::Windows(Picked::File(r"Example Folder\diagnostics.json".into())),
        )
    };
    let effects = p.send(open());
    assert!(
        matches!(&effects[..],[Effect::Ask("export",Ask::Windows(Native::File{save_as:Some(s),folder:false,..}))]
        if s=="codex-auto-resume-diagnostics-20270115-080000.json")
    );
    assert!(p.send(open()).is_empty());
    assert!(
        p.send(Message::Answered(
            "export",
            ResultOf::Windows(Picked::Cancelled)
        ))
        .is_empty()
    );
    assert!(p.send(path()).is_empty());
    p.send(open());
    let existing = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    assert!(matches!(
        &p.send(Message::Answered(
            "export",
            ResultOf::Windows(Picked::File(existing))
        ))[..],
        [Effect::Ask("maintenance-notice", _)]
    ));
    p.send(open());
    assert!(
        matches!(&p.send(path())[..],[Effect::Call("export",call,Work::Action)]
        if call.command=="diagnostics" && call.mode==Mode::Normal && call.argument==r#"{"path":"Example Folder\\diagnostics.json"}"#)
    );
    assert!(p.send(path()).is_empty());
    assert!(matches!(
        &p.send(Message::Reply("export", golden("diagnostics")))[..],
        [Effect::Ask("maintenance-notice", _)]
    ));
}
#[test]
fn stop_and_repair_cancel_accept_reread_and_refuse_inside() {
    let mut p = Page::new();
    for (key, tag) in [("action.stop_watcher", "stop"), ("action.repair", "repair")] {
        let open = || Message::Press(key);
        let ask = p.send(open());
        assert!(matches!(&ask[..],[Effect::Ask(k,_)] if *k==tag));
        if tag == "stop" {
            crate::actions::questions::check(ask, "Stop watcher", "Cancel", true);
        }
        assert!(p.send(answer(tag, false)).is_empty());
        assert!(p.send(answer(tag, true)).is_empty());
        p.send(open());
        let effects = p.send(answer(tag, true));
        assert!(p.send(answer(tag, true)).is_empty());
        let done = if tag == "stop" {
            assert!(
                matches!(&effects[..],[Effect::Call("stop",call,Work::Action)] if call==&Call::read("stop-watcher"))
            );
            p.send(Message::Reply("stop", golden("stop-watcher")))
        } else {
            assert!(effects.is_empty() && p.work.busy());
            assert!(p.send(open()).is_empty());
            p.send(Message::Tick)
        };
        assert!(matches!(
            &done[..],
            [Effect::Ask("maintenance-notice", _), Effect::AfterChange]
        ));
        assert!(!p.work.busy())
    }
    assert!(matches!(
        &p.send(Message::Reply("stop", Err(crate::bridge::Error::Lost)))[..],
        [Effect::Ask("report", _), Effect::AfterChange]
    ));
    p.d.stuck = Some("Example".into());
    assert!(matches!(
        &p.send(Message::Press("action.repair"))[..],
        [Effect::Ask("maintenance-notice", _)]
    ));
    assert!(p.send(answer("repair", true)).is_empty());
    p.d.busy.managed = true;
    assert!(p.send(Message::Press("action.check_updates")).is_empty());
    assert!(!p.work.busy())
}
#[test]
fn hosted_repair_and_accepted_update_name_the_host_and_start_nothing() {
    for update in [true, false] {
        let mut p = Page::new();
        if update {
            p.send(Message::Press("action.check_updates"));
            p.send(Message::Tick);
            p.send(Message::Reply("live", golden("compatibility")));
            assert!(p.work.offer.is_some());
        }
        p.d.stuck = Some("ExampleApp_publisher".into());
        let mut out = p.send(if update {
            answer("update", true)
        } else {
            Message::Press("action.repair")
        });
        assert!(matches!(&out[..], [Effect::Ask("maintenance-notice", _)]));
        let body = crate::prompts::body(out.pop().unwrap());
        assert!(body.contains("ExampleApp") && !body.contains("_publisher"));
        assert!(!p.work.busy() && p.work.installing.is_none() && p.work.offer.is_none());
    }
}
#[test]
fn live_once_four_reads_then_offer_install_status_and_dashboard() {
    let mut p = Page::new();
    for _ in 0..2 {
        assert!(p.send(Message::Press("action.check_updates")).is_empty());
    }
    assert!(p.work.busy() && p.work.checking);
    assert!(
        matches!(&p.send(Message::Tick)[..],[Effect::Call("live",c,Work::Read)] if c.mode==Mode::Once && c.command=="compatibility" && c.argument==r#"{"live":true}"#)
    );
    assert!(p.work.checking);
    assert!(p.send(Message::Tick).is_empty());
    let live = || Message::Reply("live", golden("compatibility"));
    let list = p.send(live());
    assert!(!p.work.checking);
    assert!(matches!(
        &list[..],
        [Effect::Supplements, Effect::Ask("update", _)]
    ));
    let mut data = Data::new();
    assert_eq!(
        data.drain(),
        [(crate::data::Read::Strings, Call::read("strings"))]
    );
    data.diagnostics();
    let calls = data.drain();
    assert_eq!(calls.len(), 4);
    for ((_, call), k) in
        calls
            .into_iter()
            .zip(["plugin-copy", "state-access", "host-app", "compatibility"])
    {
        assert_eq!(call, Call::read(k));
    }
    assert!(p.send(live()).is_empty());
    let mut out = p.send(answer("update", true));
    let Some(Effect::Setup("install", setup)) = out.pop() else {
        panic!()
    };
    assert!(out.is_empty() && p.work.busy());
    // An update, from the version here to the one the check found, which asks once more with what is new.
    let flow = &setup.flow;
    assert!(!flow.another && !flow.relay);
    assert_eq!(flow.facts.version, "2");
    assert_eq!(
        flow.pages(),
        [
            car_installer::Page::Progress,
            car_installer::Page::Notes,
            car_installer::Page::Finish
        ]
    );
    assert!(p.send(answer("update", true)).is_empty());
    assert!(p.send(Message::Press("action.check_updates")).is_empty());
    let out = ended(&mut p, 0, "update: available 1 2", false, false);
    assert!(
        matches!(&out[..],[Effect::Call("installed",c,Work::Read)] if c==&Call::read("status"))
    );
    assert!(matches!(
        &p.send(Message::Reply("installed", golden("status")))[..],
        [Effect::Ask("maintenance-notice", _), Effect::AfterChange]
    ));
    assert!(!p.work.busy());
}
#[test]
fn prerelease_is_strict_and_never_displaces_a_stable_offer() {
    let mut p = Page::new();
    for version in ["v0.0.0-alpha", "v1.2.3-beta.2", "v999999.0.1-alpha.999"] {
        let u = Update::parse(
            0,
            &format!("prerelease: {version}\nupdate: current 1 1"),
            "",
        );
        assert_eq!(u.preview.as_deref(), Some(&version[1..]));
        let (tx, rx) = mpsc::channel();
        p.work.worker = Some(rx);
        tx.send(Event::Checked(u)).unwrap();
        assert!(matches!(
            &p.send(Message::Tick)[..],
            [Effect::Ask("preview", _)]
        ));
        assert!(p.send(answer("preview", false)).is_empty());
    }
    for bad in [
        "1.0.0-beta",
        "v01.2.3-alpha",
        "v1.2.3-beta.1",
        "v1.2.3-alpha.02",
        "v1.2.3-alpha.1000",
        "v1.2.3-alpha -Force",
        "v1.2.3-rc",
        "v1.2.3-beta.2.2",
    ] {
        assert!(
            Update::parse(
                0,
                &format!("prerelease: v1.0.0-beta\nprerelease: {bad}"),
                ""
            )
            .preview
            .is_none()
        )
    }
    let (tx, rx) = mpsc::channel();
    p.work.worker = Some(rx);
    tx.send(Event::Checked(Update::parse(
        10,
        "prerelease: v2.0.1-beta\nupdate: available 1 2",
        "",
    )))
    .unwrap();
    assert!(matches!(
        &p.send(Message::Tick)[..],
        [Effect::Ask("update", _)]
    ));
    assert!(matches!(
        &p.send(answer("update", false))[..],
        [Effect::Ask("maintenance-notice", _)]
    ));
}
#[test]
fn last_line_and_exit_code_agree_or_fail_closed() {
    for (code, line, expected) in [
        (0, "current", "current"),
        (10, "available", "available"),
        (11, "newer-local", "newer-local"),
        (12, "unavailable", "unavailable"),
        (16, "later", "later"),
        (0, "available", "installed"),
        (10, "current", "failed"),
        (0, "later", "failed"),
    ] {
        let result = Update::parse(code, &format!("update: later\nupdate: {line} 1 2"), "");
        assert_eq!(result.outcome, expected);
        assert_eq!(result.latest, "2");
    }
    for (tail, result) in [
        ("0", "handover"),
        ("00", "handover-unfinished"),
        ("-1", "handover-unfinished"),
        ("0 0", "failed"),
    ] {
        assert_eq!(
            Update::parse(17, &format!("update: handover 1 2 {tail}"), "").outcome,
            result
        )
    }
    let p = Page::new();
    let w = Words {
        locale: "en",
        data: &p.d,
    };
    for (limited, key) in [
        ("unread", "diag.github_try_later"),
        ("rate-limited unknown", "diag.github_rate_limited_unknown"),
        ("rate-limited 1800000060", "diag.github_rate_limited"),
    ] {
        let u = Update::parse(
            0,
            &format!("update: current 1 1\nreleases: {limited}\ncompatibility: refused bad_source"),
            "",
        );
        assert_eq!(u.compat.as_deref(), Some("refused bad_source"));
        assert!(u.words(&w).ends_with(&w.field(key, "time", "08:01")));
    }
    for bad in [
        "refreshed -1",
        "refused bad-code",
        "refreshed 2 3",
        "refused A",
        "unavailable 9",
    ] {
        let u = Update::parse(
            12,
            &format!("compatibility: {bad}\nreleases: rate-limited +123456789"),
            "",
        );
        assert!(u.compat.is_none() && u.releases.is_none())
    }
    assert_eq!(
        Repair::parse(2, "", "state: kept").key,
        "diag.repair_failed"
    );
    assert_eq!(answer::tail("a\r\n b\n state: kept\nc", "d"), "b\r\nc\r\nd");
    assert_eq!(answer::tail(&"a".repeat(401), "").len(), 400);
}
#[test]
fn each_ending_of_the_setup_window_has_its_card_and_its_next_step() {
    fn opens(page: Option<&str>) -> bool {
        assert_eq!(page, Some("diagnostics"));
        true
    }
    fn refuses(_: Option<&str>) -> bool {
        false
    }
    let fact = |p: &Page, key: &str| {
        let w = Words {
            locale: "en",
            data: &p.d,
        };
        assert_eq!(
            p.work.fact.as_deref(),
            Some(w.field(key, "version", "2").as_str())
        );
    };
    for (code, line, dashboard, taken, card, closes) in [
        // The setup program opened the new Dashboard, or this one does: this window, the old one's, closes.
        (17, "handover 1 2 0", false, false, "installed", true),
        (0, "available 1 2", true, false, "installed", true),
        // Put off, or a setup program that did not finish: the window said how, the release is still there.
        (16, "later 1 2", false, false, "available", false),
        (17, "handover 1 2 19", false, false, "available", false),
        (19, "available 1 2", false, false, "unavailable", false),
        // Another installation asked for the finished page: it is answered, and nothing is opened here.
        (0, "available 1 2", true, true, "installed", false),
    ] {
        let mut p = Page::new();
        p.d.page = "diagnostics".into();
        p.work.dashboard = Some(opens);
        offered(&mut p);
        fact(&p, "diag.update_installing");
        let out = ended(&mut p, code, &format!("update: {line}"), dashboard, taken);
        fact(&p, &format!("diag.update_{card}"));
        assert_eq!(matches!(&out[..], [Effect::Close]), closes, "{line}");
        assert!(closes || out.is_empty(), "{line}");
        assert!(!p.work.busy());
    }
    // Installed, and the new Dashboard did not open: said here, with whether the watcher changed hands.
    let mut p = Page::new();
    p.work.dashboard = Some(refuses);
    offered(&mut p);
    let out = ended(&mut p, 0, "update: available 1 2", true, false);
    assert!(matches!(
        &out[..],
        [Effect::Call("installed", _, Work::Read)]
    ));
    // The window gone before its run ended, and one that could not be shown.
    for (answer, said) in [
        (ResultOf::Setup(Ended::default()), None),
        (ResultOf::Unavailable, Some("installer.done.not_started")),
        (
            ResultOf::Unsaved("Tools".into()),
            Some("installer.done.unsaved"),
        ),
    ] {
        let mut p = Page::new();
        offered(&mut p);
        let out = p.send(Message::Answered("install", answer));
        let shown: Vec<_> = out.into_iter().map(crate::prompts::body).collect();
        let said = said.map(|key| crate::hero::word("en", key).replace("{page}", "Tools"));
        assert_eq!(shown, said.into_iter().collect::<Vec<_>>());
        assert!(!p.work.busy() && !p.work.installing());
    }
}
/// The worker the shell hands the window runs this installation's bootstrap; there is none beside this test.
#[test]
fn the_windows_worker_runs_the_bootstrap_and_ends_on_its_code() {
    let window = crate::bootstrap::tests::Window::answering(true);
    let mut p = Page::new();
    let setup = offered(&mut p);
    assert_eq!((setup.work)(&window), car_installer::NOT_STARTED);
    let result = p.work.installing.as_ref().unwrap().run.take().unwrap();
    assert_eq!(result.outcome, "incomplete");
    assert!(window.heard().is_empty());
}
#[test]
fn hunt_a_different_download_needs_its_own_offer() {
    let mut p = Page::new();
    offered(&mut p);
    let out = ended(&mut p, 16, "update: later 1 3", false, false);
    assert!(matches!(&out[..], [Effect::Ask("update", _)]));
    assert_eq!(p.work.offer.as_ref().unwrap().latest, "3");
}

#[test]
fn repair_is_the_installed_cores_own_setup() {
    let root = Path::new(r"D:\Example Folder");
    let repair = worker::setup(root, &crate::start::core(root));
    assert_eq!(&repair.argv()[1..], ["setup", "--keep-state"]);
    let home = |(key, _): &&(std::ffi::OsString, std::ffi::OsString)| {
        key.eq_ignore_ascii_case(car_installer::start::HOME)
    };
    let set: Vec<_> = repair.env().unwrap().iter().filter(home).collect();
    assert!(matches!(&set[..], [(_, value)] if value == root));
}

#[test]
fn handover_exit_codes_and_watcher_identity_are_independent_of_the_version() {
    let d = Data::new();
    let w = Words {
        locale: "en",
        data: &d,
    };
    for (word, code) in [
        ("00", 1),
        ("14", 14),
        ("42", 42),
        ("-2", 1),
        ("-2147483648", 1),
        ("9999999999", 1),
    ] {
        let answer = Update::parse(17, &format!("update: handover 1 2 {word}"), "");
        assert_eq!(answer.code, code);
        assert_eq!(answer.ending(), code);
    }
    let watcher = |pid: i32, started: i32| {
        json::from_str(&format!(
            r#"{{"watcher":{{"pid":{pid},"started_at":{started}}}}}"#
        ))
        .unwrap()
        .into_object()
        .unwrap()
    };
    let job = Installing {
        before: identity(&watcher(1, 2)),
        version: "2".into(),
        run: crate::page::LastRun::new(),
    };
    for (m, expected) in [
        (watcher(1, 2), "same"),
        (watcher(1, 3), "restarted"),
        (watcher(2, 2), "restarted"),
        (Map::new(), "unknown"),
    ] {
        for key in ["result", "status"] {
            let mut reply = Map::new();
            reply.insert(key.into(), Value::Object(m.clone()));
            assert_eq!(
                job.handover(&Ok(Reply::Ok(reply))),
                format!("diag.update_watcher_{expected}")
            );
        }
    }
    let mut r = Repair::parse(0, "", "");
    r.no_entry = true;
    assert_eq!(
        r.words(&w),
        format!(
            "{}\r\n\r\n{}",
            w.s("diag.repair_done"),
            w.s("diag.repair_no_entry")
        )
    );
}
#[test]
fn maintenance_dialog_audit_questions_and_notices() {
    let d = Data::new();
    let mut planted = false;
    matrix(|l, skin, setter| {
        let w = Words {
            locale: l.locale,
            data: &d,
        };
        for (tag, key) in [
            ("stop", "confirm.stop_watcher"),
            ("repair", "confirm.repair"),
            ("update", "confirm.update"),
            ("preview", "confirm.prerelease"),
            ("notice", "diag.repair_no_entry"),
        ] {
            let body = w
                .field(key, "version", "123456.123456.123456-beta.999")
                .replace("{latest}", "1.2.3")
                .replace("{current}", "1.2.2");
            assert!(!body.is_empty(), "{} {key}", l.locale);
            let e = if tag == "notice" {
                prompts::say(w.locale, tag, body, None)
            } else {
                question(&w, tag, body)
            };
            let Effect::Ask(_, Ask::Dialog(factory)) = e else {
                panic!()
            };
            let mut dialog = factory(setter, l.measure, l.room, skin).unwrap();
            let mut checks = Checks::new(l.room.scale, l.room.flow);
            checks.dialog(&dialog, setter, l.measure.text);
            assert!(
                checks.lines.is_empty(),
                "{} {:?} {tag} {:?}",
                l.locale,
                l.room,
                checks.lines
            );
            if matches!(tag, "stop" | "preview") {
                assert_eq!(dialog.focus, dialog.cancel)
            }
            if !planted {
                dialog.maximise = Some(dialog.close);
                checks.dialog(&dialog, setter, l.measure.text);
                assert!(checks.lines.iter().any(|s| s.contains("maximise")));
                planted = true;
            }
        }
    });
    assert!(planted)
}

#[test]
fn card_boundary_a_check_reads_the_card_back_where_its_data_can_be_fetched() {
    let fetches = if matches!(car_brand::product_text!(local_card, ""), "yes") {
        matches!(car_brand::product_text!(card_refresh, ""), "yes")
    } else {
        !car_brand::names::lacks("compatibility")
    };
    let mut p = Page::new();
    p.send(Message::Press("action.check_updates"));
    let out = p.send(Message::Tick);
    assert_eq!(matches!(out[..], [Effect::Call("live", ..)]), fetches);
    assert_eq!(p.work.checking, fetches);
}

#[test]
fn mend_check_keeps_global_busy_through_live_read() {
    let mut p = Page::new();
    p.send(Message::Press("action.check_updates"));
    p.send(Message::Tick);
    assert!(p.work.working());
    p.send(Message::Reply("live", golden("compatibility")));
    assert!(!p.work.working());
}

#[test]
fn only_the_last_well_formed_compatibility_line_is_shown() {
    for (printed, expected) in [
        ("compatibility: refreshed 12", Some("refreshed 12")),
        (
            "compatibility: refused from_the_future",
            Some("refused from_the_future"),
        ),
        ("compatibility: unavailable", Some("unavailable")),
        (
            "compatibility: unavailable\ncompatibility: refreshed 3",
            Some("refreshed 3"),
        ),
        ("   compatibility: refreshed 5", Some("refreshed 5")),
        ("", None),
        ("compatibility: refreshed", None),
        ("compatibility: refreshed one", None),
        ("compatibility: refused !", None),
        ("compatibility: something", None),
        ("compatibility: refreshed 1 2", None),
    ] {
        assert_eq!(
            Update::parse(0, printed, "").compat.as_deref(),
            expected,
            "{printed}"
        );
    }
}

#[test]
fn worker_start_failure_on_update_card() {
    let mut p = Page::new();
    drop(offered(&mut p));
    let ended = Ended {
        code: Some(car_installer::NOT_STARTED),
        ..Default::default()
    };
    let out = p.send(Message::Answered("install", ResultOf::Setup(ended)));
    assert_eq!(
        p.work.fact,
        Some(crate::hero::word("en", "installer.done.not_started"))
    );
    assert!(!p.work.busy() && out.is_empty());
}

#[test]
fn card_boundary_last_update_result_wins() {
    let mut p = Page::new();
    let _setup = offered(&mut p);
    let run = &p.work.installing.as_ref().unwrap().run;
    run.complete(Update::parse(1, "", "held"));
    run.complete(Update::parse(0, "update: available 1 2", ""));
    let out = p.send(Message::Answered(
        "install",
        ResultOf::Setup(Ended {
            code: Some(0),
            ..Ended::default()
        }),
    ));
    assert!(matches!(
        &out[..],
        [Effect::Call("installed", _, Work::Read)]
    ));
}
