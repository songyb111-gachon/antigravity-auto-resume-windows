//! What a person sees of a section when it is drawn: ledger LED5, the Settings rows.
use super::{
    interaction::{key, page},
    power_tests::labels,
    tests::{case, data, reply},
    *,
};
use crate::data::tests::golden;
use car_ui::controls::number::Number;

fn with<'a>(v: &'a mut View<'_>, data: &'a Data) -> View<'a> {
    View {
        tree: &mut *v.tree,
        nodes: &mut *v.nodes,
        data,
        ..*v
    }
}
fn model(d: &Data) -> Model {
    Model::load(d.schema.as_ref().unwrap(), d.settings.as_ref().unwrap())
}

#[test]
fn the_custom_message_follows_the_style_when_its_section_is_drawn_later() {
    for (style, mode, card, reason) in [
        ("standard", "per_reason", false, false),
        ("custom", "global", true, false),
        ("custom", "per_reason", true, true),
    ] {
        let mut away = data(0);
        let m = away.settings.as_mut().unwrap();
        m.insert("continuation_style".into(), style.into());
        m.insert("custom_message_mode".into(), mode.into());
        let mut there = data(0);
        there.settings = away.settings.clone();
        there.section = "continuation".into();
        // The editors are made on General; Continuation is only visited afterwards.
        page(&away, |s, v, _, _| {
            assert!(v.nodes.id(GLOBAL).is_none());
            let mut v = with(v, &there);
            s.update(&mut v);
            let is = |k: &str| v.nodes.id(k).is_some();
            assert_eq!([is(GLOBAL), is("clear.global")], [card; 2], "{style}");
            assert_eq!(
                [is(LOCAL), is(continuation::REASON), is("clear.reason")],
                [reason; 3],
                "{style} {mode}"
            );
            let heading = v.word("choice.style.custom");
            let shown = labels(&v).iter().filter(|l| **l == heading).count();
            assert_eq!(shown, usize::from(card));
        })
    }
}

#[test]
fn a_homes_row_joins_only_the_parts_that_have_text() {
    let mut d = data(0);
    d.section = "advanced".into();
    d.complete(
        Read::Status,
        reply(r#"{"ok":true,"status":{"codex_homes":{"homes":[{"key":"","path":"","state":"watched"},{"key":"a","alias":"Work","path":"C:/ExampleUser/Work","state":"watched"},{"key":"b","alias":"  ","path":"C:/ExampleUser/Other"},{"key":"","path":" "}]}}}"#),
        1,
    );
    page(&d, |_, v, _, _| {
        let own = v.word("homes.default");
        let (watched, waiting) = (v.word("homes.state.watched"), v.word("homes.state.waiting"));
        let rows: Vec<_> = labels(v)
            .into_iter()
            .filter(|l| l.ends_with(&watched) || l.ends_with(&waiting))
            .collect();
        assert_eq!(
            rows,
            [
                format!("{own} · {watched}"),
                format!("Work · C:/ExampleUser/Work · {watched}"),
                format!("C:/ExampleUser/Other · {waiting}"),
                format!("{own} · {waiting}"),
            ]
        );
    })
}

#[test]
fn settings_read_anew_forget_what_was_registered() {
    let mut d = data(0);
    let mut s = Settings {
        locale: "en".into(),
        ..Settings::default()
    };
    s.sync(&d);
    assert!(s.model.registered.is_some(), "the status said");
    s.model.startup = !s.model.startup;
    assert!(s.dirty());
    // Restore the defaults: the schema and the settings come again, and no status has yet.
    for m in [
        Message::Press("restore"),
        Message::Answered("restore", ResultOf::Dialog(Outcome::Accept, None)),
        Message::Reply("defaults", golden("defaults")),
        Message::Reply("restore.describe", case("describe", 0)),
    ] {
        s.receive(m, &d, &mut vec![]);
    }
    assert!(s.reload.is_some());
    d.status = None;
    d.snapshot = None;
    d.ask(Read::Settings);
    d.complete(Read::Settings, golden("settings"), 1);
    s.sync(&d);
    assert_eq!(s.model.registered, None);
    assert!(!s.model.startup && !s.dirty());
}

#[test]
fn the_startup_switch_and_what_windows_holds() {
    let d = data(0);
    let said = |on: bool| Map::from_iter([("startup_enabled".into(), Value::Bool(on))]);
    // Once Windows holds what the switch shows, nothing is unsaved.
    let mut m = model(&d);
    m.know(&said(true));
    assert!(m.startup && !m.dirty());
    m.startup = false;
    assert!(m.dirty());
    m.know(&said(false));
    assert!(!m.dirty() && !m.startup);
    assert_eq!(m.registered, Some(false));
    // A move before any read survives the first one.
    let mut m = model(&d);
    assert_eq!(m.registered, None);
    m.startup = true;
    m.know(&said(false));
    assert!(m.startup && m.dirty());
    assert_eq!(m.registered, Some(false));
    // One that was not moved follows it, and a status that does not say changes nothing.
    let mut m = model(&d);
    m.know(&said(true));
    m.know(&Map::new());
    assert!(m.startup && !m.dirty());
}

#[test]
fn the_theme_and_the_design_are_drop_downs_of_their_choices_in_their_own_words() {
    let mut d = data(0);
    d.section = "appearance".into();
    page(&d, |s, v, _, _| {
        for (name, values) in [
            ("theme", ["system", "light", "dark"]),
            ("design", ["soft", "classic", "plain"]),
        ] {
            let key: Key = if name == "theme" {
                "setting.theme"
            } else {
                "setting.design"
            };
            assert_eq!(s.rows.combos[key], values);
            let id = v.nodes.id(key).unwrap();
            let combo = v.tree.get::<dropdown::Field>(id).unwrap().combo.borrow();
            let words = values.map(|value| v.data.lookup("en", &format!("choice.{name}.{value}")));
            assert_eq!(combo.items(), words.map(Option::unwrap));
            assert_eq!(
                combo.value(),
                s.model.label(&words_of(v), name, s.model.get(name))
            );
            let all = labels(v);
            let title = v.word(&format!("field.{name}"));
            assert_eq!(all.iter().filter(|l| **l == title).count(), 1);
            assert!(all.contains(&v.word(&format!("help.{name}"))));
        }
    })
}
fn words_of<'a>(v: &View<'a>) -> Words<'a> {
    words(v)
}

