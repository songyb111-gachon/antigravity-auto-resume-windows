//! A change to limited motion can arrive between any two animation beats.
use car_ui::{
    clock::{Clock, Motion},
    controls::pill::Pill,
    theme::{Appearance, Day, Design, Theme},
};
use std::time::Duration;

#[test]
fn the_current_lift_finishes_by_the_next_beat_after_its_cycle() {
    let day = Day::ALL[0];
    let theme = Theme::new(Appearance::Dark, Design::Soft, Some(day));
    for scale in [1., 1.5, 2.] {
        for phase in 0..200 {
            let clock = Clock::new(Motion::All);
            let mut pill = Pill::new("1.0.0", None);
            pill.follow(&clock, &theme, Some(day));
            let start = Duration::from_micros(6_020_000 + 980_000 * phase / 200);
            let mut at = start;
            clock.tick(at);
            let lift = pill.nudge(&clock);
            clock.set_motion(Motion::OnceOnly);
            pill.follow(&clock, &theme, Some(day));
            assert_eq!(pill.nudge(&clock), lift);
            while pill.nudge(&clock) * scale > 0.000001 {
                at += Duration::from_millis(33);
                assert!(at <= Duration::from_millis(7033), "{scale} {phase}");
                clock.tick(at);
            }
            assert!(at - start <= Duration::from_millis(1013));
            clock.tick(start + Duration::from_secs(7));
            assert!(pill.nudge(&clock) * scale < 0.000001, "{scale} {phase}");
        }
    }
}
