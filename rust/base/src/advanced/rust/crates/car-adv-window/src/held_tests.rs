//! What the advanced pages were found to do otherwise than the C# window (ledger LED7), page by page.
use crate::{Advanced, model::*, tests::map};
use car_machine::json::Map;
use car_platform::ui::{
    Drawing,
    text::{Reading, Typesetter},
};
use car_ui::{
    clock::{Clock, Motion},
    layout::Flow,
    theme::{Appearance, Design, Theme},
    tree::Room,
};
use car_window::{data::Data, header::Layout, hero::Hero, page::measure, plug::WindowPlug};

pub(crate) fn words(locale: &str) -> Map {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../../src/codex_auto_resume_advanced/locales/{locale}.json"
    ));
    map(&std::fs::read_to_string(path).unwrap())
}

/// tests/test_advanced_chat_tab_room.py: the window is as wide as one row of its tabs takes, the Chat tab's room among
/// them while it is not known whether it shows; and where a screen has not that room, two rows, every tab whole.
#[test]
fn the_window_is_held_as_wide_as_one_row_of_the_editions_tabs() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let mut data = Data::default();
    data.page = "advanced".into();
    let mut wider = 0;
    for &locale in car_words::l10n::LOCALES {
        let flow = Flow::of(locale);
        let reading = if flow == Flow::RightToLeft {
            Reading::RightToLeft
        } else {
            Reading::LeftToRight
        };
        let setter = Typesetter::new(&drawing, locale, reading);
        let catalog = words(locale);
        for chat in [None, Some("armed"), Some("off")] {
            let plug = Advanced::default();
            plug.adopt_catalog(locale, &catalog);
            if let Some(state) = chat {
                let row = format!(
                    r#"{{"done":true,"capabilities":[{{"id":"codex_chat","state":"{state}"}}]}}"#
                );
                plug.adopt_listing(&map(&row));
            }
            for scale in [1f32, 1.25, 1.5, 1.75, 2., 2.25, 3., 4.5] {
                let mut room = Room {
                    width: 0,
                    height: (618. * scale) as i32,
                    scale,
                    flow,
                };
                let m = measure(&setter, room);
                let need = car_window::pages::needed(&data, locale, &plug, true, &m);
                assert_eq!(
                    car_window::pages::needed(&data, locale, &plug, false, &m),
                    0,
                    "no words yet, no tab"
                );
                wider += usize::from(need as f32 > 800. * scale);
                let hero = Hero::read(locale, &data, 1.8e9);
                let mut mount = |width| {
                    room.width = width;
                    let shell = Layout {
                        locale,
                        room,
                        measure: measure(&setter, room),
                        theme: &theme,
                        clock: &clock,
                        commands: ["min", "max", "close"].map(String::from),
                        dirty: false,
                        note: false,
                    }
                    .build(&data, &hero, &plug);
                    let tabs: Vec<_> = shell.tabs.iter().map(|&t| shell.tree.pixels(t)).collect();
                    assert_eq!(tabs.len(), if chat == Some("armed") { 8 } else { 7 });
                    assert!(
                        tabs.iter().all(|t| t.x >= 0 && t.x + t.w <= width),
                        "{locale}"
                    );
                    tabs
                };
                let one = mount(need);
                assert!(one.iter().all(|t| t.y == one[0].y), "{locale} {scale}");
                let two = mount(need - 1);
                // Room held for Chat may be all that goes to the second row.
                assert!(
                    chat.is_none() || two.last().unwrap().y > two[0].y,
                    "{locale}"
                );
                assert!(
                    one.iter().zip(&two).all(|(a, b)| a.w == b.w),
                    "none is drawn closer"
                );
            }
        }
    }
    assert!(
        wider > 0,
        "some language needs more than the standard least width"
    );
}

/// tests/test_advanced_late_words_locale.py: a window that opened before its words came is in English until it reopens in
/// its own language, and asks this edition's words in English too.
#[test]
fn a_window_waiting_for_its_language_asks_in_the_one_it_is_in() {
    let strings = |language: &str, preference: &str| {
        car_surface::wire::Strings::read(
            car_machine::json::from_str(&format!(
                r#"{{"ok":true,"language":"{language}","strings":{{}},"preference":{preference},"system_language":"en","endonyms":{{}}}}"#
            ))
            .unwrap(),
        )
    };
    for (case, locale, words, asked) in [
        ("late", "en", strings("ko", r#""system""#), "en"),
        ("late, nothing read", "en", None, "en"),
        ("on time", "en", strings("en", r#""system""#), "system"),
        ("on time, Korean", "ko", strings("ko", r#""ko""#), "ko"),
    ] {
        let mut data = Data::default();
        data.words = words;
        let c = Catalog {
            locale: locale.into(),
            preference: preference(&data, locale),
            ..Default::default()
        };
        assert_eq!(get(&c.locale_args(None), "locale"), asked, "{case}");
        let of = c.locale_args(Some("queue_for_open"));
        assert_eq!(
            (get(&of, "capability"), get(&of, "locale")),
            ("queue_for_open", asked)
        );
    }
}