#[test]
fn the_waits_are_ladders_for_every_preset_and_for_a_custom_pick() {
    let d = data(0);
    let mut m = model(&d);
    // ladder.preview: the first wait and the engine's own, then the engine's with each step.
    for (timing, waits) in [
        ("conservative", [15, 915, 915, 915, 915]),
        ("normal", [5, 905, 905, 905, 905]),
        ("aggressive", [3, 903, 903, 903, 903]),
    ] {
        m.set("retry_timing", timing.into());
        assert_eq!(advanced::waits(&m).unwrap(), waits, "{timing}");
    }
    m.set("retry_timing", "custom".into());
    let pick = |m: &mut Model, steps: [&str; 5]| {
        for (i, step) in steps.into_iter().enumerate() {
            m.set(&format!("retry_wait_{}", i + 1), step.into())
        }
    };
    pick(&mut m, ["m2", "m30", "h1", "h3", "h6"]);
    assert_eq!(
        advanced::waits(&m).unwrap(),
        [120, 1800, 3600, 10800, 21600]
    );
    pick(&mut m, ["s90", "m45", "h1", "m300", "h5"]);
    assert_eq!(advanced::waits(&m).unwrap(), [90, 2700, 3600, 18000, 18000]);
    let w = Words {
        locale: "en",
        data: &d,
    };
    m.set("retry_jitter", false.into());
    let line = w.field("retry.preview", "waits", "1m 30s · 45m · 1h · 5h · 5h");
    assert_eq!(advanced::retry(&w, &m), line);
    m.set("retry_jitter", true.into());
    let line = format!("{line} {}", w.s("retry.preview_jitter"));
    assert_eq!(advanced::retry(&w, &m), line);
    // One that is no wait, and a schema that does not have them, say nothing.
    pick(&mut m, ["s90", "soon", "h1", "m300", "h5"]);
    assert_eq!(advanced::waits(&m), None);
    assert_eq!(advanced::retry(&w, &m), "");
    let short: Vec<_> = d
        .schema
        .as_ref()
        .unwrap()
        .iter()
        .filter(|f| map(f).and_then(|f| text(f, "name")) != Some("retry_wait_4"))
        .cloned()
        .collect();
    let mut m = Model::load(&short, d.settings.as_ref().unwrap());
    m.set("retry_timing", "custom".into());
    assert_eq!(advanced::retry(&w, &m), "");
    let none = Model::load(&[], d.settings.as_ref().unwrap());
    assert_eq!(advanced::retry(&w, &none), "");
}

#[test]
fn the_notice_shows_only_above_a_high() {
    let mut d = data(0);
    d.section = "advanced".into();
    for (attempts, progress, chain, high) in [
        (4, 3, 6, false),
        (8, 5, 8, false),
        (9, 3, 6, true),
        (4, 6, 6, true),
        (4, 3, 9, true),
    ] {
        let stored = d.settings.as_mut().unwrap();
        for (name, n) in [
            ("max_recovery_attempts", attempts),
            ("max_no_progress", progress),
            ("max_chain_continuations", chain),
        ] {
            stored.insert(name.into(), Value::from(n as i64));
        }
        assert_eq!(
            advanced::high(&model(&d)),
            high,
            "{attempts} {progress} {chain}"
        );
        page(&d, |_, v, _, _| {
            let notice = v.nodes.id("warn.high_limits").unwrap();
            let mut shown = false;
            v.tree.walk(|n| shown |= n.id == notice);
            assert_eq!(shown, high);
        })
    }
}

