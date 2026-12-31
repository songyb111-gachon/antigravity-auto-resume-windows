use super::*;
use crate::stage;
use car_ui::{clock::Motion, theme::Appearance};

fn notice() -> Value {
    decode(
        r#"{"title":"Example","view":{"product":"Example","status":"waiting","locale":"en","title":"Waiting","line":"Example","actions":[]}}"#,
    )
}
fn scene(plan: &Plan) -> bool {
    plan.items.iter().any(|v| text(v, "kind") == "scene")
}
#[test]
fn ledger_day_only_in_live_soft_surfaces() {
    stage::DAY.set((2026, 12, 25));
    let mut icon = stage::icon();
    let screen = Screen::read(&icon).unwrap();
    let vm = get(&notice(), "view").clone();
    for (design, hc, expected) in [
        ("soft", false, true),
        ("classic", false, false),
        ("soft", true, false),
    ] {
        stage::CONTRAST.set(hc);
        set(&mut icon.content.settings, "design", design);
        let (canvas, plan, _) = Card::prepare(&vm, screen, &icon, "").unwrap();
        assert_eq!(scene(&plan), expected, "{design} {hc}");
        let fixed = super::plan(&layout(&vm, 1., &canvas).unwrap()).unwrap();
        assert!(!scene(&fixed));
    }
}

#[test]
fn ledger_card_light_and_cut_shadow() {
    let icon = stage::icon();
    let clock = Clock::new(Motion::All);
    let mut card = Card::new(&notice(), Screen::read(&icon).unwrap(), &icon, 0.).unwrap();
    card.redraw(&clock).unwrap();
    let pic = card.picture.as_mut().unwrap();
    let layers = &mut pic.layers;
    let theme = card.canvas.skin.theme();
    assert_eq!(theme.appearance(), Appearance::Dark);
    let mut sample = |age, held| {
        let moving = pic
            .halo
            .draw(&mut layers.body, theme, Duration::from_millis(age), held);
        (moving, layers.body.bytes().to_vec())
    };
    let (moves, a) = sample(0, false);
    let (_, b) = sample(900, false);
    assert!(moves && a != b);
    let (moves, a) = sample(0, true);
    let (_, b) = sample(900, true);
    assert!(!moves && a == b);
    let (w, h) = layers.body.size();
    let pad = layers.pad;
    assert!(pad > 0);
    for alpha in [1., 0.35] {
        let frame = model::Frame {
            alpha,
            ..model::SETTLED
        };
        layers
            .compose(&card.canvas, &clock, &card.plan, frame)
            .unwrap();
        let (mut body, mut cut) = layers.split(1.).unwrap();
        let (stride, _) = cut.size();
        let shadow = cut.bytes();
        assert!(
            shadow
                .as_chunks::<4>()
                .0
                .iter()
                .take((stride * pad) as usize)
                .any(|p| p[3] > 0)
        );
        let joined = layers.joined.bytes();
        let mut count = 0;
        for (i, p) in body.bytes().as_chunks::<4>().0.iter().enumerate() {
            if p[3] != 255 {
                continue;
            }
            let (x, y) = (i as i32 % w, i as i32 / w);
            let index = (((y + pad) * stride + x + pad) * 4) as usize;
            assert_eq!(&shadow[index..index + 4], &[0; 4]);
            assert_eq!(&joined[index..index + 4], p);
            count += 1;
        }
        assert!(count > w * h / 2)
    }
    let released = card.layer.release_check();
    drop(card);
    released();
}
#[test]
fn ledger_popup_lone_omits_just_the_shadow() {
    let canvas = Canvas::fixed("en", Appearance::Dark, Design::Soft, 1., "", None).unwrap();
    let clock = Clock::new(Motion::Nothing);
    let plan = Plan {
        scale: 1.,
        size: [220, 160],
        card: [40, 40, 180, 120],
        items: vec![],
        targets: vec![],
        rtl: false,
    };
    let render = |lone| {
        let frame = Frame {
            lone,
            ui: &Interaction::default(),
            motion: &MotionState::default(),
            scene_ms: 0.,
            sweep: None,
            locale: "en",
        };
        canvas
            .paint(&plan, &clock, |p| frame.paint(&canvas, &plan, p))
            .unwrap()
            .bytes()
            .to_vec()
    };
    let live = render(false);
    let still = render(true);
    let bounds = pixels(plan.card);
    let shadows = model::float_shadows(Some("dark"), Some("soft")).unwrap();
    let mut outer = canvas
        .paint(&plan, &clock, |p| {
            crate::layers::shade(&canvas, p, bounds, &shadows)
        })
        .unwrap();
    let mut visible = false;
    for (i, p) in outer.bytes().as_chunks::<4>().0.iter().enumerate() {
        let x = i % 220;
        let y = i / 220;
        let j = 4 * i;
        if !(39..=180).contains(&x) || !(39..=120).contains(&y) {
            assert_eq!(still[j + 3], 0);
            assert_eq!(&live[j..j + 4], p);
            visible |= p[3] > 0;
        } else if (50..170).contains(&x) && (50..110).contains(&y) {
            assert_eq!(&live[j..j + 4], &still[j..j + 4]);
        }
    }
    assert!(visible);
}

