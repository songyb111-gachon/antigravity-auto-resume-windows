//! A card and a note that come into view while Settings is on the screen: tests/test_gui_v0623_round_two.py, RevealTests.
use super::*;
use crate::{drawn::Drawn, page::Message};
use car_ui::{clock::TRANSITION, tree::NodeId};
use std::time::Duration;

/// A frame of the window at `ms`, as its loop makes one.
fn frame(
    surface: &mut super::super::Surface<'_>,
    s: &mut super::super::Scene,
    d: &mut Data,
    ms: u64,
) {
    s.clock.tick(Duration::from_millis(ms));
    surface.book.flush(d, 0);
    surface.contents(s, d);
    Drawn::of(
        &mut s.shell.tree,
        &surface.skin,
        &surface.setter,
        &s.clock,
        s.shell.room,
    );
}
fn opacity(s: &super::super::Scene, id: NodeId) -> f32 {
    s.shell.tree.opacity(id, &s.clock)
}
const FADE: u64 = TRANSITION.as_millis() as u64;

#[test]
fn customs_card_fades_in_when_it_is_chosen_and_stands_when_its_section_is_opened() {
    for motion in [Motion::All, Motion::Nothing] {
        with_settings_scene(|surface, s, d| {
            s.clock.set_motion(motion);
            d.select_section("continuation");
            ready(surface, s, d);
            frame(surface, s, d, 0);
            assert!(s.shell.nodes.id("custom.card").is_none());
            surface.book.send(Message::Press("choice.style.custom"), d);
            frame(surface, s, d, 1000);
            let card = s.shell.nodes.id("custom.card").unwrap();
            let moves = motion == Motion::All;
            assert_eq!(opacity(s, card), if moves { 0. } else { 1. });
            frame(surface, s, d, 1000 + FADE / 2);
            assert_eq!(opacity(s, card) < 1., moves);
            frame(surface, s, d, 1000 + FADE);
            assert_eq!(opacity(s, card), 1.);
            // Another section and back: it is built with its section.
            for (section, ms) in [("general", 2000), ("continuation", 3000)] {
                d.select_section(section);
                frame(surface, s, d, ms);
            }
            let card = s.shell.nodes.id("custom.card").unwrap();
            assert_eq!(opacity(s, card), 1.);
        })
    }
}

#[test]
fn the_warning_of_high_limits_fades_in_when_a_limit_is_raised_and_stands_when_built() {
    with_settings_scene(|surface, s, d| {
        s.clock.set_motion(Motion::All);
        d.select_section("advanced");
        ready(surface, s, d);
        frame(surface, s, d, 0);
        let note = s.shell.nodes.id("warn.high_limits").unwrap();
        let shown = |s: &super::super::Scene| {
            let mut found = false;
            s.shell.tree.walk(|n| found |= n.id == note);
            found
        };
        assert!(!shown(s));
        let mut raise = |s: &mut super::super::Scene, up: bool, times: usize, ms| {
            let id = s.shell.nodes.id("setting.max_chain_continuations").unwrap();
            s.shell.nodes.focused = Some(id);
            s.router.focus = Some(id);
            for _ in 0..times {
                for down in [true, false] {
                    let key = car_platform::ui::window::Key {
                        code: if up { 38 } else { 40 },
                        held: Default::default(),
                        down,
                        again: false,
                    };
                    let key = car_platform::ui::window::Event::Key(key);
                    surface.route(s, d, &key, Some("setting.max_chain_continuations"));
                }
            }
            frame(surface, s, d, ms);
        };
        raise(s, true, 100, 1000);
        assert!(shown(s));
        assert_eq!(opacity(s, note), 0.);
        raise(s, true, 0, 1000 + FADE / 2);
        let half = opacity(s, note);
        assert!(half > 0. && half < 1.);
        raise(s, true, 0, 1000 + FADE);
        assert_eq!(opacity(s, note), 1.);
        raise(s, false, 100, 2000);
        assert!(!shown(s));
        raise(s, true, 100, 3000);
        assert_eq!(opacity(s, note), 0.);
    })
}
