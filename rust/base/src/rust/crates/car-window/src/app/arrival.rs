//! SettingsApp.LightRead and VersionPressed, Dashboard.AsideLabel.
use super::*;
use crate::{
    bridge::Call,
    day::{self, Burst},
    display::{number, object},
    hero::word,
};
use car_surface::wire::Reply;
use car_ui::light::State;
#[cfg(test)]
mod aside;
const DELAY: u64 = 850;
const HOLD: u64 = 4150;
const IN: u64 = 450;
const OUT: u64 = 400;
const GAP: u64 = 1800;

fn fade(elapsed: f64, duration: u64, scale: f32) -> Option<(f64, f32)> {
    if elapsed >= duration as f64 {
        return None;
    }
    let share = car_brand::motion::ease((elapsed / duration as f64).max(0.));
    let rise = (5. * scale).round_ties_even();
    Some((
        share,
        (rise * (1. - share as f32)).round_ties_even() / scale,
    ))
}
/// Also the render job's explicit sweep time.
pub fn arrive(ms: f64, scale: f32) -> Option<(f64, f32)> {
    if ms < 0. {
        None
    } else {
        fade(ms - DELAY as f64, OUT, scale)
    }
}
fn turns_on(old: State, new: State) -> bool {
    matches!(old, State::Idle | State::Paused)
        && matches!(
            new,
            State::Monitoring | State::Waiting | State::Checking | State::Recovering
        )
}
#[derive(Default)]
struct Presses {
    last: Option<u64>,
    n: u8,
    serial: u64,
    until: u64,
    kind: Option<u8>,
}
impl Presses {
    fn press(&mut self, ms: u64) -> Option<u8> {
        if ms < self.until {
            return None;
        }
        self.serial += 1;
        if self.last.is_none_or(|at| ms.saturating_sub(at) > GAP) {
            self.n = 0
        }
        self.last = Some(ms);
        self.n += 1;
        let pressed = self.n;
        if self.n == 6 {
            self.n = 0
        }
        Some(pressed)
    }
    fn pick(&mut self, seed: u32) -> u8 {
        let kind = match self.kind {
            None => (seed % 3) as u8,
            Some(old) => (old + 1 + (seed % 2) as u8) % 3,
        };
        self.kind = Some(kind);
        kind
    }
}
pub(super) struct Arrival {
    open: bool,
    previous: Option<State>,
    pressed: Presses,
    start: Option<u64>,
    aside: Option<(u64, String)>,
    count_after: u64,
}
fn sweep(s: &mut Scene) -> bool {
    let mut active = false;
    s.shell.tree.change::<Spoken<Light>>(s.shell.light, |l| {
        let update = l.0.sweep(&s.clock);
        active = l.0.sweeps(&s.clock);
        update
    });
    active
}
impl Arrival {
    pub(super) fn new(generation: u8) -> Self {
        Self {
            open: generation == 0,
            previous: None,
            pressed: Presses::default(),
            start: None,
            aside: None,
            count_after: 0,
        }
    }
    pub(super) fn press(&mut self, s: &mut Scene, surface: &Surface<'_>, data: &mut Data) {
        let ms = s.clock.now().as_millis() as u64;
        let Some(n @ (1 | 6)) = self.pressed.press(ms) else {
            return;
        };
        let theme = surface.skin.theme();
        let day = surface.egg_day;
        let burst = |s: &Scene, kind| {
            s.clock.motion() != Motion::Nothing
                && !theme.is_contrast()
                && s.shell
                    .pill
                    .is_some_and(|id| day::start(kind, &s.clock, s.shell.tree.rect(id)))
        };
        let said = |k: &str| word(surface.locale, k);
        self.start = None;
        let (moving, key) = if n == 1 {
            (
                sweep(s),
                day.map_or_else(
                    || "status.aside".to_owned(),
                    |d| format!("status.aside_day_{}", d.name()),
                ),
            )
        } else {
            self.aside = None;
            s.shell
                .tree
                .change::<Spoken<Light>>(s.shell.light, |l| l.0.stop_sweep(&s.clock));
            if let Some(d) = day {
                (
                    burst(s, Burst::Day(d)),
                    format!("status.aside_egg_{}", d.name()),
                )
            } else {
                match self.pressed.pick(s.clock.now().subsec_micros()) {
                    0 => {
                        let mut moving = false;
                        s.shell.tree.change::<Spoken<Light>>(s.shell.light, |l| {
                            let change = l.0.colours(&s.clock, theme);
                            moving = change.is_some();
                            change
                        });
                        (moving, "status.aside_colours".into())
                    }
                    1 => {
                        let mut c = Call::read("statistics");
                        c.argument = "{}".into();
                        data.submit(Read::Recovered(self.pressed.serial), c);
                        (sweep(s), String::new())
                    }
                    _ => (burst(s, Burst::Confetti), "status.aside_confetti".into()),
                }
            }
        };
        let begin = ms + if moving { DELAY } else { 0 };
        if n == 6 {
            self.pressed.until = begin + HOLD + OUT
        }
        if key.is_empty() {
            self.count_after = begin;
            return;
        }
        let text = said(&key);
        self.aside = Some((
            begin,
            if text.is_empty() {
                said("status.aside")
            } else {
                text
            },
        ));
    }
    pub(super) fn count(&mut self, locale: &str, id: u64, a: Answer, now: Duration) {
        if self.pressed.serial != id {
            return;
        }
        let n = match a {
            Ok(Reply::Ok(m)) => object(&m, "result")
                .and_then(|r| object(r, "outcomes"))
                .map_or(0, |o| number(o, "recovered") as i64),
            _ => -1,
        };
        let key = match n {
            ..0 => "status.aside",
            0 => "status.aside_count_none",
            1 => "status.aside_count_one",
            _ => "status.aside_count_many",
        };
        let text = word(locale, key).replace("{n}", &car_words::l10n::embedded(&n.into(), locale));
        self.aside = Some((self.count_after.max(now.as_millis() as u64), text))
    }
    pub(super) fn update(
        &mut self,
        s: &mut Scene,
        surface: &Surface<'_>,
        data: &Data,
        visible: bool,
    ) -> Option<Duration> {
        let ms = s.clock.now().as_millis() as u64;
        if data.status.is_some() && !data.start_hold && data.settings_error.is_none() {
            let state = Hero::status(surface.locale, data, data.now).light;
            let play = self
                .previous
                .replace(state)
                .map_or(self.open, |old| turns_on(old, state));
            if play
                && visible
                && s.shell
                    .tree
                    .get::<Spoken<Light>>(s.shell.light)
                    .is_some_and(|l| !l.0.sweeps(&s.clock))
                && sweep(s)
                && self.aside.is_none()
            {
                self.start = Some(ms)
            }
        } else if !data.snapshot_wait && data.status.is_none() && self.previous.is_some() {
            self.previous = Some(State::Idle)
        }
        if !visible {
            s.shell
                .tree
                .change::<Spoken<Light>>(s.shell.light, |l| l.0.stop_sweep(&s.clock));
            self.start = None;
        }
        let motion = visible && s.clock.motion() != Motion::Nothing;
        let scale = s.shell.room.scale;
        let mut words = &s.hero.detail;
        let mut ended = false;
        let mut delay = None;
        let mut ink = None;
        if let Some((from, text)) = &self.aside {
            if ms < *from {
                delay = Some(*from - ms)
            } else if ms < from + HOLD {
                words = text;
                if motion {
                    ink = fade((ms - from) as f64, IN, scale)
                }
                delay = Some(from + HOLD - ms)
            } else {
                if motion {
                    ink = fade((ms - from - HOLD) as f64, OUT, scale)
                }
                if ink.is_none() {
                    ended = true
                }
            }
        } else if let Some(start) = self.start {
            if motion {
                ink = arrive(ms.saturating_sub(start) as f64, scale)
            }
            if ink.is_none() {
                self.start = None
            }
        }
        s.shell.tree.change::<Label>(s.shell.labels[1], |l| {
            let text = l.set_text(words);
            l.arrival(ink).or(text)
        });
        if ended {
            self.aside = None
        }
        if ink.is_some() {
            delay = Some(16)
        }
        delay.map(Duration::from_millis)
    }
}
#[test]
fn the_opening_detail_and_only_a_watching_light_arrive() {
    assert_eq!(arrive(-1., 1.), None);
    assert_eq!(arrive(850., 2.), Some((0., 5.)));
    assert_eq!(arrive(1250., 1.), None);
    for from in State::ALL {
        for to in State::ALL {
            assert_eq!(
                turns_on(from, to),
                matches!(from, State::Paused | State::Idle)
                    && matches!(
                        to,
                        State::Monitoring | State::Waiting | State::Checking | State::Recovering
                    ),
                "{from:?} -> {to:?}"
            )
        }
    }
}
#[test]
fn the_sixth_press_holds_the_line_and_the_count_cannot_overwrite_a_newer_answer() {
    let mut a = Arrival::new(0);
    for n in 1..=6 {
        assert_eq!(a.pressed.press(n * 1800), Some(n as u8))
    }
    a.pressed.until = 12000;
    assert_eq!(a.pressed.press(11999), None);
    a.count(
        "en",
        6,
        crate::data::tests::golden("statistics"),
        Duration::ZERO,
    );
    assert!(a.aside.as_ref().is_some_and(|(_, line)| !line.is_empty()));
    assert_eq!(a.pressed.press(12000), Some(1));
    a.aside = None;
    a.count("en", 6, Err(crate::bridge::Error::Lost), Duration::ZERO);
    assert!(a.aside.is_none());
    assert_eq!(a.pressed.press(13801), Some(1));
    for n in 0..10 {
        let before = a.pressed.kind;
        assert_ne!(Some(a.pressed.pick(n)), before)
    }
}

