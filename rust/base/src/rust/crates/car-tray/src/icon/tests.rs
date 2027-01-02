use super::*;
use std::time::Duration;

#[test]
fn tray_failed_rebuild_keeps_a_frame_for_a_new_failure() {
    let mut icon = crate::stage::icon();
    icon.motion.frames = Some(IconFrames::new(16, ICON_MOTION.at("tray_fine").i(), day()).unwrap());
    // Compare the fallback with the same still frame. On a slow build the
    // first refresh can already be partway through the animated pulse.
    crate::plan::set(&mut icon.content.settings, "reduce_motion", true);
    icon.refresh(false);
    let old = icon.motion.key;
    assert!(old.is_some());
    crate::plan::set(&mut icon.content.settings, "reduce_motion", false);
    icon.refresh(false);
    let (tx, rx) = std::sync::mpsc::channel();
    icon.motion.pending = Some(rx);
    tx.send(Err("over its time budget")).unwrap();
    icon.built(false);
    assert_eq!(icon.motion.key, old);
    icon.content.snapshot =
        crate::wire::decode(r#"{"failures":{"failed_at":10},"failure_unseen":true}"#);
    icon.refresh(false);
    assert!(icon.motion.frames.is_some());
    assert_ne!(icon.motion.key, old);
    assert!(icon.motion.retry.is_some());
    assert!(!icon.motion.moving);
    let (tx, rx) = std::sync::mpsc::channel();
    let frames = icon.motion.frames.take().unwrap();
    icon.motion.pending = Some(rx);
    assert!(tx.send(Ok(Built { frames, slow: true })).is_ok());
    icon.built(false);
    assert!(icon.motion.frames.is_some() && icon.motion.retry.is_some());
    icon.content.snapshot = Value::Null;
    icon.refresh(false);
    assert_eq!(icon.motion.key, old);
    let retry = icon.motion.retry.unwrap();
    assert!(
        !icon
            .motion
            .needs_build(retry - Duration::from_secs(1), day())
    );
    assert!(icon.motion.needs_build(retry, day()));
    let (tx, rx) = std::sync::mpsc::channel();
    icon.motion.pending = Some(rx);
    drop(tx);
    icon.built(false);
    assert!(icon.motion.pending.is_none());
    assert!(icon.motion.frames.is_some());
}

#[test]
fn tray_retries_a_refused_hide_without_reviving_the_icon() {
    let mut icon = crate::stage::icon();
    icon.tray.calls.take();
    icon.tray.refused.borrow_mut().push_back(Change::Delete);
    icon.set_settings(&crate::wire::decode(r#"{"show_tray":false}"#));
    assert_eq!(icon.tray.calls.take(), [Change::Delete]);
    icon.message(Message::Timer(SECOND), false);
    assert_eq!(icon.tray.calls.take(), [Change::Delete]);
    icon.message(Message::Timer(SECOND), false);
    assert!(icon.tray.calls.take().is_empty());
}

#[test]
fn a_restarting_shell_gets_one_add_per_second_until_it_answers() {
    use Change::*;
    let mut icon = crate::stage::icon();
    icon.tray.calls.take();
    icon.tray
        .refused
        .borrow_mut()
        .extend([Add, Modify, Add, Modify]);
    icon.add();
    icon.message(Message::Timer(FRAME), false);
    icon.refresh(false);
    icon.message(Message::Timer(SECOND), false);
    icon.message(Message::Timer(SECOND), false);
    // An icon that is not there is not changed either, so each time asks that first.
    assert_eq!(
        icon.tray.calls.take(),
        [Add, Modify, Add, Modify, Add, Version, Modify]
    );
}

/// The shell refuses to add an icon that is there: two refused changes must not leave it to be added for ever.
#[test]
fn an_icon_that_stands_is_changed_again_after_every_refusal() {
    use Change::*;
    let mut icon = crate::stage::icon();
    let tick = |icon: &mut Icon| {
        icon.message(Message::Timer(SECOND), false);
        icon.tray.calls.take()
    };
    let version = icon.version4;
    icon.modify();
    icon.tray.calls.take();
    icon.last.clear();
    icon.tray
        .refused
        .borrow_mut()
        .extend([Modify, Modify, Add, Modify, Add]);
    assert_eq!(tick(&mut icon), [Modify]);
    assert_eq!(tick(&mut icon), [Modify, Add]);
    assert_eq!(tick(&mut icon), [Modify, Add]);
    assert_eq!(tick(&mut icon), [Modify], "it stood all along");
    assert!(icon.registered && icon.version4 == version);
    assert!(tick(&mut icon).is_empty());
}

/// Added, and refused its version and its words: it stands, and speaks the old way until it is added anew.
#[test]
fn an_icon_added_without_its_version_is_changed_and_never_added_twice() {
    use Change::*;
    let mut icon = crate::stage::icon();
    icon.motion.frames = Some(IconFrames::new(16, ICON_MOTION.at("tray_fine").i(), day()).unwrap());
    icon.version4 = true;
    icon.tray.calls.take();
    icon.tray.refused.borrow_mut().extend([Version, Modify]);
    icon.add();
    assert_eq!(icon.tray.calls.take(), [Add, Version, Modify]);
    assert!(!icon.version4 && !icon.registered);
    icon.tray.refused.borrow_mut().extend([Modify, Add]);
    icon.message(Message::Timer(SECOND), false);
    assert_eq!(icon.tray.calls.take(), [Modify, Add]);
    assert_eq!(icon.motion.pace, None, "nothing moves while it is refused");
    icon.message(Message::Timer(SECOND), false);
    assert_eq!(icon.tray.calls.take(), [Modify]);
    assert!(icon.registered && !icon.version4);
}

#[test]
fn a_refused_still_frame_and_its_tip_are_retried() {
    let mut icon = crate::stage::icon();
    icon.motion.frames = Some(IconFrames::new(16, ICON_MOTION.at("tray_fine").i(), day()).unwrap());
    icon.placement.hidden = true;
    icon.tray.calls.take();
    icon.tray.refused.borrow_mut().push_back(Change::Modify);
    icon.refresh(false);
    assert!(icon.motion.key.is_none());
    icon.refresh(false);
    assert!(icon.motion.key.is_some());
    icon.refresh(false);
    assert_eq!(icon.tray.calls.take(), [Change::Modify, Change::Modify]);
}
#[test]
fn shell_negotiation_repeats_after_explorer_restarts() {
    let mut calls = vec![];
    let mut add = |change, system| {
        calls.push((change, system));
        true
    };
    let hover = Hover::default();
    let v4 = register(&mut add, &hover, false);
    assert!(register(&mut add, &hover, v4));
    use Change::*;
    assert_eq!(
        calls,
        [
            (Add, true),
            (Version, false),
            (Modify, false),
            (Add, false),
            (Version, false),
            (Modify, false)
        ]
    );
    assert!(!register(|change, _| change != Version, &hover, false));
}
#[test]
fn the_two_protocols_do_not_double_dispatch_a_click() {
    use Input::*;
    let point = (-10, 40);
    for (note, old, new) in [
        (0x202, Some(Select(false)), None),
        (0x400, None, Some(Select(false))),
        (0x401, None, Some(Select(true))),
        (0x203, Some(Double), Some(Double)),
        (0x205, Some(Menu), None),
        (0x7b, Some(Menu), Some(Menu)),
        (0x406, None, Some(Tip(point))),
        (0x407, None, Some(Hide(false))),
        (0x200, None, Some(Move)),
        (0x201, None, Some(Hide(true))),
        (0x204, None, Some(Hide(true))),
    ] {
        assert_eq!(callback(false, note, point), old);
        assert_eq!(callback(true, note, point), new);
    }
}
#[test]
fn two_silent_visits_enable_the_system_tip_until_the_shell_speaks() {
    let mut h = Hover::default();
    let t = Instant::now();
    assert!(h.moved(true, t));
    assert!(!h.probe(t + Duration::from_secs(2), false));
    for i in 0..2 {
        assert!(h.moved(true, t));
        assert_eq!(h.probe(t + Duration::from_secs(2), true), i == 1);
    }
    assert!(!h.custom(true));
    assert!(h.opened() && h.custom(true));
    assert!(!h.moved(true, t));
}
#[test]
fn lock_and_disconnect_are_independent() {
    let mut s = Session::default();
    for (msg, held) in [
        (7, true),
        (2, true),
        (8, true),
        (1, false),
        (4, true),
        (3, false),
    ] {
        assert!(s.update(msg));
        assert_eq!(s.held(), held)
    }
}
#[test]
fn the_brand_clock_has_ninety_six_steps_and_the_three_cadences() {
    let fine = ICON_MOTION.at("tray_fine").i();
    let frames = IconFrames::new(16, fine, None).unwrap();
    assert_eq!(frames.heads.len(), 96);
    for (state, at, due) in [
        ("watching", 0., Some(156)),
        ("watching", 14000., Some(31)),
        ("recovering", 0., Some(62)),
        ("failed", 0., Some(62)),
        ("idle", 0., None),
    ] {
        assert_eq!(icon_frame_ms(Some(state), at, false, fine), Ok(due));
        assert_eq!(icon_frame_ms(Some(state), at, true, fine), Ok(None));
        let (pos, level) = icon_frame(Some(state), at, false, fine).unwrap();
        let head = icon_level_colour(icon_head_colour(Some(state)).unwrap(), level as f64).unwrap();
        assert_eq!(frames.compose(pos, head).unwrap().len(), 16 * 16 * 4);
    }
}

#[test]
fn ledger_flyout_gates_frames() {
    let mut icon = crate::stage::icon();
    icon.motion.frames = Some(IconFrames::new(16, ICON_MOTION.at("tray_fine").i(), day()).unwrap());
    for (hidden, reduced, pace) in [
        (true, false, false),
        (false, false, true),
        (false, true, false),
        (true, false, false),
    ] {
        icon.placement.hidden = hidden;
        crate::plan::set(&mut icon.content.settings, "reduce_motion", reduced);
        icon.refresh(false);
        assert_eq!(icon.motion.moving, pace);
        assert_eq!(icon.motion.pace.is_some(), pace);
    }
}
#[test]
fn ledger_icon_bgra_matches_reference() {
    if car_brand::OWN_LOOK {
        return;
    }
    // FNV-1a of each 16px BGRA frame from ui.tray.motion.IconFrames.compose,
    // tray_fine, no day motif. Intercept only the final HICON allocation.
    let mut motion = Motion {
        frames: Some(IconFrames::new(16, ICON_MOTION.at("tray_fine").i(), None).unwrap()),
        ..Default::default()
    };
    for (state, age, moving, expected) in [
        ("watching", 0., true, 0xc34333fb1a4f2280),
        ("recovering", 521., true, 0xe48c7745b488589b),
        ("failed", 711., true, 0xf49d25c838637145),
        ("waiting", 700., false, 0xe05aaf3b591dc0c9),
    ] {
        motion.state = state;
        motion.moving = moving;
        let bytes = motion.pixels(age).unwrap().unwrap().0;
        let fingerprint = bytes.iter().fold(0xcbf29ce484222325u64, |h, &v| {
            (h ^ u64::from(v)).wrapping_mul(0x100000001b3)
        });
        assert_eq!(fingerprint, expected, "{state}");
        assert!(motion.pixels(age).unwrap().is_none());
    }
}

#[test]
fn retry_after_a_shell_refusal() {
    let mut icon = crate::stage::icon();
    let tick = |icon: &mut Icon| {
        icon.message(Message::Timer(SECOND), false);
    };
    icon.tray.calls.take();
    icon.tray
        .refused
        .borrow_mut()
        .extend([Change::Add, Change::Modify]);
    icon.add();
    tick(&mut icon);
    assert_eq!(
        icon.tray
            .calls
            .take()
            .iter()
            .filter(|c| **c == Change::Add)
            .count(),
        2
    );
    icon.tray.refuse.set(true);
    icon.modify();
    tick(&mut icon);
    assert_eq!(icon.tray.calls.take(), [Change::Modify; 2]);
    tick(&mut icon);
    assert!(icon.tray.calls.take().is_empty());
}

#[test]
fn slow_and_failed_frame_builds_stop_retrying_and_report_once() {
    for slow in [true, false] {
        let mut icon = crate::stage::icon();
        let (actions, calls) = crate::stage::actions();
        icon.actions = actions;
        icon.motion.frames =
            Some(IconFrames::new(16, ICON_MOTION.at("tray_fine").i(), day()).unwrap());
        let mut attempts = 0;
        for _ in 0..10 {
            let (tx, rx) = std::sync::mpsc::channel();
            icon.motion.pending = Some(rx);
            let reply = if slow {
                Ok(Built {
                    frames: icon.motion.frames.take().unwrap(),
                    slow: true,
                })
            } else {
                Err("RuntimeError")
            };
            assert!(tx.send(reply).is_ok());
            icon.built(false);
            attempts += 1;
            assert!(icon.motion.frames.is_some());
            let later = Instant::now() + Duration::from_secs(86400);
            if !icon.motion.needs_build(later, day()) {
                break;
            }
        }
        icon.actions.log.flush(Duration::from_secs(5));
        assert!(attempts <= 3, "{attempts} builds");
        assert_eq!(
            calls
                .try_iter()
                .filter(|a| matches!(a, crate::wire::Action::Log(_)))
                .count(),
            1
        );
        assert!(icon.motion.needs_build(Instant::now(), Some("different")));
    }
}

#[test]
fn both_moving_states_follow_the_flyout_and_failure_tips_follow_the_snapshot() {
    let mut icon = crate::stage::icon();
    icon.motion.frames = Some(IconFrames::new(16, ICON_MOTION.at("tray_fine").i(), day()).unwrap());
    for (running, state) in [(0, "watching"), (1, "recovering")] {
        icon.content.snapshot =
            crate::wire::object([("enabled", true.into()), ("running", running.into())]);
        for hidden in [false, true, false] {
            icon.placement.hidden = hidden;
            icon.refresh(false);
            assert_eq!(icon.motion.state, state);
            assert_eq!(icon.motion.moving, !hidden);
            assert_eq!(icon.motion.pace.is_some(), !hidden);
        }
    }
    for (failed, line) in [(true, "A recovery failed"), (false, "Nothing waiting")] {
        icon.content.snapshot = crate::wire::object([
            ("enabled", true.into()),
            ("failures", 1.into()),
            ("failure_unseen", failed.into()),
        ]);
        icon.refresh(false);
        assert_eq!(icon.unseen(), failed);
        assert_eq!(icon.parts().tooltip(), format!("Codex Auto Resume\n{line}"));
    }
}

#[test]
fn tray_registration_updates_the_shell_with_the_whole_paused_label() {
    use Change::*;
    let mut icon = crate::stage::icon();
    assert_eq!(icon.tray.calls.take(), [Add, Version, Modify]);
    icon.content.snapshot = crate::wire::decode(r#"{"enabled":false}"#);
    icon.refresh(false);
    assert_eq!(icon.last, "Codex Auto Resume\nPaused");
    assert_eq!(icon.tray.calls.take(), [Modify]);
    icon.set_settings(&crate::wire::decode(r#"{"show_tray":false}"#));
    assert_eq!(icon.tray.calls.take(), [Delete]);
}

/// The committed first APNG frame, five 48px cells on the light taskbar.
/// The monitoring timer last ticked at 4368 ms when the strip starts (4400 ms).
#[test]
fn each_icon_pixel_matches_the_kept_strip() {
    if car_brand::OWN_LOOK {
        return;
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../docs/images/icon-motion.png");
    let strip = car_platform::ui::Drawing::new()
        .unwrap()
        .read_png(&path)
        .unwrap();
    assert_eq!((strip.width, strip.height), (360, 72));
    let reference = strip.bytes;
    let mut motion = Motion {
        frames: Some(IconFrames::new(48, ICON_MOTION.at("tray_fine").i(), None).unwrap()),
        moving: true,
        ..Default::default()
    };
    for (column, state) in ["watching", "recovering", "attention", "failed", "idle"]
        .into_iter()
        .enumerate()
    {
        motion.state = state;
        motion.key = None;
        let elapsed = if column == 0 { 4368. } else { 0. };
        let image = motion.pixels(elapsed).unwrap().unwrap().0;
        assert_eq!(image.len(), 48 * 48 * 4);
        for (i, pixel) in image.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 48, i / 48);
            let offset = 4 * ((y + 12) * 360 + column * 72 + x + 12);
            let alpha = u32::from(pixel[3]);
            let mut shown = [0xf3_u8, 0xf0, 0xee, 255];
            for channel in 0..3 {
                let over = u32::from(pixel[channel]) * alpha;
                let under = u32::from(shown[channel]) * (255 - alpha);
                shown[channel] = ((over + under + 127) / 255) as u8;
            }
            assert_eq!(shown, reference[offset..offset + 4], "{state} at {x},{y}");
        }
    }
}
#[test]
fn product_look_tray() {
    let state = Some("recovering");
    let fine = ICON_MOTION.at("tray_fine").i();
    let frames = IconFrames::new(16, fine, None).unwrap();
    let (at, level) = icon_frame(state, 521., false, fine).unwrap();
    let colour =
        icon_level_colour(position_colour(state, at, fine).unwrap(), level as f64).unwrap();
    let expected = Image::new(16, &frames.compose(at, colour).unwrap()).unwrap();
    let mut motion = Motion {
        frames: Some(frames),
        state: "recovering",
        moving: true,
        ..Default::default()
    };
    assert_eq!(motion.pixels(521.).unwrap().unwrap().0, expected.0);
}
