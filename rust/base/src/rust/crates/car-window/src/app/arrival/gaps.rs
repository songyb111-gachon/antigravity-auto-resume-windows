//! What tests/test_gui_v0624_dashboard.py held of the C# window's eggs on the version pill (ledger LED4).
use super::*;
use crate::{actions::tests::map, data::tests::golden, plug::NoPlug};
use car_ui::theme::{Design, Theme};

fn mounted(motion: Motion, run: impl FnOnce(&mut Scene, &Surface<'_>, &mut Data)) {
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
    let mut data = Data::new();
    data.complete(Read::Dashboard, golden("dashboard"), 0);
    data.drain();
    let hero = Hero::read("en", &data, 0.);
    let clock = Rc::new(Clock::new(motion));
    let mut s = Scene {
        providers: Default::default(),
        shell: surface.build(&data, &clock, &hero),
        clock,
        hero,
        router: Router::default(),
    };
    run(&mut s, &surface, &mut data)
}
fn sweeps(s: &Scene) -> bool {
    s.shell
        .tree
        .get::<Spoken<Light>>(s.shell.light)
        .unwrap()
        .0
        .sweeps(&s.clock)
}
fn ms(s: &Scene) -> u64 {
    s.clock.now().as_millis() as u64
}
fn said(a: &Arrival) -> Option<&str> {
    a.aside.as_ref().map(|(_, line)| line.as_str())
}

/// One run of six presses, each within 1.8 s of the last: only the first plays the one-press egg, the sixth clears it
/// and plays a special one alone. Returns which.
fn run_of_six(
    a: &mut Arrival,
    s: &mut Scene,
    surface: &Surface<'_>,
    data: &mut Data,
) -> &'static str {
    let one = word("en", "status.aside");
    a.press(s, surface, data);
    assert_eq!(said(a), Some(one.as_str()), "the first press");
    let first = a.aside.clone();
    for press in 2..=5 {
        s.clock.tick(s.clock.now() + Duration::from_millis(300));
        a.press(s, surface, data);
        assert_eq!(a.aside, first, "press {press} starts nothing again");
    }
    data.drain();
    s.clock.tick(s.clock.now() + Duration::from_millis(300));
    a.press(s, surface, data);
    let asked = data
        .drain()
        .iter()
        .any(|(r, _)| matches!(r, Read::Recovered(_)));
    match said(a) {
        None => {
            assert!(asked, "the count asks how many were picked up");
            "count"
        }
        Some(line) => {
            assert!(!asked);
            assert_ne!(line, one, "the one-press sentence is gone");
            assert!(!sweeps(s), "nothing of the one-press egg is left");
            if line == word("en", "status.aside_colours") {
                "colours"
            } else {
                assert_eq!(line, word("en", "status.aside_confetti"));
                "confetti"
            }
        }
    }
}

#[test]
fn a_run_plays_the_one_press_egg_once_and_the_sixth_a_special_one_alone() {
    mounted(Motion::All, |s, surface, data| {
        let mut a = Arrival::new(1);
        let mut played = vec![];
        for _ in 0..7 {
            played.push(run_of_six(&mut a, s, surface, data));
            // The special egg holds the line, then a press is a new run.
            s.clock.tick(s.clock.now() + Duration::from_secs(20));
            a.aside = None;
            s.shell
                .tree
                .change::<Spoken<Light>>(s.shell.light, |l| l.0.stop_sweep(&s.clock));
        }
        for kind in ["colours", "count", "confetti"] {
            assert!(played.contains(&kind), "{played:?}");
        }
        assert!(
            played.windows(2).all(|w| w[0] != w[1]),
            "never the one played last: {played:?}"
        );
        // Two presses more than 1.8 s apart are two runs: two one-press eggs.
        let one = word("en", "status.aside");
        for _ in 0..2 {
            a.aside = None;
            a.press(s, surface, data);
            assert_eq!(said(&a), Some(one.as_str()));
            s.clock.tick(s.clock.now() + Duration::from_secs(2));
        }
    })
}