#[test]
fn opening_and_pill_drive_the_mounted_light_only_when_motion_is_allowed() {
    use crate::{data::Read, plug::NoPlug};
    use car_ui::theme::{Design, Theme};
    let drawing = Drawing::new().unwrap();
    let mut surface = Surface {
        book: Book::default(),
        egg_day: None,
        locale: "en",
        plug: &NoPlug,
        skin: Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None)),
        setter: Typesetter::new(&drawing, "en", Reading::LeftToRight),
        room: Room {
            width: 1000,
            height: 618,
            flow: Flow::LeftToRight,
            scale: 1.,
        },
        commands: Default::default(),
    };
    for (generation, motion) in [(0, Motion::All), (1, Motion::All), (0, Motion::Nothing)] {
        let mut data = Data::new();
        data.complete(Read::Dashboard, crate::data::tests::golden("dashboard"), 0);
        assert!(data.status.is_some());
        let hero = Hero::read("en", &data, 0.);
        let clock = Rc::new(Clock::new(motion));
        let shell = surface.build(&data, &clock, &hero);
        let mut s = Scene {
            providers: Default::default(),
            shell,
            clock,
            hero,
            router: Router::default(),
        };
        let mut a = Arrival::new(generation);
        let sweeps = |s: &Scene| {
            s.shell
                .tree
                .get::<Spoken<Light>>(s.shell.light)
                .unwrap()
                .0
                .sweeps(&s.clock)
        };
        assert!(!sweeps(&s));
        a.update(&mut s, &surface, &data, true);
        assert_eq!(sweeps(&s), generation == 0 && motion == Motion::All);
        s.clock.tick(Duration::from_secs(2));
        a.update(&mut s, &surface, &data, true);
        assert!(!sweeps(&s));
        a.press(&mut s, &surface, &mut data);
        assert_eq!(sweeps(&s), motion == Motion::All);
        let begin = 2000 + if motion == Motion::All { DELAY } else { 0 };
        assert_eq!(a.aside, Some((begin, word("en", "status.aside"))));
        s.clock.tick(Duration::from_millis(begin + HOLD + OUT));
        a.update(&mut s, &surface, &data, true);
        assert!(a.aside.is_none());
        assert!(s.shell.day_band().is_none());
        surface.follow_day(&mut s, Some(car_ui::theme::Day::NewYear));
        assert_eq!(s.shell.day_band().unwrap().day, car_ui::theme::Day::NewYear);
        let mut egg = Arrival::new(generation);
        egg.press(&mut s, &surface, &mut data);
        assert_eq!(
            egg.aside.unwrap().1,
            word("en", "status.aside_day_new_year")
        );
        surface.follow_day(&mut s, None);
        assert!(s.shell.day_band().is_none());
    }
}

