#[path = "consent_tests.rs"]
mod consent;
#[path = "endings.rs"]
mod endings;
use super::*;
use crate::bootstrap::tests::Window;
use crate::tools::{
    table::{audit_list, place},
    tests::{Harness, build, checks, golden, matrix},
};
use car_ui::{access::Act, dialog::Outcome as Action, list::providers::Part};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::mpsc::{Sender, channel},
};
// WindowAudit.AuditedVersions
const LISTED: &str = "version: 0.6.13 standard offered newer,release,kept,latest
version: 0.6.13 advanced offered newer,release,kept,latest,edition
version: 0.6.12-beta.2 standard refused not-offered
version: 0.6.12-beta standard installed -
version: 0.6.12-beta advanced offered same,prerelease,kept,edition
version: 0.6.11-beta.2 standard refused older-prerelease
version: 0.6.11 standard offered older,release,kept
version: 0.6.11-alpha advanced offered older,prerelease,convert3,edition,advanced-off
version: 0.6.10 standard offered older,release,convert3
version: 0.6.6-alpha standard refused no-archive
version: 0.6.5 standard refused no-checksum
version: 0.6.4 standard refused managed-policy
version: 0.6.2 advanced refused edition-first
versions: listed 0.6.12-beta standard 0.6.13 v0.6.2 v0.6.11-alpha";
const CHANGE: &str = "version: 0.6.22-beta standard offered older,prerelease,convert3,edition
versions: listed 0.6.24 advanced - v0.6.2 v0.6.11-alpha";
type Requests = Vec<(Request, Sender<Output>)>;
#[derive(Clone, Default)]
struct Fake {
    listed: Rc<RefCell<Requests>>,
    picked: Rc<RefCell<Vec<Request>>>,
    /// What the next pick's bootstrap comes to.
    run: Rc<RefCell<Option<Output>>>,
    /// The pages the new Dashboard was asked for on, and whether it opens. None: it is not there.
    opened: Rc<RefCell<Vec<String>>>,
    opens: Option<bool>,
}
impl Runner for Fake {
    fn root(&self) -> std::path::PathBuf {
        r"D:\Example Folder".into()
    }
    fn accounts(&self) -> bool {
        true
    }
    fn listing(&self) -> Receiver<Output> {
        let (tx, rx) = channel();
        self.listed.borrow_mut().push((Request::listing(), tx));
        rx
    }
    fn install(&self, request: Request) -> runner::Install {
        self.picked.borrow_mut().push(request);
        let output = std::sync::Mutex::new(self.run.take());
        Box::new(move |window| {
            window.line("Downloading v0.6.22-beta");
            output.lock().unwrap().take().unwrap_or_default()
        })
    }
    fn has_dashboard(&self) -> bool {
        self.opens.is_some()
    }
    fn open_dashboard(&self, page: Option<&str>) -> bool {
        let page = page.unwrap_or_default().to_owned();
        self.opened.borrow_mut().push(page);
        self.opens == Some(true)
    }
}
impl Fake {
    fn new_picker(&self, locale: &str) -> Versions {
        Versions::new(locale, Box::new(self.clone()))
    }
    fn end(&self, code: i32, text: &str) {
        let (_, tx) = self.listed.borrow_mut().pop().unwrap();
        tx.send(done(End::Done(code), text)).unwrap();
        self.listed.borrow_mut().push((Request::listing(), tx));
    }
    fn prepared(&self, h: &mut Harness) -> Versions {
        self.prepared_for(h, CHANGE)
    }
    fn prepared_for(&self, h: &mut Harness, listing: &str) -> Versions {
        let mut p = self.new_picker("en");
        let mut d = build(&mut p);
        h.step(&mut p, &mut d, 0, None, None);
        self.end(0, listing);
        h.step(&mut p, &mut d, 10, None, None);
        choose(h, &mut p, &mut d, 0);
        p.finish(ResultOf::Dialog(Action::Accept, None), &h.data, &mut h.out);
        assert_eq!(p.phase, Phase::Confirm);
        p
    }
}
fn done(end: End, text: &str) -> Output {
    Output {
        end,
        printed: text.into(),
        errors: String::new(),
    }
}
/// The confirmed pick as the shell runs it: the window's worker, then the window closed on its code.
fn installed(p: &mut Versions, h: &mut Harness, dashboard: bool) -> i32 {
    let setup = p.setup().unwrap();
    assert!(p.setup().is_none() && p.installation() == crate::page::Installation::Running);
    let code = (setup.work)(&Window::answering(true));
    let ended = Ended {
        code: Some(code),
        dashboard,
        ..Ended::default()
    };
    p.finish(ResultOf::Setup(ended), &h.data, &mut h.out);
    assert!(p.installation() == crate::page::Installation::Idle);
    code
}
/// A pick whose run has handed over, the window still to close.
pub(crate) fn handed(h: &mut Harness) -> Versions {
    let fake = Fake::default();
    let mut p = fake.prepared(h);
    p.finish(ResultOf::Dialog(Action::Accept, None), &h.data, &mut h.out);
    *fake.run.borrow_mut() = Some(done(
        End::Done(17),
        "pick: offered older\npick: handover 0.6.22-beta standard 0",
    ));
    (p.setup().unwrap().work)(&Window::answering(true));
    p
}
fn choose(h: &mut Harness, p: &mut Versions, d: &mut Dialog, i: usize) {
    let id = p.picker.as_ref().unwrap().table.id;
    let at = place(d, id, &h.input.clock);
    d.tree.change::<List>(id, |l| {
        l.perform(at, Some(&Part::Row(i.to_string())), Act::Choose);
        Some(Change::Look)
    });
    h.step(p, d, 50, None, None);
    assert_eq!(p.chosen, Some(i));
}
#[test]
fn picker_and_confirmation() {
    matrix(|locale, setter, room, skin| {
        let mut h = Harness::default();
        let fake = Fake::default();
        let mut picker = fake.new_picker(locale);
        let m = crate::page::measure(setter, room);
        let mut d = picker.build(setter, m, room, skin).unwrap();
        assert!(d.caption().maximise.is_some_and(|b| b.on));
        assert!(fake.listed.borrow().is_empty());
        let mut issues = checks(&d, setter, skin);
        h.step(&mut picker, &mut d, 0, None, None);
        let waits = |p: &Versions, d: &Dialog| {
            let list = p.picker.as_ref().unwrap().table.get(d);
            (list.wait.waiting(), list.rows().len())
        };
        assert_eq!(waits(&picker, &d), (true, 0), "bars while GitHub is asked");
        fake.end(0, LISTED);
        h.step(&mut picker, &mut d, 1, None, None);
        assert_eq!(waits(&picker, &d), (false, 13));
        issues.extend(checks(&d, setter, skin));
        let table = &picker.picker.as_ref().unwrap().table;
        issues.extend(audit_list(&d, table, &h.input.clock));
        assert_eq!(table.get(&d).rows().len(), 13);
        assert!(picker.chosen.is_none());
        choose(&mut h, &mut picker, &mut d, 7);
        issues.extend(checks(&d, setter, skin));
        picker.finish(ResultOf::Dialog(Action::Accept, None), &h.data, &mut h.out);
        picker.observe = true;
        let d = picker.build(setter, m, room, skin).unwrap();
        assert_eq!(d.focus, d.cancel);
        issues.extend(checks(&d, setter, skin));
        issues
    });
}
#[test]
fn an_early_close_drops_only_its_listing_and_refusals_never_proceed() {
    let fake = Fake::default();
    let mut h = Harness::default();
    let mut p = fake.new_picker("en");
    let mut d = build(&mut p);
    assert!(d.default.is_none() && !d.stops().contains(&d.accept.unwrap()));
    h.step(&mut p, &mut d, 0, None, None);
    h.step(&mut p, &mut d, 35, None, None);
    assert_eq!(fake.listed.borrow().len(), 1);
    assert_eq!(fake.listed.borrow()[0].0.flags, ["-Versions"]);
    p.finish(ResultOf::Dialog(Action::Cancel, None), &h.data, &mut h.out);
    assert!(!p.reopen());
    let mut p = fake.new_picker("en");
    let mut d = build(&mut p);
    h.step(&mut p, &mut d, 0, None, None);
    assert!(fake.listed.borrow()[0].1.send(Output::default()).is_err());
    fake.end(0, LISTED);
    h.step(&mut p, &mut d, 10, None, None);
    for index in [2, 3, 5, 9, 10, 11, 12] {
        choose(&mut h, &mut p, &mut d, index);
        assert!(!d.stops().contains(&d.accept.unwrap()));
    }
    p.finish(ResultOf::Dialog(Action::Accept, None), &h.data, &mut h.out);
    assert!(!p.reopen() && h.out.is_empty());
    assert_eq!(fake.listed.borrow().len(), 2);
    assert!(fake.picked.borrow().is_empty() && p.setup().is_none())
}
#[test]
fn only_after_yes_a_single_pick_in_the_setup_window() {
    let fake = Fake::default();
    let mut h = Harness::default();
    h.data.page = "diagnostics".into();
    let mut p = fake.prepared(&mut h);
    let d = build(&mut p);
    assert_eq!(d.checked(), Some(false));
    assert_eq!(d.focus, d.cancel);
    assert!(p.setup().is_none());
    p.finish(
        ResultOf::Dialog(Action::Accept, Some(true)),
        &h.data,
        &mut h.out,
    );
    *fake.run.borrow_mut() = Some(done(
        End::Done(0),
        "pick: offered older,prerelease,convert3,edition\npick: state converted 8 2 1 3 1\npick: installed 0.6.22-beta standard",
    ));
    let setup = p.setup().unwrap();
    assert!(p.reopen() && p.setup().is_none());
    let request = &fake.picked.borrow()[0];
    assert_eq!(
        request.flags,
        [
            "-Pick",
            "0.6.22-beta",
            "-Edition",
            "Standard",
            "-Force",
            "-DeleteSavedAccounts"
        ]
    );
    assert_eq!(request.page.as_deref(), Some("diagnostics"));
    // An install of another version, never an update: it opens on its progress and asks nothing more.
    let flow = &setup.flow;
    assert!(flow.another && !flow.relay);
    assert_eq!(
        flow.pages(),
        [car_installer::Page::Progress, car_installer::Page::Finish]
    );
    assert_eq!(flow.facts.version, "0.6.22-beta");
    assert_eq!(flow.facts.edition, car_installer::Edition::Standard);
    assert_eq!(flow.heading(), "installer.progress.another");
    let window = Window::answering(true);
    assert_eq!((setup.work)(&window), 0);
    assert_eq!(window.heard(), ["Downloading v0.6.22-beta"]);
    assert!(p.after().is_none());
    let ended = Ended {
        code: Some(0),
        dashboard: true,
        ..Ended::default()
    };
    p.finish(ResultOf::Setup(ended), &h.data, &mut h.out);
    let a = p.after().unwrap();
    assert_eq!(a.converted, Some([8, 2, 1, 3, 1]));
    assert!(!p.reopen() && p.after().is_none() && h.out.is_empty());
    assert_eq!(fake.picked.borrow().len(), 1);
}