fn standing_card() -> Slot<Card> {
    let icon = stage::icon();
    let mut v = notice();
    let mut view = get(&v, "view").clone();
    set(&mut view, "click", "face");
    set(&mut v, "view", view);
    let card = Card::new(&v, Screen::read(&icon).unwrap(), &icon, 0.).unwrap();
    let mut slot = Slot::new(card, (300, 100), &v, 0., false, 6000.);
    slot.motion.move_to(0., vec![0, 0], 0.);
    slot
}

#[test]
fn leaving_cancels_the_card_body_press() {
    let (actions, _) = stage::actions();
    let mut slot = standing_card();
    let press = |down| Input::Button {
        right: false,
        point: (100, 70),
        down,
    };
    slot.body
        .layer
        .events
        .borrow_mut()
        .extend([press(true), Input::Leave, press(false)]);
    slot.messages(&actions, 1.);
    assert!(!slot.seen);
    slot.body
        .layer
        .events
        .borrow_mut()
        .extend([press(true), press(false)]);
    slot.messages(&actions, 2.);
    assert!(slot.seen);
}
#[test]
fn an_open_card_tracks_changes_in_motion() {
    let clock = Clock::new(Motion::All);
    let mut slot = standing_card();
    for motion in [Motion::All, Motion::OnceOnly, Motion::Nothing, Motion::All] {
        clock.set_motion(motion);
        slot.present(&clock, 500.).unwrap();
        assert_eq!(slot.motion.reduced, motion != Motion::All);
        assert_eq!(slot.body.breath, motion == Motion::All);
    }
}

impl Card {
    pub(crate) fn pending_for_test(&mut self, rx: std::sync::mpsc::Receiver<Value>) {
        self.reply = Some(rx);
    }
    pub(crate) fn failed_for_test(&self) -> bool {
        text(&self.vm, "line") == text(&stage::catalog("en"), "action.failed")
    }
}

#[test]
fn a_refused_card_stop_remains_available_for_retry() {
    let (actions, _rx) = stage::actions();
    let mut slot = standing_card();
    let stop = Action::NoticeAction("codex-auto-resume:power-stop?n=aaaaaaaaaaaaaaaa".into());
    slot.clicked(&actions, 10., Some(stop));
    assert!(!slot.motion.is_final);
    let start = std::time::Instant::now();
    while text(&slot.body.vm, "line") == "Example" {
        slot.messages(&actions, 11.);
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    assert_eq!(
        text(&slot.body.vm, "line"),
        text(&stage::catalog("en"), "action.failed")
    );
    assert!(!slot.motion.is_final);
}

#[test]
fn a_presentation_starting_while_a_card_waits_suppresses_its_first_frame() {
    let mut slot = standing_card();
    stage::presence::ALLOWED.set(false);
    assert!(slot.present(&Clock::new(Motion::All), 500.).is_err());
    assert!(slot.body.layer.frames.borrow().is_empty());
    assert!(!slot.seen);
}

#[test]
fn a_worker_that_never_started_leaves_the_cancel_button_on_screen() {
    let mut slot = standing_card();
    let (actions, rx) = stage::actions();
    let (send, answer) = std::sync::mpsc::channel();
    slot.body.reply = Some(answer);
    drop(send);
    assert!(slot.messages(&actions, 10.));
    assert_eq!(
        text(&slot.body.vm, "line"),
        text(&stage::catalog("en"), "action.failed")
    );
    assert!(!slot.motion.is_final);
    let cancel = Action::NoticeAction(format!("codex-auto-resume:cancel?i={}", "a".repeat(64)));
    slot.clicked(&actions, 11., Some(cancel.clone()));
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), cancel);
}

