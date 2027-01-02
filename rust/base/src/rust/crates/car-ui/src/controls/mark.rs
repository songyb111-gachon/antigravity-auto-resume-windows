//! The status light as the taskbar's button shows it (Marks.cs `TaskbarMark`, `MarkFrames`): the notification-area
//! icon's own frames and rhythms, on the window's big icon while the window is open. What to show and when next is said
//! here; `car_platform::ui::taskbar` shows it.

use std::time::Duration;

use car_brand::make_brand::MARK_SIZES;
use car_brand::tray_motion::{
    ICON_FOR_LIGHT, IconFrames, icon_frame, icon_frame_ms, icon_head_colour, icon_level_colour,
    icon_motion_allowed, position_colour,
};

use crate::clock::{Clock, Quiet};
use crate::light::State;

/// What the button shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// The window's own icon: the mark as it is drawn, its head at rest in its own colour.
    Own,
    Frame {
        position: i64,
        head: [i64; 3],
    },
}

impl Shown {
    /// A name of its own for each picture: nought for the window's icon.
    pub fn key(self) -> u64 {
        match self {
            Shown::Own => 0,
            Shown::Frame { position, head } => {
                let colour = head.iter().fold(0, |all, part| all << 8 | *part as u64);
                (position as u64 + 1) << 24 | colour
            }
        }
    }
}

/// The state's name of the icon.
fn icon_state(state: State) -> &'static str {
    ICON_FOR_LIGHT.at(state.name()).s()
}

/// The frames of one size, made once while they are wanted.
#[derive(Debug)]
struct Made {
    size: i64,
    look: Option<String>,
    frames: IconFrames,
}

#[derive(Debug, Default)]
pub struct Mark {
    state: Option<&'static str>,
    made: Option<Made>,
}

/// Whether the mark may move. It moves in the taskbar while its window is covered or minimised, so only a window that is
/// not there at all (`gone`: hidden, or without a button) holds it still, not [`Quiet::unseen`].
pub fn may_move(quiet: Quiet, gone: bool, size: Option<u32>) -> bool {
    icon_motion_allowed(
        quiet.reduced || quiet.animations_off,
        quiet.contrast,
        quiet.battery_saver,
        quiet.locked,
        gone,
        size.is_some_and(has_frames),
    )
}

/// Whether there are frames of this size. From 350 % on the window's icon is larger than any, and stays as it is.
pub fn has_frames(size: u32) -> bool {
    MARK_SIZES.contains(&i64::from(size))
}

impl Mark {
    /// The light says `state` now. The same icon again changes nothing: a breath goes on.
    pub fn follow(&mut self, state: State) -> bool {
        let next = Some(icon_state(state));
        let turned = next != self.state;
        self.state = next;
        turned
    }

    /// What the button shows now, and how long until it is something else, if it will be. None before it was told a state.
    pub fn show(&self, clock: &Clock, moves: bool) -> Option<(Shown, Option<Duration>)> {
        let state = Some(self.state?);
        let now = clock.now().as_secs_f64() * 1000.0;
        // The rhythms' own table has no zero in it, which is all these can fail of.
        let (position, level) = icon_frame(state, now, !moves, 1).ok()?;
        let head =
            icon_level_colour(position_colour(state, position, 1).ok()?, level as f64).ok()?;
        let next = icon_frame_ms(state, now, !moves, 1).ok()?;
        let next = next.map(|ms| Duration::from_millis(ms.max(1) as u64));
        let own = position == 0 && Ok(head) == icon_head_colour(Some("watching"));
        let shown = if own {
            Shown::Own
        } else {
            Shown::Frame { position, head }
        };
        Some((shown, next))
    }

    /// The pixels of a frame, `size` by `size`, blue first, not premultiplied; `look` is the special day's mark. None for
    /// a size there are no frames of, and for the window's own icon.
    pub fn pixels(&mut self, shown: Shown, size: u32, look: Option<&str>) -> Option<Vec<u8>> {
        let Shown::Frame { position, head } = shown else {
            return None;
        };
        if !has_frames(size) {
            return None;
        }
        let size = i64::from(size);
        let there = |made: &Made| made.size == size && made.look.as_deref() == look;
        if !self.made.as_ref().is_some_and(there) {
            self.made = Some(Made {
                size,
                look: look.map(str::to_owned),
                frames: IconFrames::new(size, 1, look).ok()?,
            });
        }
        self.made.as_ref()?.frames.compose(position, head).ok()
    }

    /// Lets go of the frames: the window is hidden.
    pub fn forget(&mut self) {
        self.made = None;
    }
}

