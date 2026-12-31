use super::*;
use car_ui::{
    clock::Motion,
    render_job::{Json, Misses},
    theme::{Appearance, Design, Theme},
};
pub(super) fn replies() -> Json {
    canned::replies(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tests/golden/bridge"),
    )
}
#[test]
fn the_actual_tree_takes_the_job_without_drawing_a_picture() {
    let misses = Misses::default();
    let answers = Answers::read(&replies(), &misses);
    let look = Look {
        theme: Theme::new(Appearance::Light, Design::Soft, None),
        scale: 1.5,
        locale: "en".into(),
        flow: Flow::LeftToRight,
    };
    let mut window = Dashboard {
        epoch: Some(1_800_000_000.),
        ..Default::default()
    };
    let mut stage = window.open(&look, &answers).unwrap();
    assert_eq!(stage.size, (1500, 927));
    let mut notes = Vec::new();
    let clock = Clock::new(Motion::All);
    for (index, page) in PAGES.iter().enumerate() {
        let mut frame = Json::Null;
        frame["page"] = (*page).into();
        frame["sweep"] = 500.into();
        frame["hover"] = format!("page.{page}").into();
        frame["clock"] = 1000.into();
        frame["busy"] = (index == 2).into();
        clock.tick(Duration::from_millis(index as u64 * 100));
        window
            .put(
                &mut stage,
                &look,
                Frame(&frame),
                &clock,
                &answers,
                &mut notes,
            )
            .unwrap();
        let (_, id) = stage
            .named
            .iter()
            .find(|(k, _)| k == &format!("page.{page}"))
            .unwrap();
        assert!(stage.tree.get::<Spoken<Tab>>(*id).unwrap().0.is_chosen());
        assert!(stage.tree.pixels(*id).w > 0);
        assert_eq!(window.form.as_ref().unwrap().data.now, 1_800_000_001.);
    }
    for event in ["hover", "pressed"] {
        let mut f = Json::Null;
        f["page"] = "overview".into();
        f[event] = "overview.toggle".into();
        window
            .put(&mut stage, &look, Frame(&f), &clock, &answers, &mut notes)
            .unwrap();
        let id = stage
            .named
            .iter()
            .find(|(k, _)| k == "overview.toggle")
            .unwrap()
            .1;
        assert!(stage.tree.pixels(id).w > 0);
    }
    let mut tool = Json::Null;
    tool["dialog"]["kind"] = "logs".into();
    tool["dialog"]["query"] = "example".into();
    tool["dialog"]["waiting"] = true.into();
    for frame in [&tool, &Json::Null] {
        window
            .put(
                &mut stage,
                &look,
                Frame(frame),
                &clock,
                &answers,
                &mut notes,
            )
            .unwrap();
        let boxes = stage
            .named
            .iter()
            .filter(|(k, _)| k.starts_with("dialog."))
            .map(|(_, id)| stage.tree.pixels(*id))
            .collect::<Vec<_>>();
        if frame.is_null() {
            assert!(boxes.is_empty())
        } else {
            assert_eq!(boxes.len(), 2);
            let [d, close] = [boxes[0], boxes[1]];
            assert!((2 * d.x + d.w - 1500).abs() <= 1 && (2 * d.y + d.h - 927).abs() <= 1);
            assert!(close.x >= d.x && close.y >= d.y && close.w > 0);
        }
    }
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(misses.all(), Vec::<String>::new());
}

#[test]
fn a_paused_form_and_busy_frames_drive_the_real_button_and_light() {
    use car_ui::{light::State, tree::Widget};
    let misses = Misses::default();
    let mut list = replies();
    for item in list.as_array_mut().unwrap() {
        let command = item["command"].as_str().unwrap();
        if matches!(command, "dashboard" | "status") {
            item["reply"]["status"]["enabled"] = false.into();
        }
    }
    let answers = Answers::read(&list, &misses);
    let look = Look {
        theme: Theme::new(Appearance::Dark, Design::Classic, None),
        scale: 1.,
        locale: "en".into(),
        flow: Flow::LeftToRight,
    };
    let mut window = Dashboard {
        epoch: Some(1800000000.),
        ..Default::default()
    };
    let mut stage = window.open(&look, &answers).unwrap();
    let mut notes = vec![];
    let clock = Clock::new(Motion::All);
    for (at, busy) in [
        (0, false),
        (100, true),
        (249, true),
        (251, true),
        (500, false),
    ] {
        let mut frame = Json::Null;
        frame["busy"] = busy.into();
        frame["clock"] = at.into();
        frame["moment"] = at.into();
        clock.tick(Duration::from_millis(at));
        window
            .put(
                &mut stage,
                &look,
                Frame(&frame),
                &clock,
                &answers,
                &mut notes,
            )
            .unwrap();
        let s = &window.form.as_ref().unwrap().shell;
        let toggle = s.nodes.id("overview.toggle").unwrap();
        let b = &stage.tree.get::<Spoken<Button>>(toggle).unwrap().0;
        assert_eq!(b.name(), car_window::hero::word("en", "action.resume"));
        assert_eq!(b.touch().is_ready(), !busy);
        assert_eq!(b.touch().looks_ready(&clock), !busy || at < 250);
        let light = &stage.tree.get::<Spoken<Light>>(s.light).unwrap().0;
        assert_eq!(
            light.state(),
            if busy { State::Checking } else { State::Paused }
        );
    }
    assert!(misses.all().is_empty() && notes.is_empty());
}