/// DaySixPressSourceTests: on a special day the sixth press is the day's own, and it moves only where something may.
#[test]
fn the_sixth_press_of_a_day_moves_only_where_motion_may_and_never_in_high_contrast() {
    use crate::plug::NoPlug;
    use car_platform::ui::Colour;
    use car_ui::theme::{Day, Design, SystemColours, Theme};
    let drawing = Drawing::new().unwrap();
    let c = Colour::rgb;
    let contrast = Appearance::Contrast(SystemColours {
        window: c(0, 0, 0),
        window_text: c(255, 255, 255),
        window_frame: c(255, 255, 255),
        control: c(0, 0, 0),
        grey_text: c(63, 242, 63),
        highlight: c(26, 235, 255),
        highlight_text: c(0, 0, 0),
    });
    for (appearance, motion, moves) in [
        (Appearance::Light, Motion::All, true),
        (Appearance::Dark, Motion::All, true),
        (Appearance::Light, Motion::Nothing, false),
        (contrast, Motion::All, false),
        (contrast, Motion::Nothing, false),
    ] {
        let day = Some(Day::NewYear);
        let mut surface = Surface {
            book: Book::default(),
            egg_day: day,
            locale: "en",
            plug: &NoPlug,
            skin: Skin::new(&drawing, Theme::new(appearance, Design::Soft, day)),
            setter: Typesetter::new(&drawing, "en", Reading::LeftToRight),
            room: Room {
                width: 1000,
                height: 618,
                flow: Flow::LeftToRight,
                scale: 1.,
            },
            commands: Default::default(),
        };
        let mut data = Data::new();
        data.complete(Read::Dashboard, crate::data::tests::golden("dashboard"), 0);
        let hero = Hero::read("en", &data, 0.);
        let clock = Rc::new(Clock::new(motion));
        let mut s = Scene {
            providers: Default::default(),
            shell: surface.build(&data, &clock, &hero),
            clock,
            hero,
            router: Router::default(),
        };
        let shows = |s: &Scene| {
            let all = s.shell.tree.rect(s.shell.tree.root());
            car_ui::days::damage(&s.clock, 1., all, || 0.).is_some()
        };
        let mut a = Arrival::new(1);
        for press in 1..=6 {
            assert!(!shows(&s), "before press {press}");
            s.clock.tick(Duration::from_millis(press * 300));
            a.press(&mut s, &surface, &mut data);
        }
        assert_eq!(shows(&s), moves, "{appearance:?} {motion:?}");
        let begin = 1800 + if moves { DELAY } else { 0 };
        let line = word("en", "status.aside_egg_new_year");
        assert!(!line.is_empty());
        assert_eq!(a.aside, Some((begin, line)), "said either way");
    }
}

#[cfg(test)]
mod gaps;