/// The window's own icon on a special day, at any size.
pub fn day_icon(size: u32, look: &str) -> Option<Vec<u8>> {
    let head = icon_head_colour(Some("watching")).ok()?;
    let frames = IconFrames::new(i64::from(size), 1, Some(look)).ok()?;
    frames.compose(0, head).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Motion;

    #[test]
    fn it_moves_only_where_it_may() {
        let calm = Quiet::default();
        assert!(may_move(calm, false, Some(48)));
        let covered = Quiet {
            unseen: true,
            ..calm
        };
        assert!(may_move(covered, false, Some(48)), "the taskbar is seen");
        let each: [fn(&mut Quiet); 5] = [
            |quiet| quiet.reduced = true,
            |quiet| quiet.animations_off = true,
            |quiet| quiet.contrast = true,
            |quiet| quiet.battery_saver = true,
            |quiet| quiet.locked = true,
        ];
        for hold in each {
            let mut quiet = calm;
            hold(&mut quiet);
            assert!(!may_move(quiet, false, Some(48)), "{quiet:?}");
        }
        assert!(!may_move(calm, true, Some(48)));
        assert!(!may_move(calm, false, None));
        assert!(!may_move(calm, false, Some(128)));
    }

    #[test]
    fn each_state_of_the_light_has_its_icon() {
        // The state, what shows at rest, and whether it goes on moving.
        for (state, own, moves) in [
            (State::Monitoring, true, true),
            (State::Waiting, true, true),
            (State::Checking, true, true),
            (State::Recovering, true, true),
            (State::Attention, false, true),
            (State::Failed, false, true),
            (State::Paused, false, false),
            (State::Idle, false, false),
        ] {
            let clock = Clock::new(Motion::All);
            let mut mark = Mark::default();
            assert_eq!(mark.show(&clock, true), None);
            assert!(mark.follow(state));
            assert!(!mark.follow(state));
            let (still, next) = mark.show(&clock, false).unwrap();
            assert_eq!((still == Shown::Own, next), (own, None), "{state:?}");
            assert_eq!(mark.show(&clock, true).unwrap().1.is_some(), moves);
        }
        let mut mark = Mark::default();
        mark.follow(State::Monitoring);
        assert!(!mark.follow(State::Checking), "one icon, one breath");
    }

    #[test]
    fn a_frame_is_the_notification_areas_own() {
        let clock = Clock::new(Motion::All);
        let mut mark = Mark::default();
        mark.follow(State::Failed);
        clock.tick(Duration::from_millis(700));
        let (shown, _) = mark.show(&clock, true).unwrap();
        let Shown::Frame { position, head } = shown else {
            panic!("a failed light is no window's icon")
        };
        let own = IconFrames::new(48, 1, None).unwrap();
        let pixels = mark.pixels(shown, 48, None);
        assert_eq!(pixels, Some(own.compose(position, head).unwrap()));
        assert_eq!(mark.pixels(shown, 128, None), None);
        assert_eq!(mark.pixels(Shown::Own, 48, None), None);
        assert!(mark.made.is_some());
        mark.forget();
        assert!(mark.made.is_none());
        let day = mark.pixels(shown, 48, Some("christmas"));
        assert!(day.is_some() && day != pixels);
        assert_eq!(
            day_icon(24, "christmas").map(|all| all.len()),
            Some(24 * 24 * 4)
        );
    }

    #[test]
    fn a_change_of_day_replaces_the_body_and_preserves_the_head() {
        let mut mark = Mark::default();
        let head = [10, 200, 90];
        for size in MARK_SIZES {
            for look in crate::theme::Day::ALL
                .map(|day| Some(day.name()))
                .into_iter()
                .chain([None])
            {
                let tray = IconFrames::new(size, 1, look).unwrap();
                for position in [0, 1] {
                    let shown = Shown::Frame { position, head };
                    assert!(
                        mark.pixels(shown, size as u32, look).unwrap()
                            == tray.compose(position, head).unwrap(),
                        "{size} {look:?} {position}"
                    );
                }
                if let Some(name) = look {
                    let resting = icon_head_colour(Some("watching")).unwrap();
                    assert!(
                        day_icon(size as u32, name).unwrap() == tray.compose(0, resting).unwrap(),
                        "{size} {name}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_picture_has_a_key_of_its_own() {
        let frame = |position, head| Shown::Frame { position, head }.key();
        assert_eq!(Shown::Own.key(), 0);
        assert_ne!(frame(0, [0, 0, 0]), 0);
        assert_ne!(frame(1, [0, 0, 0]), frame(0, [1, 0, 0]));
        assert_ne!(frame(2, [255, 1, 9]), frame(2, [255, 9, 1]));
    }

    #[test]
    fn every_supported_size_matches_the_trays_pixels_at_each_position() {
        if car_brand::OWN_LOOK {
            return;
        }
        // TrayTests holds these hashes to the notification icon independently.
        let colours = [
            [79, 224, 245],
            [148, 163, 184],
            [224, 155, 87],
            [242, 135, 124],
            [0, 0, 0],
            [201, 7, 99],
        ];
        let mut mark = Mark::default();
        for (size, expected) in [
            (
                32,
                "a19e4836a6caf3025405af93f454379272afd4bd613d408089e130e64ef6a7eb",
            ),
            (
                40,
                "96f9a05b1c385e708b8f6ee146ead45b246ddbc754a240b469d3cd88b52456d4",
            ),
            (
                48,
                "bc2b4e7b6413ead05be681ab04fcac1d64a88bc7e4c7ba7a164668fc53498b97",
            ),
            (
                64,
                "77e20fd5fd2be3661d934f6789cef95804004643de552941e5dfcd828231d6f5",
            ),
        ] {
            let mut bytes = Vec::new();
            for position in 0..car_brand::tray_motion::ICON_MOTION.at("positions").i() {
                for head in colours {
                    let frame = Shown::Frame { position, head };
                    bytes.extend(mark.pixels(frame, size, None).unwrap());
                }
            }
            assert_eq!(car_platform::paths::sha256_hex(&bytes), expected, "{size}");
        }
        for size in [16, 24, 56, 72] {
            let frame = Shown::Frame {
                position: 0,
                head: colours[0],
            };
            assert!(mark.pixels(frame, size, None).is_none());
        }
    }
}

#[test]
fn product_look_taskbar() {
    let mut mark = Mark::default();
    mark.follow(State::Recovering);
    let clock = Clock::at_moment(Duration::from_millis(700));
    let (shown, _) = mark.show(&clock, true).unwrap();
    let Shown::Frame { position, head } = shown else {
        panic!("no moving frame")
    };
    assert_eq!(
        head,
        position_colour(Some("recovering"), position, 1).unwrap()
    );
}