#[test]
fn presence_changes_after_a_partial_frame() {
    let mut slot = standing_card();
    let clock = Clock::new(Motion::All);
    slot.present(&clock, 60.).unwrap();
    assert!(slot.body.last.is_some_and(|k| k.2 > 0) && !slot.seen);
    stage::presence::ALLOWED.set(false);
    assert!(slot.present(&clock, 500.).is_err());
    assert!(!slot.seen);
}

// The cut must change only pixels fully covered by the card, even partway through a fade.
#[test]
fn every_card_look_preserves_the_shadow_outside_the_opaque_body() {
    let clock = Clock::new(Motion::All);
    for theme in ["light", "dark"] {
        for (design, contrast) in [
            ("soft", false),
            ("classic", false),
            ("plain", false),
            ("plain", true),
        ] {
            let mut icon = stage::icon();
            set(&mut icon.content.settings, "theme", theme);
            set(&mut icon.content.settings, "design", design);
            stage::CONTRAST.set(contrast);
            let mut card = Card::new(&notice(), Screen::read(&icon).unwrap(), &icon, 0.).unwrap();
            card.redraw(&clock).unwrap();
            let layers = &mut card.picture.as_mut().unwrap().layers;
            let (w, h) = layers.body.size();
            let pad = layers.pad;
            let shadows = model::float_shadows(Some(theme), Some(design)).unwrap();
            let shadowless = contrast || shadows.is_empty();
            assert_eq!(pad == 0, shadowless, "{theme} {design} {contrast}");
            for alpha in [1., 0.35] {
                let frame = model::Frame {
                    alpha,
                    ..model::SETTLED
                };
                layers
                    .compose(&card.canvas, &clock, &card.plan, frame)
                    .unwrap();
                let mut expected = layers.uncut_for_test();
                let (mut body, mut cut) = layers.split(1.).unwrap();
                assert_eq!(cut.size(), (w + 2 * pad, h + 2 * pad));
                let stride = cut.size().0;
                let mut count = 0;
                let joined = layers.joined.bytes();
                for (i, p) in body.bytes().as_chunks::<4>().0.iter().enumerate() {
                    if p[3] == 255 {
                        let x = i as i32 % w + pad;
                        let y = i as i32 / w + pad;
                        let at = ((y * stride + x) * 4) as usize;
                        expected[at..at + 4].fill(0);
                        assert_eq!(&joined[at..at + 4], p);
                        count += 1;
                    }
                }
                assert!(count * 10 > w * h * 9, "{theme} {design}");
                assert_eq!(expected.iter().any(|b| *b != 0), !shadowless);
                assert!(cut.bytes() == expected, "{theme} {design} {alpha}");
            }
            stage::CONTRAST.set(false);
        }
    }
}

#[test]
fn notification_text_fits_half_the_work_area_above_the_dpi_floor() {
    let fit = |w: i32, h: i32, dpi, text| {
        super::Screen {
            work: [-w, 0, 0, h],
            whole: [-w, 0, 0, h],
            anchor: None,
            dpi,
        }
        .scale(text)
    };
    assert_eq!(fit(3840, 2100, 96., 2.25), 2.25);
    assert_eq!(fit(3840, 2100, 96., 1.), 1.);
    assert_eq!(fit(1280, 720, 96., 2.25), 1.5);
    assert_eq!(fit(1280, 720, 192., 2.25), 2.);
    assert_eq!(fit(0, 0, 96., 2.25), 1.);
    let w = car_surface::notice_card::card_width() as i32;
    assert_eq!(fit(3 * w, 2100, 96., 2.25), 1.5);
}
