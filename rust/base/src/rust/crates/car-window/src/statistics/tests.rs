use super::audit::{check, matrix, mount, update, view};
use super::*;
use crate::{
    bridge::Error,
    data::tests::golden,
    header::Layout,
    hero::word,
    page::{Fact, measure},
};
use car_platform::ui::frame::Bounds;
use car_platform::ui::{
    Drawing,
    text::{Reading, Typesetter},
    window::Key as KeyEvent,
};
use car_ui::{
    access,
    audit::Checks,
    clock::{Clock, Motion},
    layout::Flow,
    theme::{Appearance, Design, Theme},
    tree::{Room, Widget},
};

fn opening() -> Data {
    let mut d = Data::new();
    d.drain();
    d.show("statistics", 0);
    let calls = d.drain();
    assert_eq!(calls[0].1.argument, r#"{"days":7}"#);
    d.complete(Read::Dashboard, golden("dashboard"), 0);
    d
}
#[test]
fn recorded_facts_chart_groups_duration_and_spoken_value() {
    let mut d = opening();
    d.complete(Read::Statistics, golden("statistics"), 0);
    let w = Words {
        locale: "en",
        data: &d,
    };
    assert_eq!(duration(&w, 59.5), "1m");
    assert_eq!(duration(&w, 560.), "9m 20s");
    assert_eq!(duration(&w, 3721.), "1h 2m");
    let (values, bars) = read(&w, &d.results[&Read::Statistics]);
    assert_eq!(&values[..3], ["9", "6", "4"]);
    assert_eq!(bars[0].colour, Token::Accent);
    assert!(
        bars.iter()
            .any(|b| b.label == word("en", "code.no_progress"))
    );
    assert!(values[7].contains(&word("en", "field.recover_server_5xx")));
    assert_eq!(
        bars.iter().filter(|b| b.colour == Token::Warning).count(),
        2
    );
    let mut chart = Chart::new(w.s("stats.outcomes"), Group::default());
    let clock = Clock::new(Motion::All);
    let spoken = bars
        .iter()
        .map(|b| format!("{} {}", b.label, b.value))
        .collect::<Vec<_>>()
        .join(", ");
    chart.write(&clock, bars, w.s("stats.none"));
    assert_eq!(chart.said().help, spoken);
    assert_eq!(
        chart.said().value,
        access::Value::Text(spoken.into(), access::Edit::ReadOnly)
    );
    let raw=car_machine::json::from_str(r#"{"outcomes":{"zz":2,"aa":2,"absent":0},"outcome_groups":{"aa":"future","zz":"success"},"by_category":{"zz":1,"aa":2}}"#).unwrap().into_object().unwrap();
    let (values, bars) = read(&w, &raw);
    assert_eq!(values[7], "zz 1\r\naa 2");
    assert_eq!(bars.len(), 2);
    assert_eq!(bars[0].label, "aa");
    assert_eq!(bars[0].colour, Token::Paused);
    assert_eq!(bars[1].colour, Token::Accent);
}

#[test]
fn hunt_period_hides_the_last_result_until_the_new_read() {
    let mut d = opening();
    d.complete(Read::Statistics, golden("statistics"), 1);
    assert!(d.results.contains_key(&Read::Statistics));
    d.period(Some(30));
    assert!(d.stats_wait);
    assert!(!d.results.contains_key(&Read::Statistics));
    d.complete(Read::Statistics, Err(Error::Lost), 2);
    assert!(!d.stats_wait && !d.results.contains_key(&Read::Statistics));
}

#[test]
fn period_ignores_superseded_results_and_escape_keeps_the_selection() {
    let mut d = opening();
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let room = Room {
        width: 1000,
        height: 618,
        flow: Flow::LeftToRight,
        scale: 1.,
    };
    let l = Layout {
        locale: "en",
        room,
        measure: measure(&setter, room),
        theme: &Theme::new(Appearance::Light, Design::Soft, None),
        clock: &clock,
        commands: Default::default(),
        dirty: false,
        note: false,
    };
    let (mut s, mut b) = mount(&l, &d);
    s.nodes.focused = s.nodes.id("stats.period");
    let press = |code| {
        Event::Key(KeyEvent {
            code,
            down: true,
            again: false,
            held: Default::default(),
        })
    };
    for code in [40, 0x73, 40, 27] {
        assert!(b.input(
            &press(code),
            Some("stats.period"),
            &mut view(&mut s, &l, &d)
        ));
        b.flush(&mut d, 0)
    }
    // Ctrl+Tab goes to another page, and takes no row of the open list along.
    for (code, used) in [(0x73, true), (35, true), (9, false)] {
        let mut e = press(code);
        if let Event::Key(k) = &mut e {
            k.held.control = code == 9
        }
        let v = &mut view(&mut s, &l, &d);
        assert_eq!(b.input(&e, Some("stats.period"), v), used);
        b.flush(&mut d, 0)
    }
    assert!(d.drain().is_empty());
    d.complete(Read::Statistics, golden("statistics"), 1);
    assert!(d.stats_wait);
    assert_eq!(d.drain()[0].1.argument, r#"{"days":30}"#);
    for code in [0x73, 35, 13] {
        assert!(b.input(
            &press(code),
            Some("stats.period"),
            &mut view(&mut s, &l, &d)
        ));
        b.flush(&mut d, 0)
    }
    d.complete(Read::Statistics, Err(Error::Lost), 2);
    assert_eq!(d.drain()[0].1.argument, "{}");
    d.complete(Read::Statistics, golden("statistics"), 3);
    update(&mut s, &mut b, &l, &d);
    let id = s.nodes.id("overview.detected").unwrap();
    assert_eq!(s.tree.get::<Fact>(id).unwrap().name(), "9");
    d.complete(Read::Statistics, Err(Error::Lost), 4);
    update(&mut s, &mut b, &l, &d);
    assert_eq!(s.tree.get::<Fact>(id).unwrap().name(), "-");
    assert_eq!(
        s.tree
            .get::<Chart>(s.nodes.id("stats.chart").unwrap())
            .unwrap()
            .said()
            .help,
        word("en", "pending.unavailable")
    );
}
#[test]
fn statistics_audit_all_catalogs_lights_designs_scales_and_waits() {
    let mut d = opening();
    matrix(|l, skin, _| {
        d.stats_wait = true;
        d.results.remove(&Read::Statistics);
        let (mut s, mut b) = mount(l, &d);
        let id = s.nodes.id("stats.by_category").unwrap();
        let wait = s.tree.get::<Fact>(id).unwrap().wait.clone();
        assert!(wait.borrow().waiting());
        check(&s, l, skin);
        d.complete(Read::Statistics, golden("statistics"), 1);
        update(&mut s, &mut b, l, &d);
        assert!(!wait.borrow().waiting());
        check(&s, l, skin);
        let chart = s.tree.pixels(s.nodes.id("stats.chart").unwrap());
        let card = s.tree.pixels(s.nodes.id("stats.outcomes").unwrap());
        let scale = l.room.scale;
        assert_eq!(chart.x - card.x, (18. * scale).round_ties_even() as i32);
        let field = s.tree.pixels(s.nodes.id("stats.period").unwrap());
        assert!(field.bottom() < card.y);
        let mut checks = Checks::new(scale, l.room.flow);
        checks.combo(
            field,
            (35. * scale).round_ties_even() as i32,
            (180. * scale).round_ties_even() as i32,
        );
        assert!(checks.lines.is_empty(), "{field:?} {:?}", checks.lines);
        checks.combo(field, field.h, field.w + 1);
        assert!(!checks.lines.is_empty());
    });
}
/// test_fields_off_card_owner: the period is chosen on the page's own ground, above the cards and in none of them.
#[test]
fn the_period_stands_on_the_ground() {
    let mut d = opening();
    d.complete(Read::Statistics, golden("statistics"), 0);
    super::audit::matrix_one("en", |layout, skin, _| {
        let (mut s, mut b) = mount(layout, &d);
        update(&mut s, &mut b, layout, &d);
        let id = s.nodes.id("stats.period").unwrap();
        let mut grounds = std::iter::successors(s.tree.holder(id), |id| s.tree.holder(*id))
            .filter_map(|id| s.tree.widget(id)?.ground(skin));
        assert!(grounds.all(|ground| ground != skin.colour(Token::Card)));
        let mut cards = vec![];
        s.tree.walk(|n| {
            if n.widget.and_then(|w| w.ground(skin)) == Some(skin.colour(Token::Card))
                && n.rect.y > 100.
            {
                cards.push(n.rect)
            }
        });
        let at = s.tree.rect(id);
        assert!(!cards.is_empty() && cards.iter().all(|c| c.y >= at.end_y()));
    });
}

#[test]
fn chart_and_overview_values_keep_their_columns() {
    for locale in ["en", "de"] {
        super::audit::matrix_one(locale, |layout, _, setter| {
            for scale in [1., 1.5] {
                setter.set_scale(scale);
                let room = Room {
                    width: (1000. * scale) as i32,
                    height: (618. * scale) as i32,
                    scale,
                    ..layout.room
                };
                let layout = Layout {
                    room,
                    measure: measure(setter, room),
                    commands: layout.commands.clone(),
                    ..*layout
                };
                let mut data = opening();
                data.complete(Read::Statistics, golden("statistics"), 0);
                let (s, _) = mount(&layout, &data);
                let chart = s.nodes.id("stats.chart").unwrap();
                let card = s.nodes.id("stats.outcomes").unwrap();
                let mut title = None;
                s.tree.walk(|n| {
                    if s.tree.holder(n.id) == Some(card)
                        && s.tree.get::<crate::page::Label>(n.id).is_some()
                    {
                        title = Some(n.id);
                    }
                });
                let x = s.tree.pixels(chart).x;
                assert_eq!(x, s.tree.pixels(title.unwrap()).x);
                assert_eq!(x - s.tree.pixels(card).x, (18. * scale) as i32);

                data.show("overview", 1);
                let (s, _) = mount(&layout, &data);
                let x = |key| s.tree.pixels(s.nodes.id(key).unwrap()).x;
                for key in [
                    "diag.watcher",
                    "overview.engine",
                    "overview.last_check",
                    "overview.detected",
                    "overview.sent",
                    "overview.recovered",
                    "overview.success",
                ] {
                    assert_eq!(x(key), x("overview.recovery"), "{locale} {scale} {key}");
                }
            }
        });
    }
}

#[test]
fn every_outcome_uses_the_group_from_the_answer_in_count_order() {
    let d = opening();
    let w = Words {
        data: &d,
        locale: "en",
    };
    let cases = [
        ("cancelled", "other", Token::Paused),
        ("delivered_legacy", "success", Token::Accent),
        ("exhausted", "failure", Token::Warning),
        ("failed_terminal", "failure", Token::Warning),
        ("handed_over", "other", Token::Paused),
        ("no_progress", "failure", Token::Warning),
        ("outcome_unverified", "failure", Token::Warning),
        ("recovered", "success", Token::Accent),
        ("recovery_failed", "failure", Token::Warning),
        ("stopped_by_user", "other", Token::Paused),
        ("submission_unknown", "failure", Token::Warning),
        ("superseded", "success", Token::Accent),
    ];
    let counts = cases
        .iter()
        .enumerate()
        .map(|(i, (code, _, _))| ((*code).into(), Value::from(i as i64 + 1)))
        .collect();
    let groups = cases
        .iter()
        .map(|(code, g, _)| ((*code).into(), Value::from(*g)))
        .collect();
    let stats = Map::from([
        ("outcomes".into(), Value::Object(counts)),
        ("outcome_groups".into(), Value::Object(groups)),
    ]);
    let (_, bars) = read(&w, &stats);
    assert_eq!(bars.len(), 12);
    for (index, (bar, (code, _, token))) in bars.iter().zip(cases.iter().rev()).enumerate() {
        assert_eq!(bar.label, word("en", &format!("code.{code}")));
        assert_eq!(bar.value, 12 - index as i32);
        assert_eq!(bar.colour, *token);
    }
}