#[test]
fn the_attempts_stay_editable_and_go_no_higher_than_the_ceiling() {
    let name = "setting.max_recovery_attempts";
    for (policy, most) in [(1, 2), (0, 20)] {
        let mut d = data(policy);
        d.section = "advanced".into();
        page(&d, |s, v, _, _| {
            let ceiling = words(v).field("settings.managed_ceiling", "n", 2);
            assert_eq!(labels(v).contains(&ceiling), policy == 1);
            let id = v.nodes.id(name).unwrap();
            assert!(v.nodes.stops.contains(&id));
            assert!(v.tree.get::<Number>(id).unwrap().touch().is_ready());
            v.nodes.focused = Some(id);
            s.update(v);
            let press = |s: &mut Settings, v: &mut View<'_>, code| {
                for down in [true, false] {
                    s.input(&key(code, down), Some(name), v, &mut vec![]);
                }
                s.update(v);
                number(&s.model.values, "max_recovery_attempts") as i64
            };
            for _ in 0..25 {
                press(s, v, 38);
            }
            assert_eq!(press(s, v, 38), most, "no higher");
            assert_eq!(press(s, v, 40), most - 1, "and still the person's to lower");
            assert!(s.dirty());
        })
    }
}

#[test]
fn replacement_editors_own_the_only_live_settings_stops() {
    page(&data(0), |s, v, _, _| {
        let old = v.nodes.stops.clone();
        assert!(old.len() > 5);
        s.rebuild = true;
        s.update(v);
        let removed = old.iter().filter(|&&id| !v.tree.holds(id)).count();
        assert!(removed > 5, "{removed} of {}", old.len());
        assert_eq!(v.nodes.stops.len(), old.len());
        assert!(v.nodes.stops.iter().all(|&id| v.tree.holds(id)));
        assert_eq!(
            v.nodes.stops.iter().filter(|id| !old.contains(id)).count(),
            removed
        );
    })
}

#[test]
fn each_notice_part_is_indented_and_needs_both_switches() {
    page(&data(0), |s, v, _, _| {
        for (master, told) in [(true, false), (true, true), (false, true)] {
            s.model.set("notify_needs_you", told.into());
            s.model.set("notifications", master.into());
            s.rebuild = true;
            s.update(v);
            v.tree.arrange(v.room, v.measure);
            let parent = v.nodes.id("setting.notify_needs_you").unwrap();
            assert_eq!(v.nodes.stops.contains(&parent), master);
            for field in [
                "notify_needs_you_invalid",
                "notify_needs_you_policy",
                "notify_needs_you_auth",
                "notify_needs_you_failure",
                "stall_after",
                "needs_you_sound",
            ] {
                let id = v
                    .nodes
                    .id(&format!("setting.{field}"))
                    .unwrap_or_else(|| panic!("{field}"));
                assert_eq!(v.nodes.stops.contains(&id), master && told, "{field}");
                assert!(v.tree.pixels(id).x > v.tree.pixels(parent).x, "{field}");
            }
        }
    })
}

#[test]
fn appearance_changes_follow_the_latest_baseline_without_overwriting_an_edit() {
    let d = data(0);
    let mut m = model(&d);
    assert!(!m.dirty());
    let old = m.on("recover_timeout");
    m.set("recover_timeout", (!old).into());
    assert!(m.dirty());
    let sent = m.changes().into_object().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent["recover_timeout"], Value::from(!old));
    m.set("recover_timeout", old.into());
    assert!(!m.dirty());
    for (key, choice) in [
        ("theme", "dark"),
        ("design", "classic"),
        ("interface_language", "ko"),
        ("panel_theme", "dark"),
    ] {
        let original = m.get(key).to_owned();
        m.set(key, choice.into());
        assert!(m.dirty());
        let sent = m.changes().into_object().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[key], Value::from(choice));
        m.set(key, original.into());
        assert!(!m.dirty());
    }
    assert_eq!(m.get("panel_theme"), "same");
    let update = |v: &str| Map::from([("panel_theme".into(), Value::from(v))]);
    m.observe(&update("light"), None);
    assert_eq!(m.get("panel_theme"), "light");
    assert!(!m.dirty() && !m.note);
    m.set("panel_theme", "same".into());
    m.observe(&update("dark"), None);
    assert_eq!(m.get("panel_theme"), "same");
    assert_eq!(m.changes().into_object().unwrap(), update("same"));
}
