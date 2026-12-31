use super::*;
use crate::{clock::Motion, theme::Design};
use car_platform::ui::{
    Point,
    frame::{Grip, Hit, hit},
};
#[test]
fn header_and_snap() {
    // SettingsApp.cs 1389, 1632, 1697-1709 and SoftChrome.cs 663
    for dots in [96, 120, 144, 192, 240] {
        let dpi = Dpi::new(dots);
        for lang in ["en", "ar", "he", "fa"] {
            let card = Pixels::new(0, 0, dpi.pixels(800.), dpi.pixels(76.));
            let h = header(
                card,
                dpi,
                Flow::of(lang),
                [dpi.pixels(20.), dpi.pixels(16.)],
            );
            assert_eq!(h.light.w, dpi.pixels(28.));
            let size = (card.w, card.h);
            let max = h.caption.maximise.unwrap().at;
            assert_eq!(hit((max.x, max.y), size, Grip::Fixed, &h.caption).code(), 9);
            assert_eq!(
                hit((h.headline.x, h.headline.y), size, Grip::Fixed, &h.caption),
                Hit::Caption
            );
            let x = if lang == "en" { card.w - 1 } else { 0 };
            assert_eq!(
                hit((x, 0), size, Grip::Maximised, &h.caption),
                Hit::Button(Button::Close)
            );
            let min = h.caption.minimise.unwrap().at;
            let gap = if lang == "en" {
                min.x - h.headline.x - h.headline.w
            } else {
                h.headline.x - min.x - min.w
            };
            assert_eq!(gap, dpi.pixels(8.));
            assert!(h.detail.y >= min.y + min.h);
        }
    }
}
#[test]
fn colours_and_input() {
    // SoftChrome.cs 428, 1225, 1578-1592, 1722
    for design in Design::ALL {
        for a in [Appearance::Dark, Appearance::Light] {
            let theme = Theme::new(a, design, None);
            let clock = Clock::new(Motion::All);
            let mut b = CaptionButton::new(Button::Maximise, "Max", &theme);
            b.non_client(&clock, Look::Under);
            assert_eq!(b.tip_at(true), None);
            assert_eq!(b.tip_at(false), Some((Duration::from_millis(500), "Max")));
            assert!(!b.face(&clock).well);
            clock.tick(TRANSITION);
            assert!(b.face(&clock).well);
            assert_eq!(b.face(&clock).fill, theme.colour(Token::Inset));
            b.non_client(&clock, Look::Down);
            assert_eq!(b.tip_at(false), None);
            clock.tick(TRANSITION + PRESS);
            assert_eq!(b.face(&clock).line, theme.colour(Token::Line));
            let mut x = CaptionButton::new(Button::Close, "X", &theme);
            let at = Where {
                clock: &clock,
                flow: Flow::default(),
                scale: 1.,
                rect: Rect::new(0., 0., 34., 26.),
            };
            let p = Point::new(1., 1.);
            x.handle(at, Input::Move(p));
            clock.tick(2 * TRANSITION + PRESS);
            assert_eq!(x.face(&clock).fill, theme.colour(Token::Danger));
            x.handle(at, Input::Down(p));
            x.handle(at, Input::Leave);
            assert_eq!(x.handle(at, Input::Up(p)).event, None);
            x.handle(at, Input::Down(p));
            assert_eq!(x.handle(at, Input::Up(p)).event, Some(Button::Close));
            assert!(!x.access().tab_stop);
            assert_eq!(x.said().focus, access::Focus::Never);
            assert!(x.said().can_act());
            x.set_ability(&clock, Ability::Off);
            assert_eq!(x.said().ready, access::Ready::No);
        }
    }
}
#[test]
fn still_and_taskbar() {
    // WindowRender.cs 1633, 1648 and Marks.cs TaskbarMark
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    for corner in [Cut::Own, Cut::Round(8)] {
        let mut p = Picture::of(96, 84, [20, 30, 40, 255]);
        assert!(cut(&mut p, &theme, corner, 96));
        assert_eq!(p.pixel(0, 0)[3], 0);
        assert_eq!(under_glyph(&p, Dpi::PLAIN), Some(Colour::rgb(40, 30, 20)));
    }
    let q = Quiet {
        unseen: true,
        ..Quiet::default()
    };
    let c = Clock::new(Motion::of(q));
    let mut mark = TaskbarMark::default();
    mark.follow(crate::light::State::Monitoring);
    let frame = || mark.0.show(&c, mark::may_move(q, false, Some(48))).unwrap();
    let (first, next) = frame();
    // Marks.cs 819 ticks even when adjacent samples quantise to the same icon.
    let step = next.unwrap();
    let mut changed = false;
    for i in 1..=10 {
        c.tick(step * i);
        let (shown, following) = frame();
        changed |= first != shown;
        assert_eq!(following, Some(step));
    }
    assert!(changed);
}

// SoftChrome.cs 1219-45,1555-69,1616-42,1683-85.
#[test]
fn a_leave_is_not_a_release() {
    let clock = Clock::new(Motion::All);
    let theme = Theme::new(crate::theme::Appearance::Light, Design::Soft, None);
    let mut b = CaptionButton::new(Button::Close, "Close", &theme);
    for target in [Look::Rest, Look::Under] {
        b.non_client(&clock, Look::Down);
        clock.tick(clock.now() + PRESS);
        b.non_client(&clock, target);
        clock.tick(clock.now() + PRESS);
        assert_eq!(b.progress.moves(&clock), target == Look::Rest);
        clock.tick(clock.now() + PRESS);
        assert!(!b.progress.moves(&clock));
    }
    let work = Pixels::new(0, 0, 800, 600);
    for (flow, x) in [(Flow::default(), 100), (Flow::RightToLeft, 44)] {
        assert_eq!(
            tip((100, 80), (40, 16), work, flow, Dpi::PLAIN),
            Pixels::new(x, 100, 56, 32)
        );
    }
    assert_eq!(
        tip((790, 580), (40, 16), work, Flow::default(), Dpi::PLAIN),
        Pixels::new(744, 568, 56, 32)
    );
}

// SoftTheme.cs 1591-99 samples the new scene without restarting a transition.
#[test]
fn scene_follows_paint() {
    let c = Clock::new(Motion::All);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let muted = theme.colour(Token::Muted);
    let p = Picture::of(34, 26, [muted.b, muted.g, muted.r, 255]);
    let mut b = CaptionButton::new(Button::Close, "Close", &theme);
    b.scene(&theme, Some(&p), Dpi::PLAIN);
    assert_ne!(b.face(&c).ink, muted);
    b.non_client(&c, Look::Under);
    c.tick(PRESS);
    b.scene(&theme, None, Dpi::PLAIN);
    c.tick(TRANSITION);
    assert!(!b.progress.moves(&c));
    assert_eq!(b.face(&c).fill, theme.colour(Token::Danger));
}
