//! What the version's pill says when it is pressed, and when: ledger LED6, the days' and the eggs' rows.
use super::*;
use crate::plug::NoPlug;
use car_ui::{
    theme::{Day, Design, Theme},
    tree::Widget,
};

fn stage(
    locale: &str,
    day: Option<Day>,
    motion: Motion,
    run: impl FnOnce(&mut Surface<'_>, &mut Scene, &mut Data),
) {
    let drawing = Drawing::new().unwrap();
    let mut surface = Surface {
        book: Book::default(),
        egg_day: day,
        locale,
        plug: &NoPlug,
        skin: Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, day)),
        setter: Typesetter::new(&drawing, locale, Reading::LeftToRight),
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
    let hero = Hero::read(locale, &data, 0.);
    let clock = Rc::new(Clock::new(motion));
    let mut scene = Scene {
        providers: Default::default(),
        shell: surface.build(&data, &clock, &hero),
        clock,
        hero,
        router: Router::default(),
    };
    run(&mut surface, &mut scene, &mut data)
}
fn line(s: &Scene) -> &Label {
    s.shell.tree.get(s.shell.labels[1]).unwrap()
}
fn sweeps(s: &Scene) -> bool {
    let light = s.shell.tree.get::<Spoken<Light>>(s.shell.light).unwrap();
    light.0.sweeps(&s.clock)
}

// tests/test_gui_day_one_press.py and tests/test_gui_day_six_presses.py: the maintainer's words.
#[test]
fn each_days_presses_say_the_maintainers_own_words() {
    let en = [
        "A new year, the same promise: if it stops, I'll pick it up.",
        "Happy Lunar New Year. If it stops, I'll pick it up.",
        "It's my birthday today. Thank you for keeping me around.",
        "Happy Chuseok. Rest well; if it stops, I'll pick it up.",
        "Merry Christmas. If it stops, I'll pick it up.",
    ];
    let ko = [
        "새해에도 끊기면 제가 이어 둘게요. 올해도 잘 부탁해요.",
        "새해 복 많이 받으세요. 끊겨도 제가 이어 둘게요.",
        "오늘은 제 생일이에요. 함께해 주셔서 고마워요.",
        "풍성한 한가위 보내세요. 쉬는 동안 끊겨도 제가 이어 둘게요.",
        "메리 크리스마스! 끊겨도 제가 이어 둘게요.",
    ];
    let sixth = [
        "올해 첫 대화도 제가 지켜볼게요.",
        "세뱃돈 대신, 멈춘 대화를 이어 드릴게요.",
        "생일 축하해 주셔서 고마워요! 촛불은 제가 끌게요.",
        "보름달처럼 꽉 찬 하루 보내세요.",
        "메리 크리스마스! 오늘은 눈이 많이 와요.",
    ];
    let days = [
        Day::NewYear,
        Day::Seollal,
        Day::Birthday,
        Day::Chuseok,
        Day::Christmas,
    ];
    for (i, day) in days.into_iter().enumerate() {
        for (locale, first, last) in [("en", en[i], None), ("ko", ko[i], Some(sixth[i]))] {
            stage(locale, Some(day), Motion::Nothing, |surface, s, data| {
                let mut a = Arrival::new(1);
                let mut said = vec![];
                for _ in 0..6 {
                    a.press(s, surface, data);
                    said.push(a.aside.clone().unwrap().1);
                }
                assert_eq!(said[..5], [first; 5], "{day:?}");
                if let Some(last) = last {
                    assert_eq!(said[5], last, "{day:?}")
                }
            })
        }
    }
}

// Dashboard.VersionPressed on an ordinary day: the colours, the count and the confetti, as before the days came.
#[test]
fn on_an_ordinary_day_the_sixth_press_is_one_of_the_three_ordinary_eggs() {
    for kind in 0..3 {
        stage("en", None, Motion::All, |surface, s, data| {
            let mut a = Arrival::new(1);
            // The pick turns with the microseconds of the press: 0, 1 or 2 past a multiple of three.
            let ms = Duration::from_millis(3000);
            s.clock.tick(ms + Duration::from_micros(kind));
            data.drain();
            for _ in 0..5 {
                a.press(s, surface, data)
            }
            assert!(sweeps(s) && data.drain().is_empty());
            a.press(s, surface, data);
            let key = |k: &str| Some((3000 + DELAY, word("en", k)));
            let all = s.shell.tree.rect(s.shell.tree.root());
            let bursts = car_ui::days::damage(&s.clock, 1., all, || 0.).is_some();
            let asked: Vec<_> = data.drain().into_iter().map(|c| c.1.command).collect();
            match a.pressed.kind.unwrap() {
                0 => assert_eq!(
                    (a.aside, bursts, asked.len()),
                    (key("status.aside_colours"), false, 0)
                ),
                1 => {
                    assert_eq!((&a.aside, bursts), (&None, false));
                    assert_eq!(asked, ["statistics"]);
                    assert!(sweeps(s) && a.count_after == 3000 + DELAY)
                }
                _ => assert_eq!(
                    (a.aside, bursts, asked.len()),
                    (key("status.aside_confetti"), true, 0)
                ),
            }
            assert_eq!(u64::from(a.pressed.kind.unwrap()), kind);
        })
    }
}

