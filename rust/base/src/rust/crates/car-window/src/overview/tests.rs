use super::*;
use crate::{
    bridge::{Answer, Error, Mode},
    data::Read,
    display::{Words, usage_left},
    header::{Layout, Shell},
    hero::{Hero, word},
    page::{Book, Label, measure},
    pages::STANDARD,
    plug::NoPlug,
};
use car_machine::json;
use car_platform::ui::{
    Colour, Drawing, Pixels,
    frame::Bounds,
    text::{Reading, Typesetter},
};
use car_ui::{
    audit::{CardRow, Checks},
    clock::{Clock, Motion},
    layout::{Flow, Measuring, Side},
    light::State,
    paint::Skin,
    theme::{Appearance, Design, SystemColours, Theme},
    tree::Room,
};
use car_words::l10n;
#[path = "countdown.rs"]
mod countdown;
mod hunt;
#[path = "tests/product.rs"]
mod product;
#[path = "states.rs"]
mod states;
fn reply(s: &str) -> Answer {
    Ok(Reply::read(json::from_str(s).unwrap()).unwrap())
}
const FULL: &str = r#"{"ok":true,"status":{"version":"0.6.29","enabled":true,"watcher_running":true,"pending":3,
 "watcher":{"engine_state":"unknown","last_tick_at":1799999994,"awake_since":1799999900,"usage":{"read_at":1799999993,"windows":[{"window_minutes":300,"used_percent":99.9,"reset_at":1800000400},{"window_minutes":10080,"used_percent":100}]}}},
 "pending":[{"code":"scheduled","eligible_at":1800003662},{"code":"waiting_usage","eligible_at":1800003661},{"code":"turn_running"}],
 "week":{"interruptions_detected":8,"continuations_submitted":6,"outcomes":{"recovered":5},"success_rate":0.625},
 "history":[{"name":"unfinished"},{"name":"Example conversation with a name longer than the available line","code":"recovered","outcome_at":1799999600},
 {"project":"Example","code":"recovered","outcome_at":1799999500},
 {"cwd_basename":"ExampleUser","code":"recovered","outcome_at":1799900000},
 {"thread_id":"123456789","code":"recovered","outcome_at":1799900000},
 {"name":"Fifth","outcome_at":1799900000}]}"#;
