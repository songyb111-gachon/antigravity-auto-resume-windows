use super::*;
#[test]
fn first_hour_battery_saver_controls_motion() {
    let mut q = Quiet::default();
    let c = Clock::new(Motion::All);
    for on in [true, false] {
        battery(&mut q, &c, on);
        assert_eq!(
            c.motion(),
            Motion::of(Quiet {
                battery_saver: on,
                ..Quiet::default()
            })
        );
    }
}

#[test]
fn first_hour_contrast_palette_is_part_of_drawn_look() {
    use car_ui::theme::{Design, SystemColours};
    use ui::Colour;
    let black = Colour::rgb(0, 0, 0);
    let white = Colour::rgb(255, 255, 255);
    let theme = |highlight| {
        Theme::new(
            Appearance::Contrast(SystemColours {
                window: black,
                window_text: white,
                window_frame: white,
                control: black,
                grey_text: white,
                highlight,
                highlight_text: black,
            }),
            Design::Soft,
            None,
        )
    };
    let mut f = Follow::new(
        &Request::default(),
        &theme(white),
        Pixels::new(0, 0, 800, 420),
        &Data::new(),
    );
    f.remember(&Map::new(), false, &theme(white));
    assert!(!f.needed());
    f.remember(&Map::new(), false, &theme(Colour::rgb(255, 255, 0)));
    assert!(f.needed());
}

#[test]
fn first_hour_monitor_change_rechecks_text_fit() {
    use car_ui::theme::Design;
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let mut f = Follow::new(
        &Request::default(),
        &theme,
        Pixels::new(0, 0, 2000, 1400),
        &Data::new(),
    );
    let new = TextSize::new(225.)
        .fitting((960., 540.), (816., 599.))
        .factor();
    assert!(new < 2.25);
    f.monitor_scale(Dpi::new(192), 2.25, new);
    f.edits(true);
    assert!(f.deferred_note());
    f.edits(false);
    assert!(f.needed());
    assert!(!f.needed());
}

#[test]
fn maximised_reopen_follows_the_current_monitor() {
    let theme = Theme::new(Appearance::Light, car_ui::theme::Design::Soft, None);
    let old = Pixels::new(100, 100, 2000, 1400);
    let make = |whole, first| Monitor {
        whole,
        work: whole,
        first,
        dpi: Dpi::new(if first { 96 } else { 192 }),
    };
    let a = make(Pixels::new(0, 0, 3840, 2160), true);
    let b = make(Pixels::new(-1280, 0, 1280, 720), false);
    let screens = Screens(vec![a, b]);
    let mut f = Follow::new(&Request::default(), &theme, old, &Data::new());
    f.next.maximized = true;
    f.anchor(&screens, a.whole);
    assert_eq!(f.next.bounds, Some(old));
    f.monitor_scale(b.dpi, 2.25, 1.);
    assert!(f.needed());
    f.anchor(&screens, b.whole);
    assert_eq!(screens.of(f.next.bounds.unwrap()), Some(&b));
    assert!(f.next.maximized);
}