#[test]
fn not_now_managed_and_inside_never_start_a_pick() {
    let fake = Fake::default();
    let mut h = Harness::default();
    let mut p = fake.prepared(&mut h);
    p.finish(
        ResultOf::Dialog(Action::Cancel, Some(true)),
        &h.data,
        &mut h.out,
    );
    assert!(!p.reopen() && h.out.is_empty());
    assert_eq!(fake.listed.borrow().len(), 1);
    h.data.busy.managed = true;
    assert!(open("en", &h.data, &mut h.out).is_none() && h.out.is_empty());
    h.data.busy.managed = false;
    h.data.stuck = Some("ExampleApp_publisher".into());
    assert!(open("en", &h.data, &mut h.out).is_none());
    assert!(matches!(h.out.last(), Some(Effect::Ask("report", _))));
    assert!(prompts::body(h.out.pop().unwrap()).contains("ExampleApp"));
    assert!(h.out.is_empty() && fake.picked.borrow().is_empty());
}

#[test]
fn no_partial_catalog_or_arguments_from_unrecognised_words() {
    use parse::*;
    assert_eq!(
        listing("versions: unavailable", 12).unwrap_err(),
        Failure::Unavailable
    );
    assert!(listing("versions: unavailable", 0).is_err());
    assert!(listing(LISTED, 12).is_err());
    for bad in [
        "",
        "01.2.3",
        "1.2.3-alpha.1",
        "1.2.3-rc",
        "1.2.3-beta.03",
        "1.2.3.4",
        "1.2.3\n",
        "1234567.0.1",
        "1.2.3-beta.1000",
        "1.2.3 -Force",
    ] {
        assert!(version(bad).is_none(), "{bad}");
    }
    for (good, bad) in [
        ("newer,release,kept,latest", "newer,release,kept,release"),
        ("advanced-off", "other"),
        ("installed -", "installed new"),
        ("refused no-checksum", "refused later"),
        ("newer,release", "newer,prerelease"),
        ("newer,release", "same,release"),
        ("v0.6.2", "0.6.2"),
        ("convert3,edition", "convert3"),
        ("older,release", "younger,release"),
        ("no-archive", "no-package"),
    ] {
        assert!(listing(&LISTED.replacen(good, bad, 1), 0).is_err(), "{bad}");
    }
    let first = LISTED.lines().next().unwrap();
    for s in [
        format!("{first}\n{LISTED}"),
        format!("{LISTED}\n{first}"),
        format!("{LISTED}\nversions: unavailable"),
    ] {
        assert!(listing(&s, 0).is_err());
    }
    let catalog = listing(LISTED, 0).unwrap();
    let rows = &catalog.rows;
    assert!(rows[2].flags(false).is_none() && rows[3].flags(true).is_none());
    assert_eq!(
        rows[0].flags(true).unwrap(),
        ["-Pick", "0.6.13", "-Edition", "Standard"]
    );
    assert_eq!(
        rows[1].flags(true).unwrap(),
        ["-Pick", "0.6.13", "-Edition", "Advanced", "-Force"]
    );
    assert!(rows[6].way_back(&catalog.installed));
    assert!(!rows[8].way_back(&catalog.installed));
    let mut older = rows[6].clone();
    older.package.version = "0.6.11-beta".into();
    assert!(!older.way_back(&catalog.installed));
    older.package.version = "0.6.11-beta.2".into();
    assert!(older.way_back(&catalog.installed));
    for (target, ok) in [
        ("0.6.22-alpha.3", false),
        ("0.6.22-beta", true),
        ("0.6.22", true),
    ] {
        let r = &listing(
            &CHANGE.replace("0.6.22-beta", target).replace(
                "prerelease",
                if target.contains('-') {
                    "prerelease"
                } else {
                    "release"
                },
            ),
            0,
        )
        .unwrap()
        .rows[0];
        assert_eq!(r.deletion(true), ok);
        assert!(!r.deletion(false));
        assert!(
            !r.flags(false)
                .unwrap()
                .contains(&"-DeleteSavedAccounts".to_string())
        );
    }
}
#[test]
fn one_matching_terminal_answer_or_failure() {
    use parse::{Outcome::*, listing, pick};
    let package = &listing(LISTED, 0).unwrap().rows[0].package;
    let offered = "pick: offered newer,release,kept";
    let installed = "pick: installed 0.6.13 standard";
    let good = format!("{offered}\n{installed}");
    assert_eq!(pick(&good, 0, package).outcome, Installed);
    for bad in [
        installed.into(),
        format!("{good}\n{installed}"),
        format!("{offered}\n{good}"),
        good.replace("standard", "advanced"),
        good.replace("0.6.13", "0.6.14"),
        good.replace("kept", "unknown"),
        format!("{good}\npick: state converted 1 0 0 0 1"),
        format!("{offered}\npick: state converted 1 0 0 0 2\n{installed}"),
    ] {
        let result = pick(&bad, 0, package);
        assert_eq!(result.outcome, Failed);
        assert_eq!(result.code, 1);
    }
    assert_eq!(pick(&good, 15, package).outcome, Failed);
    for (code, outcome) in [
        ("0", Handover),
        ("42", Unfinished(42)),
        ("-4", Unfinished(1)),
        ("?", Unfinished(1)),
    ] {
        let message = format!("{offered}\npick: handover 0.6.13 standard {code}");
        assert_eq!(pick(&message, 17, package).outcome, outcome);
        assert_eq!(pick(&message, 0, package).outcome, Failed);
        assert_eq!(
            pick(&message.replace("standard", "advanced"), 17, package).outcome,
            Failed
        );
    }
    assert_eq!(
        pick("pick: refused watcher-running", 15, package).outcome,
        Refused("watcher-running".into())
    );
    assert_eq!(pick("pick: unavailable", 12, package).outcome, Unavailable);
}
#[test]
fn conversion_github_and_watcher_words() {
    let data = Data::default();
    let w = Words {
        locale: "en",
        data: &data,
    };
    assert!(
        words::unavailable(&w, "releases: rate-limited unknown", true)
            .ends_with(&w.s("diag.github_rate_limited_unknown"))
    );
    assert!(
        words::unavailable(&w, "releases: unread", false).ends_with(&w.s("diag.github_try_later"))
    );
    let c = words::conversion(&w, [10, 3, 0, 2, 1], true);
    assert_eq!(c.lines().count(), 4);
    assert!(c.contains(&w.field("pick.converted.made_final", "n", 3)));
    assert_eq!(words::tail("a\nb\nstate: secret\nc\nd\n"), "b\r\nc\r\nd");
    let (_, mut a) = golden("status", 0);
    let car_surface::wire::Reply::Ok(map) = a.as_mut().unwrap() else {
        panic!()
    };
    let status = car_machine::json::from_str(r#"{"watcher":{"pid":5,"started_at":123}}"#).unwrap();
    map.insert("status".into(), status);
    for (before, k) in [
        (None, "pick.watcher_restarted"),
        (Some(("5".into(), "123".into())), "pick.watcher_same"),
    ] {
        let after = After {
            before,
            version: "0.6.13".into(),
            converted: None,
        };
        assert!(
            after
                .said(&w, &a)
                .contains(&w.field(k, "version", "0.6.13"))
        );
    }
}

#[test]
fn conversion_precedes_the_new_dashboard_and_only_a_success_closes_the_old_one() {
    const DONE: &str = "pick: offered older,prerelease,convert3,edition\npick: state converted 1 0 0 0 1\npick: installed 0.6.22-beta standard";
    for opened in [false, true] {
        let mut h = Harness::default();
        h.data.page = "diagnostics".into();
        let fake = Fake {
            opens: Some(opened),
            ..Fake::default()
        };
        let mut p = fake.prepared(&mut h);
        p.finish(ResultOf::Dialog(Action::Accept, None), &h.data, &mut h.out);
        *fake.run.borrow_mut() = Some(done(End::Done(0), DONE));
        assert_eq!(installed(&mut p, &mut h, true), 0);
        assert_eq!(p.phase, Phase::Converted);
        assert!(p.reopen() && p.setup().is_none());
        assert!(fake.opened.borrow().is_empty() && !take_close());
        let _notice = build(&mut p);
        p.finish(ResultOf::Dialog(Action::Cancel, None), &h.data, &mut h.out);
        assert_eq!(fake.opened.borrow().as_slice(), ["diagnostics"]);
        assert_eq!(take_close(), opened);
        assert!(!take_close());
        assert_eq!(p.after().is_some(), !opened);
    }
    // The installer opened it already, or a person closed the page for another update: nothing is opened here.
    for taken in [false, true] {
        let mut h = Harness::default();
        let fake = Fake {
            opens: Some(true),
            ..Fake::default()
        };
        let mut p = fake.prepared(&mut h);
        p.finish(ResultOf::Dialog(Action::Accept, None), &h.data, &mut h.out);
        *fake.run.borrow_mut() = Some(done(End::Done(0), DONE));
        (p.setup().unwrap().work)(&Window::answering(true));
        let ended = Ended {
            code: Some(0),
            dashboard: taken,
            taken,
            ..Ended::default()
        };
        p.finish(ResultOf::Setup(ended), &h.data, &mut h.out);
        assert!(!p.reopen() && h.out.is_empty() && !take_close());
        assert!(fake.opened.borrow().is_empty());
        assert_eq!(p.after().is_some(), !taken);
    }
}

#[test]
fn handover_failure_timeout_and_shutdown_each_have_one_ending() {
    for (end, line, code, close, notice) in [
        (
            End::Done(17),
            "pick: offered older\npick: handover 0.6.22-beta standard 0",
            car_installer::HANDED_OVER,
            true,
            false,
        ),
        (
            End::Done(17),
            "pick: offered older\npick: handover 0.6.22-beta standard 42",
            42,
            false,
            false,
        ),
        (End::Done(15), "pick: refused busy", 15, false, true),
        (End::Done(0), "pick: refused busy", 1, false, true),
        (End::Incomplete, "", car_installer::NOT_STARTED, false, true),
        (End::Running, "", car_installer::STILL_RUNNING, false, true),
        (End::Failed, "", car_installer::NOT_STARTED, false, true),
    ] {
        let mut h = Harness::default();
        let fake = Fake::default();
        let mut p = fake.prepared(&mut h);
        p.finish(ResultOf::Dialog(Action::Accept, None), &h.data, &mut h.out);
        *fake.run.borrow_mut() = Some(done(end, line));
        assert_eq!(installed(&mut p, &mut h, false), code);
        if !close {
            assert!(matches!(h.out.pop(), Some(Effect::AfterChange)));
            assert_eq!(
                matches!(h.out.pop(), Some(Effect::Ask("report", _))),
                notice
            );
        }
        assert!(h.out.is_empty() && !p.reopen());
        assert_eq!(take_close(), close);
    }
}

// tests/test_gui_versions.py: WindowTests.
#[test]
fn a_refused_row_stays_in_the_list_quietly_and_each_chip_has_its_tone() {
    use car_ui::theme::Token;
    let fake = Fake::default();
    let mut h = Harness::default();
    let mut p = fake.new_picker("en");
    let mut d = build(&mut p);
    h.step(&mut p, &mut d, 0, None, None);
    fake.end(0, LISTED);
    h.step(&mut p, &mut d, 10, None, None);
    let rows = p.picker.as_ref().unwrap().table.get(&d).rows();
    let lines: Vec<_> = LISTED.lines().collect();
    for (row, line) in rows.iter().zip(&lines) {
        let refused = line.contains(" refused ");
        let tone = if line.contains(" installed ") {
            Token::Accent
        } else if refused {
            Token::Paused
        } else if line.contains("prerelease") {
            Token::Warning
        } else {
            Token::Success
        };
        assert_eq!((row.quiet, row.chip), (refused, Some(tone)), "{line}");
    }
    assert_eq!(rows.len(), 13);
}

#[test]
fn the_list_never_scrolls_sideways_however_narrow_windows_makes_the_dialog() {
    use car_platform::ui::{Drawing, frame::Bounds, text::Reading};
    use car_ui::list::providers::Providers;
    let fake = Fake::default();
    let mut h = Harness::default();
    let mut p = fake.new_picker("en");
    let mut d = build(&mut p);
    h.step(&mut p, &mut d, 0, None, None);
    fake.end(0, LISTED);
    h.step(&mut p, &mut d, 10, None, None);
    let id = p.picker.as_ref().unwrap().table.id;
    let heads = |d: &mut Dialog, width: f32| {
        // As Windows leaves a dialog on a screen too small for it: the list has what is left.
        d.tree
            .set_style(id, Style::default().least(width, 0.).widest(width));
        let measuring = Drawing::new().unwrap();
        let setter = Typesetter::new(&measuring, "en", Reading::LeftToRight);
        d.tree
            .arrange(d.room, crate::page::measure(&setter, d.room));
        let list = d.tree.pixels(id);
        let mut providers = Providers::default();
        let (nodes, _) = providers.read(&d.tree, &h.input.clock, "", None, d.room.flow);
        let mut heads = vec![];
        for n in &nodes {
            if let Some((_, Part::Heading(_))) = providers.target(n.key) {
                heads.push(n.at)
            }
        }
        assert_eq!(heads.len(), 4);
        assert!(
            heads[0].x == list.x && heads[3].right() <= list.right(),
            "{width}"
        );
        heads.iter().map(|h| h.w).collect::<Vec<_>>()
    };
    let wide = heads(&mut d, 700.);
    assert!(wide.iter().all(|w| *w >= 48));
    // Narrower than four columns at their least: what it means gives way first, and then all of them.
    let tight = heads(&mut d, 182.);
    assert!(
        tight[..3] == [tight[0]; 3] && tight[0] > tight[3] && tight[3] >= 24,
        "{tight:?}"
    );
    let least = heads(&mut d, 100.);
    assert!(least.iter().all(|w| *w > 0 && *w < 48), "{least:?}");
}

/// test_gui_v0626_window_fixes: the pointer waits while the versions are asked for and is an arrow again with the answer,
/// whatever that is; between the two nothing touches it.
#[test]
fn the_pointer_waits_for_the_list_and_no_longer() {
    use car_platform::ui::window::Cursor;
    for (code, printed) in [(0, LISTED), (12, "versions: unavailable"), (1, "")] {
        let fake = Fake::default();
        let mut h = Harness::default();
        let mut p = fake.new_picker("en");
        let mut d = build(&mut p);
        h.step(&mut p, &mut d, 0, None, None);
        assert_eq!(h.cursor, Some(Cursor::Wait));
        h.step(&mut p, &mut d, 5, None, None);
        assert_eq!(h.cursor, None);
        fake.end(code, printed);
        h.step(&mut p, &mut d, 10, None, None);
        assert_eq!(h.cursor, Some(Cursor::Arrow), "{code}");
    }
}

#[test]
fn the_pick_explains_saved_accounts_even_before_the_box_was_available() {
    use car_ui::{
        chrome::Spoken,
        controls::check::Check,
        edit::{Editor, TextField},
        tree::{Label, Widget},
    };
    for (version, offered) in [("0.6.22-beta", true), ("0.6.22-alpha.3", false)] {
        let mut h = Harness::default();
        let mut p = Fake::default().prepared_for(&mut h, &CHANGE.replace("0.6.22-beta", version));
        let d = build(&mut p);
        let w = Words {
            locale: "en",
            data: &h.data,
        };
        let body = match d.tree.get::<Label>(d.body) {
            Some(l) => l.name(),
            None => d.tree.get::<Editor>(d.body).unwrap().value(),
        };
        assert_eq!(
            body.contains(&w.s("installer.options.saved_accounts")),
            car_brand::names::IS_CODEX,
            "{body}"
        );
        assert_eq!(d.checked(), offered.then_some(false));
        if let Some(id) = d.choice {
            assert_eq!(
                d.tree.get::<Spoken<Check>>(id).unwrap().name(),
                w.s("installer.options.delete_saved_accounts")
            );
        }
    }
}

#[test]
fn card_boundary_same_pick_can_supply_a_fresh_result() {
    let fake = Fake::default();
    let mut h = Harness::default();
    let mut p = fake.prepared(&mut h);
    p.finish(
        ResultOf::Dialog(Action::Accept, Some(false)),
        &h.data,
        &mut h.out,
    );
    *fake.run.borrow_mut() = Some(done(End::Done(1), "held"));
    let setup = p.setup().unwrap();
    let window = Window::answering(true);
    (setup.work)(&window);
    (setup.work)(&window);
    assert_eq!(window.heard().len(), 2);
    assert_eq!(fake.picked.borrow().len(), 1);
    let result = p.run.take().unwrap();
    assert!(result.take().unwrap().1.printed.is_empty());
    assert!(result.take().is_none());
}