fn full() -> Data {
    let mut d = Data::new();
    d.now = 1800000000.;
    d.still_shift = Some(0.);
    d.complete(Read::Dashboard, reply(FULL), 0);
    d.drain();
    d
}
fn audit_cards(s: &Shell, m: Measuring<'_>) -> Vec<String> {
    let tree = &s.tree;
    let at = |key| s.nodes.id(key).unwrap();
    let mut checks = Checks::new(m.scale, s.room.flow);
    let px = |n: f32| (n * m.scale).round_ties_even() as i32;
    let grid = tree.pixels(at("overview.grid"));
    let mut rows = vec![];
    for (i, (name, button)) in [
        (
            "overview.now",
            if s.nodes.stops.contains(&at("start")) {
                "start"
            } else {
                "overview.toggle"
            },
        ),
        ("overview.waiting", "nav.pending"),
        ("overview.week", ""),
        ("overview.recent", "nav.history"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = at(name);
        let face = tree.pixels(id);
        assert!((2 * face.w + 2 * px(7.) - grid.w).abs() <= 1);
        let need = tree.needed(id, face.w, m);
        rows.push(CardRow {
            row: i / 2,
            face,
            need,
        });
        if button.is_empty() {
            continue;
        }
        let b = at(button);
        let inner = Pixels::new(
            face.x + px(18.),
            face.y + px(16.),
            face.w - 2 * px(18.),
            face.h - 2 * px(16.),
        );
        let mut ink = vec![];
        tree.walk(|n| {
            if n.widget.is_some_and(|w| !w.name().is_empty()) && n.id != b {
                let mut parent = tree.holder(n.id);
                while let Some(p) = parent {
                    if p == id {
                        ink.push(tree.pixels(n.id));
                        break;
                    }
                    parent = tree.holder(p)
                }
            }
        });
        checks.pin(inner, tree.pixels(b), Side::Start, px(12.), &ink)
    }
    // SettingsForm.AuditNames: a fact's name of Right now never wraps, for it has the card's whole width.
    let card = tree.pixels(at("overview.now"));
    for key in [
        "overview.recovery",
        "diag.watcher",
        "overview.engine",
        "overview.last_check",
    ] {
        let row = tree.holder(at(key)).unwrap();
        let mut name = None;
        tree.walk(|n| {
            if name.is_none() && tree.holder(n.id) == Some(row) {
                name = Some(n.id)
            }
        });
        let name = name.unwrap();
        let label = tree
            .get::<Label>(name)
            .expect("the name is before its value");
        let one = car_ui::tree::Widget::height(label, &m, f32::INFINITY);
        let wide = car_ui::tree::Widget::widths(label, &m).ideal;
        checks.fact(
            tree.pixels(name),
            (m.up(wide), m.up(one)),
            card.w - 2 * px(18.),
        );
    }
    checks.overview(grid, &rows, true);
    checks.lines
}

#[test]
fn overview_audit_every_catalog_design_light_dpi_and_text_size() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let data = full();
    let mut failures = vec![];
    let contrast = Appearance::Contrast(SystemColours {
        window: Colour::rgb(1, 2, 3),
        window_text: Colour::rgb(251, 252, 253),
        window_frame: Colour::rgb(11, 201, 13),
        control: Colour::rgb(21, 22, 23),
        grey_text: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(5, 1, 9),
    });
    let mut total = 0;
    for &locale in l10n::LOCALES {
        let flow = Flow::of(locale);
        let setter = Typesetter::new(
            &drawing,
            locale,
            if flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        let hero = Hero::read(locale, &data, data.now);
        for design in Design::ALL {
            for appearance in [Appearance::Light, Appearance::Dark, contrast] {
                let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
                for dpi in [1f32, 1.25, 1.5, 1.75, 2.] {
                    for text in [1., 1.5] {
                        let scale = dpi * text;
                        let room = Room {
                            width: (1000. * scale).round_ties_even() as i32,
                            height: (618. * scale).round_ties_even() as i32,
                            scale,
                            flow,
                        };
                        let m = measure(&setter, room);
                        let layout = Layout {
                            room,
                            locale,
                            clock: &clock,
                            theme: skin.theme(),
                            measure: m,
                            commands: ["min", "max", "close"].map(String::from),
                            dirty: false,
                            note: false,
                        };
                        let shell = layout.build(&data, &hero, &NoPlug);
                        if let Some(scroller) = shell.tree.page(shell.page)
                            && scroller.extents().overflows()
                        {
                            failures.push(format!(
                                "{locale} {dpi} {text} opening overflow {:?}",
                                scroller.extents()
                            ))
                        }
                        for issue in shell
                            .audit(&skin, m)
                            .into_iter()
                            .chain(audit_cards(&shell, m))
                        {
                            failures.push(format!(
                                "{locale} {design:?} {appearance:?} {dpi} {text} {issue}"
                            ))
                        }
                        total += 1;
                    }
                }
            }
        }
    }
    assert_eq!(total, l10n::LOCALES.len() * 90);
    assert!(
        failures.is_empty(),
        "{} findings in {total}: {:#?}",
        failures.len(),
        &failures[..failures.len().min(15)]
    )
}

#[test]
fn waiting_counts_recent_outcomes_and_week_are_independent() {
    let mut d = full();
    let m = Model::read("en", &d);
    assert_eq!(m.week, ["8", "6", "5", "62%"]);
    assert_eq!(m.now[3], "6s ago");
    assert_eq!(
        m.lines[..3],
        ["2 waiting", "Next check in 1:01:01", "1 running in Codex"]
    );
    assert!(m.lines[3].contains(
        "07:58 · Codex usage, read 7s ago: 5-hour 1% left, resets 08:06 · weekly 0% left"
    ));
    assert_eq!(m.recent.len(), 4);
    assert!(m.recent[0].1.ends_with("  ·  6m ago"));
    assert_eq!(m.recent[1].0, "Example");
    assert_eq!(m.recent[2].0, "ExampleUser");
    assert_eq!(m.recent[3].0, "12345678");
    d.now += 3661.;
    assert_eq!(Model::read("en", &d).lines[1], word("en", "overview.due"));
    d.complete(Read::Dashboard,reply(r#"{"ok":true,"status":{"upgrade_pending":true},"pending_error":"pending","week_error":"week","history_error":"history"}"#),1);
    let m = Model::read("en", &d);
    assert_eq!(m.empty, word("en", "diag.upgrade_pending"));
    assert_eq!(m.lines, [m.empty, "".into(), "".into(), "".into()]);
    assert!(m.recent.is_empty());
    assert_eq!(m.week, ["-"; 4]);
    d.complete(Read::Dashboard, Err(Error::Lost), 2);
    let m = Model::read("en", &d);
    assert_eq!(m.now, ["unknown"; 4]);
    assert_eq!(m.empty, word("en", "pending.unavailable"));
    assert_eq!(m.lines[3], "");
    let loading = Model::read("en", &Data::new());
    assert_eq!(loading.empty, word("en", "status.loading"));
    assert_eq!(loading.now, ["-"; 4])
}
#[test]
fn usage_calendar_and_hints_keep_the_fraction_until_floor() {
    let mut d = full();
    d.still_shift = Some(-1_800_000_000. + 951782400.);
    let w = Words {
        locale: "en",
        data: &d,
    };
    assert_eq!(w.when(d.now), "2000-02-29 00:00");
    assert_eq!(w.clock_time(d.now + 86400.), "2000-03-01 00:00");
    assert_eq!(w.clock_time(d.now + 3660.), "01:01");
    assert_eq!(w.ago(0.), word("en", "time.never"));
    assert_eq!(w.age(-2.), word("en", "time.just_now"));
    assert_eq!(w.countdown(60.99), "1:00");
    assert_eq!(w.countdown(59.99), "59s");
    assert_eq!(
        [-1., 0., 1.9, 99.99, 100., 101., f64::NAN].map(usage_left),
        [100, 100, 99, 1, 0, 0, 100]
    );
    assert_eq!(
        [0., 1.5, 5., 60., 2880., 10080.].map(|n| w.window_name(n)),
        ["limit", "limit", "5-minute", "1-hour", "2-day", "weekly"]
    );
    let m = json::from_str(
        r#"{"awake_since":90,"usage":{"read_at":40,"windows":[{"used_percent":30}]}}"#,
    )
    .unwrap()
    .into_object()
    .unwrap();
    let line = w.waiting_line(&m, false);
    assert!(line.starts_with("Codex usage"));
    assert!(!line.contains("awake"));
    assert!(line.contains("limit 70% left"));
    assert!(w.usage(&Default::default()).is_none());
    let m = json::from_str(
        r#"{"state":"new_kind","overlays":["new_overlay"],"would_send_at":1800000000}"#,
    )
    .unwrap()
    .into_object()
    .unwrap();
    let label = w.code_label(&m);
    assert!(
        label.starts_with("new kind · new overlay · ") && label.ends_with("00:00"),
        "{label}"
    );
}
#[test]
fn managed_paused_and_stopped_are_not_the_same_state() {
    let mut d = full();
    for (running, ended, key) in [
        ("false", "unexpected", "overview.stopped_unexpectedly"),
        ("false", "memory_guard", "overview.stopped_memory_guard"),
        ("false", "", "diag.not_running"),
        ("null", "", "diag.unknown"),
        ("true", "", "diag.not_responding"),
    ] {
        let status = format!(
            r#"{{"watcher_running":{running},"enabled":false,"managed":["DisableAutoResume"],"watcher":{{"ended":"{ended}","ended_at":60,"ticking":false}}}}"#
        );
        d.complete(Read::Dashboard,reply(&format!(r#"{{"ok":true,"status":{status},"pending":[{{"code":"waiting_reset","eligible_at":1}}],"week":{{}},"history":[]}}"#)),0);
        let m = Model::read("en", &d);
        assert_eq!(m.now[0], word("en", "overview.off_managed"));
        assert_eq!(m.now[1], word("en", key));
        assert_eq!(m.stopped, running == "false");
        assert_eq!(m.empty, word("en", "history.empty"));
        assert_eq!(m.lines[1], "");
        assert_eq!(m.week[3], word("en", "overview.not_enough"));
    }
    let status =
        json::from_str(r#"{"enabled":true,"observe_only":true,"managed":["DisableUpdateCheck"]}"#)
            .unwrap()
            .into_object()
            .unwrap();
    let w = Words {
        locale: "en",
        data: &d,
    };
    assert_eq!(
        w.recovery(&status),
        w.field("overview.managed", "state", w.s("overview.observe_only"))
    );
}

use crate::data::tests::golden;
fn action(b: &mut Book, d: &mut Data, m: Message) {
    b.deliver("overview", m, d);
    b.flush(d, 0)
}
fn one(d: &mut Data, command: &str) -> (u64, Call) {
    let mut calls = d.drain();
    assert_eq!(calls.len(), 1);
    let (Read::Page(id), call) = calls.pop().unwrap() else {
        panic!()
    };
    assert_eq!(call.command, command);
    (id, call)
}
#[test]
fn lifecycle_only_the_post_start_status_explains_the_start() {
    for old_first in [true, false] {
        let (mut b, mut d) = drive();
        d.ask(Read::Status);
        let old = d.drain()[0].0;
        action(&mut b, &mut d, Message::Press("start"));
        let (id, _) = one(&mut d, "start-watcher");
        b.reply(
            id,
            reply(r#"{"ok":true,"result":{"state":"exited"}}"#),
            &mut d,
        );
        b.flush(&mut d, 0);
        let new = d.drain()[0].0;
        if old_first {
            d.complete(old, golden("status"), 1);
            assert!(d.start_hold && d.start_detail.is_none());
        }
        d.complete(new, golden("status"), 2);
        if !old_first {
            d.complete(old, Err(Error::Lost), 3);
        }
        assert!(!d.start_hold && d.status.is_some());
        assert_eq!(d.start_detail, Some("start.exited"));
    }
}
fn drive() -> (Book, Data) {
    let mut b = Book::default();
    b.page(STANDARD[0]);
    let mut d = Data::new();
    d.now = 1800000000.;
    d.still_shift = Some(0.);
    let mut log = vec![];
    for step in 0..4 {
        let calls = d.drain();
        for (r, c) in calls {
            assert_eq!(c, Call::read(r.command()));
            log.push(r.command());
            d.complete(r, golden(&c.command), 0);
            if r == Read::Settings {
                d.editors_ready()
            }
        }
        if step == 0 {
            d.load("overview", "general", 0, 0)
        }
    }
    assert_eq!(
        log,
        ["strings", "describe", "dashboard", "settings", "status"]
    );
    assert_eq!(d.enabled, Some(true));
    assert!(!d.busy.waiting());
    assert!(!Model::read("en", &d).stopped);
    (b, d)
}

#[test]
fn recorded_open_pause_confirm_resume_and_reread() {
    let (mut b, mut d) = drive();
    action(&mut b, &mut d, Message::Press("overview.toggle"));
    action(&mut b, &mut d, Message::Press("overview.toggle"));
    assert!(d.busy.waiting());
    let (id, c) = one(&mut d, "enabled");
    assert_eq!(c.argument, r#"{"enabled":false}"#);
    b.reply(id, golden("enabled"), &mut d);
    b.flush(&mut d, 0);
    assert!(!d.busy.waiting());
    assert_eq!(d.drain(), [(Read::Dashboard, Call::read("dashboard"))]);
    assert_eq!(d.enabled, Some(false));
    for result in [Outcome::Cancel, Outcome::Accept] {
        action(&mut b, &mut d, Message::Press("overview.toggle"));
        assert_eq!(b.dialogs.pop_front().unwrap().1, "resume");
        assert!(d.drain().is_empty());
        action(
            &mut b,
            &mut d,
            Message::Answered("resume", ResultOf::Dialog(result, None)),
        );
        if result == Outcome::Cancel {
            assert!(d.drain().is_empty())
        }
    }
    assert_eq!(one(&mut d, "enabled").1.argument, r#"{"enabled":true}"#);
}
#[test]
fn an_unknown_toggle_can_only_pause_and_navigation_reuses_the_snapshot() {
    let (mut b, mut d) = drive();
    for (key, page) in [("nav.pending", "pending"), ("nav.history", "history")] {
        action(&mut b, &mut d, Message::Press(key));
        assert_eq!(d.page, page);
        assert!(d.drain().is_empty());
    }
    for value in [false, true] {
        d.enabled = None;
        action(&mut b, &mut d, Message::Press("overview.toggle"));
        let (id, _) = one(&mut d, "status");
        b.reply(
            id,
            reply(&format!(r#"{{"ok":true,"status":{{"enabled":{value}}}}}"#)),
            &mut d,
        );
        b.flush(&mut d, 0);
        assert_eq!(d.enabled, Some(value));
        if value {
            assert_eq!(one(&mut d, "enabled").1.argument, r#"{"enabled":false}"#)
        } else {
            assert!(d.drain().is_empty())
        }
    }
}
#[test]
fn watcher_once_holds_the_checking_light_until_status_then_explains() {
    let (mut b, mut d) = drive();
    for (answer, detail, notice) in [
        (golden("start-watcher"), None, false),
        (
            reply(r#"{"ok":true,"result":{"state":"exited"}}"#),
            Some("start.exited"),
            false,
        ),
        (reply(r#"{"ok":true}"#), Some("start.unconfirmed"), false),
        (Err(Error::Lost), None, true),
    ] {
        action(&mut b, &mut d, Message::Press("start"));
        action(&mut b, &mut d, Message::Press("start"));
        let (id, c) = one(&mut d, "start-watcher");
        assert_eq!(c.mode, Mode::Once);
        assert!(c.argument.is_empty() && !d.busy.start());
        let h = Hero::read("en", &d, d.now);
        assert_eq!(h.light, State::Checking);
        assert_eq!(h.headline, word("en", "start.working"));
        b.reply(id, answer, &mut d);
        b.flush(&mut d, 0);
        assert_eq!(d.drain(), [(Read::Status, Call::read("status"))]);
        assert_eq!(b.dialogs.pop_front().is_some(), notice);
        assert_eq!(
            Hero::read("en", &d, d.now).detail,
            word("en", "start.waiting")
        );
        d.complete(Read::Status, golden("status"), 0);
        assert!(d.busy.start() && !d.start_hold);
        assert_eq!(d.start_detail, detail);
        if let Some(k) = detail {
            assert_eq!(Hero::read("en", &d, d.now).detail, word("en", k))
        }
    }
}

#[test]
fn a_read_changes_the_same_nodes_and_the_lead_stays_in_its_corner() {
    use crate::page::Fact;
    use car_ui::{
        chrome::Spoken,
        controls::{Control, button::Button},
        tree::Widget,
    };
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let clock = Clock::new(Motion::All);
    let room = Room {
        width: 1000,
        height: 618,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let m = measure(&setter, room);
    let layout = Layout {
        room,
        locale: "en",
        clock: &clock,
        theme: skin.theme(),
        measure: m,
        commands: Default::default(),
        dirty: false,
        note: false,
    };
    let mut d = Data::new();
    d.now = 1800000000.;
    d.still_shift = Some(0.);
    let mut b = Book::default();
    let mut shell = layout.mount(&d, &Hero::read("en", &d, d.now), &NoPlug, &mut b);
    let id = shell.nodes.id("overview.recovery").unwrap();
    let fact = shell.tree.get::<Fact>(id).unwrap();
    assert_eq!(fact.name(), "-");
    assert_eq!(fact.widths(&m).ideal, 112.);
    assert!(fact.wait.borrow().waiting());
    let toggle = shell.nodes.id("overview.toggle").unwrap();
    let start = shell.nodes.id("start").unwrap();
    let update = |shell: &mut Shell, b: &mut Book, d: &Data| {
        b.update(&mut View {
            tree: &mut shell.tree,
            nodes: &mut shell.nodes,
            host: shell.page,
            data: d,
            locale: "en",
            theme: skin.theme(),
            clock: &clock,
            room,
            measure: m,
            plug: &NoPlug,
        });
        shell.tree.arrange_slots(room, m, &shell.slots);
    };
    d.complete(Read::Dashboard, reply(FULL), 0);
    update(&mut shell, &mut b, &d);
    let fact = shell.tree.get::<Fact>(id).unwrap();
    assert!(!fact.wait.borrow().waiting());
    assert_eq!(fact.name(), word("en", "overview.on"));
    let left = shell.tree.pixels(id).x;
    assert_eq!(
        left,
        shell
            .tree
            .pixels(shell.nodes.id("overview.detected").unwrap())
            .x
    );
    let corner = shell.tree.pixels(toggle);
    let usage = shell.nodes.id("overview.usage").unwrap();
    assert!(shell.nodes.tips.contains_key(&usage));
    let tip = shell.nodes.tips.get(&usage).unwrap();
    assert_eq!(
        tip.name(),
        shell.tree.get::<crate::page::Label>(usage).unwrap().name()
    );
    assert!(shell.nodes.stops.contains(&toggle) && !shell.nodes.stops.contains(&start));
    assert!(audit_cards(&shell, m).is_empty());
    d.complete(
        Read::Dashboard,
        reply(&FULL.replace("\"watcher_running\":true", "\"watcher_running\":false")),
        1,
    );
    update(&mut shell, &mut b, &d);
    assert!(!shell.nodes.stops.contains(&toggle) && shell.nodes.stops.contains(&start));
    let other = shell.tree.pixels(start);
    assert_eq!((corner.x, corner.bottom()), (other.x, other.bottom()));
    assert_eq!(
        shell
            .tree
            .get::<Fact>(shell.nodes.id("diag.watcher").unwrap())
            .unwrap()
            .ink(&skin),
        Some(skin.colour(car_ui::theme::Token::Warning))
    );
    d.busy.change(false, true);
    update(&mut shell, &mut b, &d);
    assert!(
        !shell
            .tree
            .get::<Spoken<Button>>(start)
            .unwrap()
            .0
            .touch()
            .is_ready()
    );
    d.busy.change(false, false);
    d.complete(Read::Dashboard, Err(Error::Lost), 2);
    update(&mut shell, &mut b, &d);
    assert!(!shell.nodes.tips.contains_key(&usage));
    assert_eq!(
        shell.tree.get::<Fact>(id).unwrap().name(),
        word("en", "diag.unknown")
    );
}

#[test]
fn changing_the_tab_never_redirects_an_answer_or_repeats_an_action() {
    let (mut b, mut d) = drive();
    action(&mut b, &mut d, Message::Press("overview.toggle"));
    let (id, _) = one(&mut d, "enabled");
    b.page(STANDARD[1]);
    d.show("pending", 1);
    b.reply(
        id,
        reply(r#"{"ok":false,"error_code":"request_failed","error":"fixture"}"#),
        &mut d,
    );
    b.reply(id, golden("enabled"), &mut d);
    b.flush(&mut d, 1);
    assert_eq!(d.page, "pending");
    let (owner, tag, ask) = b.dialogs.pop_front().unwrap();
    assert_eq!((owner, tag), ("overview", "report"));
    assert!(matches!(ask, crate::page::Ask::Dialog(_)));
    assert_eq!(d.drain(), [(Read::Dashboard, Call::read("dashboard"))]);
    assert!(!d.busy.waiting());
}

#[test]
fn partial_reads_keep_dashboard_facts_even_after_an_independent_status() {
    let mut d = full();
    let first = Model::read("en", &d);
    d.complete(
        Read::Status,
        reply(r#"{"ok":true,"status":{"watcher_running":false}}"#),
        1,
    );
    for t in 2..=3 {
        d.complete(
            Read::Dashboard,
            reply(r#"{"ok":true,"status_error":"x","history":[],"pending":[],"week":{}}"#),
            t,
        );
        let m = Model::read("en", &d);
        assert_eq!(m.now, first.now);
        assert_eq!(m.lines[3], first.lines[3]);
        assert!(m.stopped);
        assert!(m.recent.is_empty());
    }
    d.complete(Read::Dashboard, Err(Error::Lost), 4);
    assert!(d.dashboard_status().is_none());
    assert_eq!(Model::read("en", &d).now, ["unknown"; 4]);
}

#[test]
fn opening_allows_the_comfort_band_but_rejects_one_more_pixel() {
    for (scale, comfort, limit) in [(1., 24, 39), (1.5, 36, 58), (2., 48, 78)] {
        let height = 100 + comfort;
        let cards = [CardRow {
            row: 0,
            need: 100,
            face: Pixels::new(0, 0, 200, height),
        }];
        for band in [limit, limit + 1, limit + 40] {
            let mut checks = Checks::new(scale, Flow::LeftToRight);
            checks.overview(Pixels::new(0, 0, 200, height + band), &cards, true);
            if band == limit {
                assert!(checks.lines.is_empty(), "{scale} {:?}", checks.lines);
            } else {
                assert!(
                    checks
                        .lines
                        .iter()
                        .any(|l| l.contains("opening band too tall")),
                    "{scale} {band}"
                );
            }
        }
    }
}