// Dashboard.AsideLabel, tests/test_gui_v0623_days.py PressAndLightTests.
#[test]
fn the_sentence_waits_fades_in_holds_what_it_is_told_and_goes_back_the_same_way() {
    stage("en", None, Motion::All, |surface, s, data| {
        let mut a = Arrival::new(1);
        // The light's own first reading is not a turn that plays.
        a.update(s, surface, data, true);
        let detail = s.hero.detail.clone();
        let aside = word("en", "status.aside");
        a.press(s, surface, data);
        let mut at = |s: &mut Scene, ms: u64| {
            s.clock.tick(Duration::from_millis(ms));
            a.update(s, surface, data, true);
            let l = line(s);
            (l.name().to_owned(), l.arriving().map(|x| x.0))
        };
        assert_eq!(at(s, 0), (detail.clone(), None));
        assert_eq!(at(s, DELAY - 1), (detail, None));
        assert_eq!(at(s, DELAY), (aside.clone(), Some(0.)));
        let (words, half) = at(s, DELAY + IN / 2);
        assert!(words == aside && half.is_some_and(|x| x > 0. && x < 1.));
        assert_eq!(at(s, DELAY + IN), (aside.clone(), None));
        // Told something else meanwhile: it is kept for when the sentence goes.
        "Something else now".clone_into(&mut s.hero.detail);
        let end = DELAY + HOLD;
        assert_eq!(at(s, end - 1), (aside, None));
        let next = "Something else now".to_owned();
        assert_eq!(at(s, end), (next.clone(), Some(0.)));
        let (words, half) = at(s, end + OUT / 2);
        assert!(words == next && half.is_some_and(|x| x > 0. && x < 1.));
        assert_eq!(at(s, end + OUT), (next, None));
        assert!(a.aside.is_none());
    })
}
#[test]
fn with_motion_reduced_the_sentence_is_there_at_once_and_goes_without_a_fade() {
    stage("en", None, Motion::Nothing, |surface, s, data| {
        let mut a = Arrival::new(1);
        let detail = s.hero.detail.clone();
        let aside = word("en", "status.aside");
        a.press(s, surface, data);
        for (ms, words) in [(0, &aside), (HOLD - 1, &aside), (HOLD, &detail)] {
            s.clock.tick(Duration::from_millis(ms));
            a.update(s, surface, data, true);
            assert_eq!(line(s).name(), words, "{ms}");
            assert_eq!(line(s).arriving(), None);
        }
        assert!(a.aside.is_none());
    })
}

#[test]
fn calendar_cases_keep_their_words_in_all_three_probe_locales() {
    for (date, key) in [
        ((2027, 1, 1), "new_year"),
        ((2027, 2, 7), "seollal"),
        ((2026, 9, 6), "birthday"),
        ((2027, 9, 15), "chuseok"),
        ((2026, 12, 25), "christmas"),
        ((2027, 3, 3), ""),
    ] {
        let day = Day::on(date.0, date.1, date.2);
        assert_eq!(day.map_or("", |d| d.name()), key);
        for locale in ["en", "ko", "ar"] {
            stage(locale, day, Motion::Nothing, |surface, s, data| {
                let mut a = Arrival::new(1);
                let ordinary = word(locale, "status.aside");
                a.press(s, surface, data);
                if key.is_empty() {
                    assert_eq!(a.aside.unwrap().1, ordinary);
                    return;
                }
                let first = word(locale, &format!("status.aside_day_{key}"));
                assert_ne!(first, ordinary);
                for _ in 1..6 {
                    assert_eq!(a.aside.as_ref().unwrap().1, first);
                    a.press(s, surface, data);
                }
                let sixth = word(locale, &format!("status.aside_egg_{key}"));
                assert_eq!(a.aside.as_ref().unwrap().1, sixth);
                assert!(a.pressed.kind.is_none());
                assert!(!sweeps(s));
                a.press(s, surface, data);
                assert_eq!(a.aside.unwrap().1, sixth);
                surface.egg_day = None;
                let mut fresh = Arrival::new(1);
                fresh.press(s, surface, data);
                assert_eq!(fresh.aside.unwrap().1, ordinary);
            });
        }
    }
}