#[test]
fn each_special_egg_says_its_sentence_and_nothing_moves_where_nothing_may() {
    mounted(Motion::Nothing, |s, surface, data| {
        let mut a = Arrival::new(1);
        for (kind, key) in [(0, "status.aside_colours"), (1, "status.aside_confetti")] {
            // The pick is one of the two not played last: say which is left out.
            s.clock.tick(s.clock.now() + Duration::from_secs(20));
            for press in 1..=6 {
                if press == 6 {
                    a.pressed.kind = Some(if kind == 0 { 2 } else { 1 });
                }
                s.clock.tick(s.clock.now() + Duration::from_millis(300));
                a.press(s, surface, data);
                assert!(!sweeps(s), "{key}: press {press}");
            }
            let line = word("en", key);
            assert_eq!(a.aside, Some((ms(s), line)), "said at once");
            let all = s.shell.tree.rect(s.shell.tree.root());
            assert!(car_ui::days::damage(&s.clock, 1., all, || 0.).is_none());
        }
        // The count: the real figure, its own words at nought and one, the one-press sentence where it cannot be read.
        let answer = |n: i64| {
            Ok(Reply::Ok(map(&format!(
                r#"{{"ok":true,"result":{{"outcomes":{{"recovered":{n}}}}}}}"#
            ))))
        };
        let id = a.pressed.serial;
        for (n, line) in [
            (
                3,
                "So far I have picked up 3 conversations for you.".to_owned(),
            ),
            (0, word("en", "status.aside_count_none")),
            (1, word("en", "status.aside_count_one")),
        ] {
            a.count("en", id, answer(n), s.clock.now());
            assert_eq!(said(&a), Some(line.as_str()), "{n}");
        }
        a.count("en", id, Err(crate::bridge::Error::Lost), s.clock.now());
        assert_eq!(said(&a), Some(word("en", "status.aside").as_str()));
    })
}

#[test]
fn hidden_reads_consume_the_transition_without_leaving_a_sweep_or_delayed_detail() {
    mounted(Motion::All, |s, surface, d| {
        let mut a = Arrival::new(1);
        let read = |d: &mut Data, enabled: bool| {
            let text = format!(
                r#"{{"ok":true,"status":{{"watcher_running":true,"enabled":{enabled}}},"pending":[],"history":[],"week":{{}}}}"#
            );
            d.complete(
                Read::Dashboard,
                Ok(Reply::read(car_machine::json::from_str(&text).unwrap()).unwrap()),
                0,
            );
        };
        read(d, false);
        a.update(s, surface, d, true);
        assert_eq!(a.previous, Some(State::Paused));
        d.busy.change(true, true);
        assert_eq!(Hero::read("en", d, 0.).light, State::Checking);
        a.update(s, surface, d, true);
        assert!(!sweeps(s));
        d.busy.change(true, false);
        read(d, true);
        for visible in [false, true] {
            assert_eq!(a.update(s, surface, d, visible), None);
            assert_eq!(a.previous, Some(State::Monitoring));
            assert!(!sweeps(s));
            assert!(a.start.is_none());
        }
        read(d, false);
        a.update(s, surface, d, true);
        read(d, true);
        a.update(s, surface, d, true);
        assert!(sweeps(s));
        assert!(a.aside.is_none());
        assert_eq!(a.start, Some(0));
        s.clock.tick(Duration::from_millis(200));
        read(d, false);
        a.update(s, surface, d, true);
        read(d, true);
        a.update(s, surface, d, true);
        assert_eq!(a.start, Some(0), "never restart a running sweep");
        assert_eq!(a.update(s, surface, d, false), None);
        assert!(!sweeps(s));
        assert!(
            s.shell
                .tree
                .get::<Label>(s.shell.labels[1])
                .unwrap()
                .arriving()
                .is_none()
        );
    })
}