#[test]
fn day_frames_pass_the_dashboard_audit_in_both_directions() {
    use car_ui::{paint::Skin, theme::Day};
    let misses = Misses::default();
    let answers = Answers::read(&replies(), &misses);
    let mut window = Dashboard {
        epoch: Some(1_800_000_000.),
        ..Default::default()
    };
    let clock = Clock::at_moment(Duration::ZERO);
    let mut notes = Vec::new();
    let mut frame = Json::Null;
    assert_eq!(Frame(&frame).day().unwrap(), None);
    frame["day"] = "unknown".into();
    assert!(Frame(&frame).day().is_err());
    for locale in ["en", "ar"] {
        for design in Design::ALL {
            for appearance in [Appearance::Light, Appearance::Dark] {
                for scale in [1., 1.25, 1.5, 1.75, 2.] {
                    for day in Day::ALL {
                        frame["day"] = day.name().into();
                        frame["scene_ms"] = 731.into();
                        let look = Look {
                            theme: Theme::new(appearance, design, Frame(&frame).day().unwrap()),
                            scale,
                            locale: locale.into(),
                            flow: Flow::of(locale),
                        };
                        let mut stage = window.open(&look, &answers).unwrap();
                        window
                            .put(
                                &mut stage,
                                &look,
                                Frame(&frame),
                                &clock,
                                &answers,
                                &mut notes,
                            )
                            .unwrap();
                        stage.tree.settle(&clock);
                        let f = window.form.as_mut().unwrap();
                        let skin = Skin::new(&f._drawing, look.theme.clone());
                        let shell = &mut f.shell;
                        mem::swap(&mut stage.tree, &mut shell.tree);
                        let errors = shell.audit(&skin, measure(&f.setter, shell.room));
                        assert!(
                            errors.is_empty(),
                            "{day:?} {appearance:?} {design:?} {scale} {locale}: {errors:?}"
                        );
                        assert_eq!(
                            shell.day_band().map(|b| b.day),
                            (design != Design::Classic).then_some(day),
                            "{look:?}"
                        );
                    }
                }
            }
        }
    }
    assert!(misses.all().is_empty());
    assert!(notes.is_empty());
}

#[test]
fn the_settled_day_header_is_the_dashboards_in_both_reply_orders() {
    use car_ui::{theme::Day, tree::Widget};
    use car_window::{bridge::Error, data::Read};
    let misses = Misses::default();
    let answers = Answers::read(&replies(), &misses);
    let clock = Clock::at_moment(Duration::ZERO);
    let mut window = Dashboard {
        epoch: Some(1_800_000_000.),
        ..Default::default()
    };
    let mut settled = |day, status_last: bool| {
        let look = Look {
            theme: Theme::new(Appearance::Light, Design::Soft, day),
            scale: 1.5,
            locale: "en".into(),
            flow: Flow::LeftToRight,
        };
        let mut stage = window.open(&look, &answers).unwrap();
        let form = window.form.as_mut().unwrap();
        let missing = |data: &mut Data| data.complete(Read::Status, Err(Error::Unreadable), 0);
        if !status_last {
            missing(&mut form.data);
        }
        form.data.f5();
        form.pipe
            .settle(&mut form.data, &answers, &mut form.book)
            .unwrap();
        if status_last {
            missing(&mut form.data);
        }
        let before = Hero::read("en", &form.data, form.base);
        assert_eq!(
            before.headline == form.data.word("en", "status.unavailable"),
            status_last
        );
        // DayHeaderSettle drains first and then asks for one final Dashboard.
        form.data.f5();
        let mut notes = Vec::new();
        window
            .put(
                &mut stage,
                &look,
                Frame(&Json::Null),
                &clock,
                &answers,
                &mut notes,
            )
            .unwrap();
        assert!(notes.is_empty());
        let form = window.form.as_ref().unwrap();
        let hero = Hero::read("en", &form.data, form.data.now);
        if !status_last {
            assert_eq!(hero, before);
        }
        for (name, text) in [
            ("header.headline", &hero.headline),
            ("header.detail", &hero.detail),
        ] {
            let id = stage.named.iter().find(|(k, _)| k == name).unwrap().1;
            assert_eq!(stage.tree.get::<Label>(id).unwrap().name(), text);
        }
        hero
    };
    let plain = settled(None, false);
    for last in [false, true] {
        assert_eq!(settled(Some(Day::NewYear), last), plain);
    }
    assert!(misses.all().is_empty());
}

#[test]
fn the_tool_close_target_follows_the_mirrored_dialog_once() {
    let misses = Misses::default();
    let answers = Answers::read(&replies(), &misses);
    let look = Look {
        theme: Theme::new(Appearance::Light, Design::Soft, None),
        scale: 1.25,
        locale: "ar".into(),
        flow: Flow::RightToLeft,
    };
    let mut window = Dashboard::default();
    let mut stage = window.open(&look, &answers).unwrap();
    let clock = Clock::at_moment(Duration::ZERO);
    let frame:Json=r#"{"page":"history","dialog":{"kind":"logs","waiting":true,"query":"example"},"hover":"dialog.close"}"#.parse().unwrap();
    let mut notes = vec![];
    window
        .put(
            &mut stage,
            &look,
            Frame(&frame),
            &clock,
            &answers,
            &mut notes,
        )
        .unwrap();
    let rect = |key: &str| {
        stage
            .tree
            .pixels(stage.named.iter().find(|(k, _)| k == key).unwrap().1)
    };
    let d = rect("dialog.window");
    let at = rect("dialog.close");
    assert!(at.x >= d.x && at.x + at.w <= d.x + d.w / 2, "{d:?} {at:?}");
    assert!(notes.is_empty(), "{notes:?}");
}
