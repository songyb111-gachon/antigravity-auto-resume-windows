use super::*;
use crate::stage;
use car_platform::ui::access::Role;

#[test]
fn row_menu_uses_the_visible_row_and_current_rise_in_both_directions() {
    let menu = decode(r#"[{"text":"a","enabled":true,"action":["postpone","old",1]}]"#);
    let at = (-550, 83);
    for locale in ["en", "ar"] {
        let view = PopupView::read(decode(
            r#"{"tasks":[{"interruption_id":"old","name":"Example"}]}"#,
        ))
        .unwrap();
        let layout = layout::layout(&view, 1., locale, &crate::popup::tests::Measure);
        let painted = Painted {
            view,
            layout,
            origin: (at.0, at.1 - 3),
            menus: vec![("other".into(), Value::Null), ("old".into(), menu.clone())],
        };
        let [left, top, right, bottom] = painted.layout.rows[0].1;
        let focus = painted.layout.keys.first();
        let (entries, origin) = painted.entries(None, focus, at).unwrap();
        assert_eq!(
            origin,
            (at.0 + if locale == "ar" { right } else { left }, at.1 + top)
        );
        assert_eq!(entries, menu);
        assert_eq!(
            painted.entries(Some((left, top)), None, at).unwrap().1,
            (at.0 + left, at.1 + top)
        );
        assert_eq!(painted.entries(Some((left, bottom)), focus, at), None);
        assert_eq!(painted.entries(None, painted.layout.keys.last(), at), None);
        let mut commands = vec![];
        menu::numbered(list(&entries), &mut commands);
        let call = fields(list(&commands[0])).unwrap();
        assert_eq!(get(&call.action.request(), "args"), &decode(r#"["old",1]"#));
    }
}

fn field() -> Value {
    decode(
        r#"{"read":true,"attention":false,"view":{"title":"Example","state":"waiting","light":"waiting","state_text":"Waiting","counts":[["Waiting","1"],["Recovering","0"],["Next check","0:42"]],"tasks":[{"name":"Example","interruption_id":"a","thread_id":"t","checked":true,"check_label":"Recover","status":"0:42","reason":"Network problem"}],"paused":false,"toggle_text":"Pause","dashboard_text":"Dashboard"},"menus":[]}"#,
    )
}
#[test]
fn a_plain_popup_waits_for_a_complete_copy() {
    let icon = stage::icon();
    let (actions, _) = stage::actions();
    let mut win = Window::new(&icon.content, actions.clone());
    let clock = Clock::new(Motion::Nothing);
    win.open(Open::Show, icon.rect()).unwrap();
    win.snapshot(&field());
    assert!(
        win.gate
            .present(win.model.field.as_ref(), win.epoch.elapsed())
    );
    win.start(&clock).unwrap();
    win.display.surface.as_mut().unwrap().plain = true;
    for rows in [None, Some(0), Some(1)] {
        win.display
            .surface
            .as_ref()
            .unwrap()
            .layer
            .plain_rows
            .set(rows);
        assert!(!win.tick(&clock, &icon).unwrap().1, "copied {rows:?}");
    }
    let s = win.display.surface.as_ref().unwrap();
    s.layer
        .plain_rows
        .set(Some(s.picture.as_ref().unwrap().0.size().1));
    assert!(win.tick(&clock, &icon).unwrap().1);
    win.hide();
    actions.log.flush(Duration::from_secs(1));
}

#[test]
fn ledger_popup_fit_and_held_scene() {
    stage::TEXT.set(1.75);
    stage::DAY.set((2026, 12, 25));
    let icon = stage::icon();
    let (actions, _) = stage::actions();
    let mut win = Window::new(&icon.content, actions.clone());
    let clock = Clock::new(Motion::OnceOnly);
    win.open(Open::Select { keyboard: true }, icon.rect())
        .unwrap();
    assert!(!win.tick(&clock, &icon).unwrap().1);
    assert_eq!(win.openings(), 0);
    win.snapshot(&field());
    let (next, shown) = win.tick(&clock, &icon).unwrap();
    assert!(shown);
    assert_eq!(win.openings(), 1);
    let layer = win.display.surface.as_ref().unwrap();
    assert!(layer.layer.focus.get().is_some());
    assert_eq!(layer.layer.frames.borrow()[0].1, 255);
    assert!(
        layer
            .shown
            .as_ref()
            .unwrap()
            .layout
            .plan
            .items
            .iter()
            .any(|v| text(v, "kind") == "scene")
    );
    assert!(!layer.animated && next.unwrap() > BREATH);
    let fit = layer.fit.unwrap();
    assert!(fit > 1.);
    let mut full = field();
    let mut view = get(&full, "view").clone();
    let tasks = (0..18)
        .map(|i| {
            let mut task = list(get(&view, "tasks"))[0].clone();
            set(&mut task, "interruption_id", i.to_string());
            task
        })
        .collect::<Vec<_>>();
    set(&mut view, "tasks", Value::Array(tasks));
    set(&mut full, "view", view);
    win.snapshot(&field());
    win.layout(&clock, &icon).unwrap();
    assert_eq!(win.display.surface.as_ref().unwrap().fit, Some(fit));
    win.snapshot(&full);
    win.layout(&clock, &icon).unwrap();
    let reduced = win.display.surface.as_ref().unwrap().fit.unwrap();
    assert!(reduced < fit);
    assert!(win.painted().unwrap().layout.plan.size[1] <= 940);
    let released = win.display.surface.as_ref().unwrap().layer.release_check();
    win.hide();
    assert!(win.display.surface.is_none() && !win.visible());
    released();
    win.open(Open::Show, icon.rect()).unwrap();
    assert!(win.tick(&clock, &icon).unwrap().1);
    assert_eq!(win.openings(), 2);
    assert!(win.display.surface.as_ref().unwrap().fit.unwrap() < fit);
    win.hide();
    actions.log.flush(Duration::from_secs(1));
}
#[test]
fn ledger_names_every_locale() {
    let mut tree = Tree::default();
    for &locale in car_words::l10n::LOCALES {
        let catalog = stage::catalog(locale);
        let mut value = get(&field(), "view").clone();
        let word = |key| text(&catalog, key).to_owned();
        set(&mut value, "title", word("tray.title"));
        set(&mut value, "toggle_text", word("menu.pause"));
        set(&mut value, "dashboard_text", word("menu.open"));
        let mut row = list(get(&value, "tasks"))[0].clone();
        set(&mut row, "check_label", word("popup.a11y_off"));
        set(&mut value, "tasks", Value::Array(vec![row.clone()]));
        let build = |tree: &mut Tree, v: Value| {
            let view = PopupView::read(v).unwrap();
            let l = layout::layout(&view, 1., locale, &super::super::tests::Measure);
            tree.build(&view, &l, &catalog, (0, 0), l.keys.first())
        };
        let (before, focus) = build(&mut tree, value.clone());
        assert_eq!(before[0].said.name, word("tray.title"));
        let switch = before.iter().find(|n| n.said.role == Role::Switch).unwrap();
        assert_eq!(
            switch.said.name,
            format!("{}: Example", word("popup.a11y_off"))
        );
        assert_eq!(switch.said.help, word("popup.a11y_off"));
        assert_eq!(Some(switch.key), focus);
        let labels = before
            .iter()
            .filter(|n| n.said.role == Role::Button)
            .map(|n| n.said.name.as_ref())
            .collect::<Vec<_>>();
        assert_eq!(labels, [word("menu.pause"), word("menu.open")]);
        assert!(before.iter().all(|n| !n.said.name.is_empty()), "{locale}");
        set(&mut row, "status", "0:41");
        set(&mut value, "tasks", Value::Array(vec![row]));
        let (after, now) = build(&mut tree, value);
        assert_eq!(focus, now);
        assert!(
            after
                .iter()
                .zip(&before)
                .any(|(a, b)| a.said.value != b.said.value)
        );
        for (a, b) in after.iter().zip(&before) {
            if a.said.value != b.said.value {
                assert!(a.said.quiet_value)
            }
            assert_eq!(
                (a.key, &a.said.name, a.said.live),
                (b.key, &b.said.name, b.said.live)
            );
        }
    }
}

/// A popup that stands, its layer and its icon.
fn standing() -> (Window, Icon, Clock, std::sync::mpsc::Receiver<Action>) {
    let icon = stage::icon();
    let (actions, asked) = stage::actions();
    let mut win = Window::new(&icon.content, actions);
    let clock = Clock::new(Motion::OnceOnly);
    let mut f = field();
    set(
        &mut f,
        "menus",
        decode(r#"[["a",[{"text":"a","enabled":true,"action":["postpone","a",1]}]]]"#),
    );
    win.snapshot(&f);
    win.open(Open::Show, icon.rect()).unwrap();
    assert!(win.tick(&clock, &icon).unwrap().1);
    (win, icon, clock, asked)
}
fn asked(rx: &std::sync::mpsc::Receiver<Action>) -> String {
    format!("{:?}", rx.recv_timeout(Duration::from_secs(5)).unwrap())
}

#[test]
fn tray_pointer_cannot_activate_hidden_keyboard_selection() {
    for key in [13, 32] {
        let (mut win, icon, clock, rx) = standing();
        win.display.focus = Some(decode(r#"["toggle"]"#));
        win.gate.keyboard = true;
        win.input(
            Input::Button {
                point: (-1, -1),
                right: false,
                down: true,
            },
            &icon,
            &clock,
        );
        win.input(Input::Key(key), &icon, &clock);
        assert!(win.waiting.is_empty());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn a_press_that_waits_is_done_before_the_icon_closes_the_popup() {
    // The popup's own switch.
    let (mut win, icon, clock, rx) = standing();
    let s = win.display.surface.as_ref().unwrap();
    let plan = &s.shown.as_ref().unwrap().layout.plan;
    let (key, r) = plan
        .targets
        .iter()
        .enumerate()
        .map(|(i, t)| (s.shown.as_ref().unwrap().layout.keys[i].clone(), t.1))
        .find(|(k, _)| k == &decode(r#"["check","a"]"#))
        .unwrap();
    let point = ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2);
    let press = |down| Input::Button {
        point,
        right: false,
        down,
    };
    s.layer
        .events
        .borrow_mut()
        .extend([press(true), press(false)]);
    win.settle(&clock, &icon);
    win.hide();
    let told = asked(&rx);
    assert!(told.contains("SetInterruptionRecovery"), "{key:?} {told}");
    // A row's menu.
    let (mut win, icon, clock, rx) = standing();
    win.display.focus = Some(key);
    win.context(None, &icon, &clock);
    let menu = win.display.menu.as_ref().unwrap();
    menu.window
        .press_for_tests([Input::Key(0x28), Input::Key(13)]);
    win.settle(&clock, &icon);
    win.hide();
    assert!(asked(&rx).contains("Postpone"));
}

#[test]
fn a_native_menu_closed_from_another_program_takes_the_popup_with_it() {
    for left in [false, true] {
        let (mut win, _, clock, _) = standing();
        let (tell, over) = std::sync::mpsc::channel();
        let native = menu_window::Native::start(
            move |owner| {
                owner.leave(left);
                None
            },
            move || tell.send(()).unwrap(),
        )
        .unwrap();
        win.display.native = Some((native, vec![]));
        over.recv_timeout(Duration::from_secs(5)).unwrap();
        win.row_tick(&clock);
        assert!(win.display.native.is_none());
        assert_eq!(win.visible(), !left);
    }
}

#[test]
fn a_held_switch_cannot_reverse_its_order() {
    for key in [decode(r#"["toggle"]"#), decode(r#"["check","a"]"#)] {
        let (mut win, icon, clock, _rx) = standing();
        let layout = &win.painted().unwrap().layout;
        let r = layout.plan.targets[layout.keys.iter().position(|k| k == &key).unwrap()].1;
        let press = |down| Input::Button {
            point: ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2),
            right: false,
            down,
        };
        win.input(press(true), &icon, &clock);
        let mut next = field();
        let mut view = get(&next, "view").clone();
        let mut task = list(get(&view, "tasks"))[0].clone();
        set(&mut task, "checked", false);
        set(&mut view, "tasks", Value::Array(vec![task]));
        set(&mut view, "paused", true);
        set(&mut next, "view", view);
        win.snapshot(&next);
        win.layout(&clock, &icon).unwrap();
        win.input(press(false), &icon, &clock);
        assert!(win.waiting.is_empty(), "{key:?}");
    }
}

#[test]
fn a_missing_shell_rect_does_not_chase_the_pointer() {
    let (mut win, icon, clock, _) = standing();
    icon.tray.missing.set(true);
    win.hide();
    win.open(Open::Show, None).unwrap();
    win.tick(&clock, &icon).unwrap();
    let origin = win.painted().unwrap().origin;
    stage::POINTER.set(Pixels::new(120, 120, 1, 1));
    win.layout(&clock, &icon).unwrap();
    assert_eq!(win.painted().unwrap().origin, origin);
}
#[test]
fn growing_rows_keep_all_buttons_inside_the_work_area() {
    stage::TEXT.set(2.);
    let (mut win, icon, clock, _) = standing();
    let mut f = field();
    let mut v = get(&f, "view").clone();
    let task = list(get(&v, "tasks"))[0].clone();
    set(&mut v, "tasks", Value::Array(vec![]));
    set(&mut f, "view", v.clone());
    win.snapshot(&f);
    win.open(Open::Show, icon.rect()).unwrap();
    win.tick(&clock, &icon).unwrap();
    let tasks = (0..3)
        .map(|n| {
            let mut row = task.clone();
            set(&mut row, "interruption_id", n.to_string());
            row
        })
        .collect();
    set(&mut v, "tasks", Value::Array(tasks));
    set(&mut f, "view", v);
    win.snapshot(&f);
    win.layout(&clock, &icon).unwrap();
    let p = win.painted().unwrap();
    for (_, r) in &p.layout.plan.targets {
        assert!(
            p.origin.1 + r[1] >= 0 && p.origin.1 + r[3] <= 940,
            "{:?} {:?}",
            p.origin,
            r
        );
    }
}

#[test]
fn slow_sign_in_can_be_dismissed_before_the_first_read() {
    for event in [Input::Key(27), Input::Lost { to_owner: false }] {
        let icon = stage::icon();
        let (actions, _) = stage::actions();
        let mut win = Window::new(&icon.content, actions);
        let clock = Clock::new(Motion::Nothing);
        win.open(Open::Show, icon.rect()).unwrap();
        win.tick(&clock, &icon).unwrap();
        assert!(win.visible());
        win.snapshot(&decode(
            r#"{"read":false,"view":null,"menus":[],"attention":false}"#,
        ));
        win.tick(&clock, &icon).unwrap();
        let view = win.model.overlay(None, None).unwrap();
        assert!(action_for(&view, &decode(r#"["toggle"]"#)).is_none());
        win.input(event, &icon, &clock);
        win.snapshot(&field());
        win.tick(&clock, &icon).unwrap();
        assert!(!win.visible() && !win.pending());
    }
}
#[test]
fn slow_sign_in_has_no_assumed_pause_command() {
    let content = Content::new(&Value::Null);
    let rows = menu::items(
        &content.shown(false, false),
        &content.catalog,
        0.,
        true,
        true,
    );
    assert!(!rows.iter().any(|v| get(v, "id") == &Value::from(2)));
}

#[test]
fn popup_controls_match_hit_boxes_tab_order_and_provider_actions() {
    use car_platform::ui::access::{Checked, Request};
    let (mut win, icon, clock, rx) = standing();
    let s = win.display.surface.as_ref().unwrap();
    let layout = &s.shown.as_ref().unwrap().layout;
    let nodes = s.layer.nodes.borrow();
    assert_eq!(nodes[0].said.role, Role::Dialog);
    assert_eq!(nodes[0].said.name, "Example");
    assert_eq!(nodes[0].at, pixels(layout.plan.card));
    let row = nodes.iter().position(|n| n.said.role == Role::Row).unwrap();
    assert_eq!(nodes[row].at, pixels(layout.rows[0].1));
    assert_eq!(nodes[row + 1].said.role, Role::Switch);
    assert_eq!(nodes[row + 1].said.checked, Some(Checked::On));
    let controls: Vec<_> = nodes.iter().filter(|n| n.said.press.is_some()).collect();
    assert_eq!(controls.len(), layout.keys.len());
    let mut keys = vec![];
    for (i, n) in controls.into_iter().enumerate() {
        assert_eq!(s.tree.target(n.key).as_ref(), Some(&layout.keys[i]));
        let r = pixels(layout.plan.targets[i].1);
        assert_eq!(n.at, r);
        assert_eq!(
            layout.hit((r.x + r.w / 2, r.y + r.h / 2)).as_ref(),
            Some(&layout.keys[i])
        );
        keys.push(n.key);
    }
    drop(nodes);
    for key in &keys {
        win.input(Input::Key(9), &icon, &clock);
        win.tick(&clock, &icon).unwrap();
        assert_eq!(
            win.display.surface.as_ref().unwrap().layer.focus.get(),
            Some(*key)
        );
    }
    let layer = &win.display.surface.as_ref().unwrap().layer;
    layer.requests.borrow_mut().push(Request {
        key: keys[0],
        act: Act::Toggle,
    });
    win.settle(&clock, &icon);
    let action = asked(&rx);
    assert!(
        action.contains("SetInterruptionRecovery") && action.contains("false"),
        "{action}"
    );
}

#[test]
fn popup_title_presses_are_local_and_a_hold_stops_frames() {
    let (mut win, icon, clock, rx) = standing();
    let plan = &win.painted().unwrap().layout.plan;
    let r = rect(
        plan.items
            .iter()
            .find(|i| text(i, "kind") == "title_press")
            .unwrap(),
        "rect",
    );
    let point = ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2);
    assert_eq!(win.painted().unwrap().layout.hit(point), None);
    for (index, point) in [(-1, -1)].into_iter().chain([point; 7]).enumerate() {
        for down in [true, false] {
            win.input(
                Input::Button {
                    point,
                    right: false,
                    down,
                },
                &icon,
                &clock,
            );
        }
        assert_eq!(win.aside.shown(clock.now().as_millis() as u64), index == 7);
    }
    assert!(rx.try_recv().is_err() && win.waiting.is_empty());
    assert!(win.tick(&clock, &icon).unwrap().0.unwrap() > BREATH);
    assert!(win.aside_on);
    let moving = Clock::new(Motion::All);
    assert!(win.tick(&moving, &icon).unwrap().0.unwrap() <= BREATH);
    assert!(win.tick(&clock, &icon).unwrap().0.unwrap() > BREATH);
    assert!(win.held);
    win.input(Input::Key(27), &icon, &clock);
    assert!(!win.visible() && win.display.surface.is_none());
    assert_eq!(win.tick(&clock, &icon).unwrap(), (None, false));
}

#[test]
fn popup_contrast_changes_remove_and_restore_the_outer_shadow() {
    let (mut win, icon, clock, _rx) = standing();
    for contrast in [false, true, false] {
        stage::CONTRAST.set(contrast);
        win.input(Input::Settings, &icon, &clock);
        win.tick(&clock, &icon).unwrap();
        let s = win.display.surface.as_mut().unwrap();
        let p = s.shown.as_ref().unwrap();
        let [l, t, r, b] = p.layout.plan.card;
        let w = p.layout.plan.size[0];
        let mut body = pixels(p.layout.plan.card);
        body.x += p.origin.0;
        body.y += p.origin.1;
        assert_eq!(s.layer.body.get(), body);
        let data = s.picture.as_mut().unwrap().0.bytes();
        let mut shadow = false;
        for (i, px) in data.as_chunks::<4>().0.iter().enumerate() {
            let x = i as i32 % w;
            let y = i as i32 / w;
            if x < l - 1 || x > r || y < t - 1 || y > b {
                shadow |= px[3] > 0;
            }
        }
        assert_eq!(shadow, !contrast);
    }
}

#[test]
fn row_menu_retries_foreground_but_remembers_drawing_failure() {
    let (mut win, icon, clock, rx) = standing();
    win.display.focus = win.painted().unwrap().layout.keys.first().cloned();
    stage::NATIVE.set(0);
    stage::ERROR.set(Some("SetForegroundWindow"));
    win.context(None, &icon, &clock);
    assert_eq!(stage::NATIVE.get(), 1);
    assert!(!win.menu_failed && win.display.menu.is_none());
    win.context(None, &icon, &clock);
    let menu = win.display.menu.as_ref().unwrap();
    menu.window
        .press_for_tests([Input::Key(40), Input::Key(13)]);
    win.row_tick(&clock);
    let action = asked(&rx);
    assert!(action.contains("Postpone"), "{action}");
    assert!(win.visible());
    stage::ERROR.set(Some("drawing"));
    win.context(None, &icon, &clock);
    assert!(win.menu_failed && win.display.menu.is_none());
    win.context(None, &icon, &clock);
    assert_eq!(stage::NATIVE.get(), 3);
}
