//! The edition's pages in the window: test_advanced_chat_tab_room, _page_no_footer, _page_chat, _words_late,
//! test_installer_reopen_every_page and test_repeat_advanced.
use super::*;
use car_platform::ui::{
    Drawing,
    frame::Bounds,
    text::{Reading, Typesetter},
};
use car_ui::{
    clock::{Clock, Motion},
    layout::{Flow, Style},
    paint::Skin,
    theme::{Appearance, Design, Theme},
    tree::{Room, Tree},
};
use car_window::{
    header::{Layout, Shell},
    hero::Hero,
    page::{Book, Nodes, measure},
    pages::STANDARD,
    plug::WindowPlug,
};

const CHAT: &str = "12345678-abcd-1111-2222-123456789abc";

fn setter(drawing: &Drawing, locale: &str) -> Typesetter {
    let reading = if Flow::of(locale) == Flow::RightToLeft {
        Reading::RightToLeft
    } else {
        Reading::LeftToRight
    };
    Typesetter::new(drawing, locale, reading)
}
/// [`view`] in another language.
pub fn localised(locale: &str, d: &Data, plug: &Advanced, run: impl FnOnce(&mut View<'_>)) {
    let setter = setter(&Drawing::new().unwrap(), locale);
    let room = Room {
        width: 960,
        height: 600,
        scale: 1.,
        flow: Flow::of(locale),
    };
    let mut tree = Tree::new(Style::default(), None);
    let host = tree.root();
    run(&mut View {
        tree: &mut tree,
        host,
        nodes: &mut Nodes::default(),
        data: d,
        locale,
        theme: &Theme::new(Appearance::Light, Design::Soft, None),
        clock: &Clock::new(Motion::Nothing),
        room,
        measure: measure(&setter, room),
        plug,
    })
}
fn edition(locale: &str, chat: Option<bool>) -> Advanced {
    let plug = Advanced::default();
    plug.adopt_catalog(locale, &crate::held_tests::words(locale));
    if let Some(on) = chat {
        let state = if on { "armed" } else { "off" };
        plug.adopt_listing(&map(&format!(
            r#"{{"done":true,"capabilities":[{{"id":"codex_chat","state":"{state}"}}]}}"#
        )));
    }
    plug
}
/// The whole window with `page` open.
fn mounted(
    locale: &str,
    scale: f32,
    width: f32,
    page: &str,
    plug: &Advanced,
) -> (Shell, Vec<String>) {
    let drawing = Drawing::new().unwrap();
    let setter = setter(&drawing, locale);
    let mut d =
        data(r#"{"ok":true,"status":{"version":"0.6.29"},"pending":[],"history":[],"week":{}}"#);
    d.now = 1.8e9;
    d.page = page.into();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let room = Room {
        width: (width * scale) as i32,
        height: (618. * scale) as i32,
        scale,
        flow: Flow::of(locale),
    };
    let mut hero = Hero::read(locale, &d, d.now);
    hero.version = "0.6.29".into();
    let shell = Layout {
        locale,
        room,
        measure: measure(&setter, room),
        theme: skin.theme(),
        clock: &Clock::new(Motion::Nothing),
        commands: ["min", "max", "close"].map(String::from),
        dirty: false,
        note: false,
    }
    .mount(&d, &hero, plug, &mut Book::default());
    let lines = shell.audit(&skin, measure(&setter, room));
    (shell, lines)
}

#[test]
fn the_narrow_screen_audit_detects_clipped_tabs() {
    let plug = edition("en", Some(true));
    let (_, small) = mounted("en", 1., 320., "overview", &plug);
    assert!(
        small.iter().any(|line| line.contains("needs ")),
        "{small:?}"
    );
    let mut words = crate::held_tests::words("en");
    let long = "W".repeat(200);
    words.insert("page.nav".into(), long.clone().into());
    plug.adopt_catalog("en", &words);
    let (shell, lines) = mounted("en", 1., 816., "overview", &plug);
    assert_eq!(shell.tabs.len(), 8);
    assert!(
        lines.iter().any(|line| line.contains("window/tab")
            && line.contains(&long)
            && line.contains("is cut off")),
        "{lines:?}"
    );
}

/// Until the list says whether chat is on its tab has its room; once it is off the others only spread into it.
#[test]
fn the_tabs_take_back_chats_room_when_it_is_off() {
    for &locale in car_words::l10n::LOCALES {
        for scale in [1f32, 1.25, 1.5, 1.75, 2.] {
            // As narrow as the window may be: with the version beside them the tabs stand closer.
            let setter = setter(&Drawing::new().unwrap(), locale);
            let room = Room {
                width: 0,
                height: 0,
                scale,
                flow: Flow::of(locale),
            };
            let (d, m) = (Data::default(), measure(&setter, room));
            let least = car_window::pages::needed(&d, locale, &edition(locale, None), true, &m);
            let width = (least as f32 / scale).max(800.);
            let mut stood = vec![];
            for chat in [None, Some(false), Some(true)] {
                let (shell, lines) =
                    mounted(locale, scale, width, "overview", &edition(locale, chat));
                assert!(lines.is_empty(), "{locale} {scale} {lines:?}");
                let tabs: Vec<_> = shell.tabs.iter().map(|&id| shell.tree.pixels(id)).collect();
                assert_eq!(tabs.len(), if chat == Some(true) { 8 } else { 7 });
                stood.push(tabs);
            }
            let (waiting, off, on) = (&stood[0], &stood[1], &stood[2]);
            assert_eq!(
                waiting[..],
                on[..7],
                "{locale} {scale}: it came into room kept for it"
            );
            assert!(
                off.iter()
                    .zip(waiting)
                    .all(|(a, b)| a.w >= b.w && a.y == b.y)
            );
        }
    }
}

/// Settings alone has the bar with Save: the edition's pages reach as far down as the Overview.
#[test]
fn the_editions_pages_have_the_room_the_save_bar_takes_on_settings() {
    for scale in [1f32, 1.5] {
        let plug = edition("en", Some(true));
        let low = |page| {
            let (shell, _) = mounted("en", scale, 1400., page, &plug);
            assert_eq!(shell.footer.is_some(), page == "settings");
            shell.tree.pixels(shell.page).bottom()
        };
        let bottom = low("overview");
        assert_eq!(bottom, (618. * scale) as i32);
        // The split page keeps the page's own foot itself, as its columns scroll apart.
        let foot = (17. * scale).round_ties_even() as i32;
        assert_eq!(low("advanced"), bottom - foot);
        assert!([bottom, bottom - foot].contains(&low("chat")));
        assert!(low("settings") < bottom - foot);
    }
}

/// Open the chat goes to its page, only while it is on; and `--chat=` opens it at that conversation.
#[test]
fn chat_opens_from_its_card_and_at_the_conversation_asked_for() {
    for (state, opens) in [("armed", true), ("shadow", false), ("off", false)] {
        let mut f = feature("codex_chat", state, &[]);
        assert_eq!(
            look(&mut f, &Data::default()).button("chat.open").is_some(),
            opens
        );
        let out = press(&mut f, "chat.open");
        assert_eq!(
            matches!(out.as_slice(), [Effect::Show("chat")]),
            opens,
            "{state}"
        );
    }
    let mut request = Default::default();
    let plug = edition("en", Some(true));
    assert!(plug.argument("--page=advanced", &mut request));
    assert!(plug.argument(&format!("--chat={CHAT}"), &mut request));
    let mut d = Data::default();
    d.page = request.page.unwrap();
    assert_eq!(d.page, "chat");
    let mut chat = crate::chat::Chat::default();
    localised("en", &d, &plug, |v| chat.build(v));
    let mut asked = calls(send(&mut chat, &d, Message::Shown));
    let listing = r#"{"done":true,"capabilities":[{"id":"codex_chat","state":"armed"}]}"#;
    asked.extend(calls(send(&mut chat, &d, reply("advanced-list", listing))));
    assert_eq!(chat.thread.as_deref(), Some(CHAT));
    let of_it = asked.iter().filter(|c| c.1.contains(CHAT)).count();
    assert_eq!(of_it, 1, "{asked:?}");
}

/// Pending laid out before the edition's words came has its buttons in the window's language once they have.
#[test]
fn pendings_buttons_are_in_the_language_of_the_words_that_came_late() {
    let words = crate::held_tests::words("ko");
    let c = Catalog {
        words: words.clone(),
        locale: "ko".into(),
        ..Default::default()
    };
    let plug = Advanced::default();
    let mut d = data(r#"{"ok":true,"status":{},"pending":[],"history":[],"week":{}}"#);
    d.page = "pending".into();
    let mut book = Book::default();
    let mut captions = vec![];
    let mut stand = |book: &mut Book| {
        localised("ko", &d, &plug, |v| {
            book.mount(STANDARD[1], v);
            captions = [
                ("schedule.edit", "queue.edit"),
                ("schedule.go", "queue.go_on"),
                ("schedule.cancel", "resets.cancel"),
                ("schedule.add", "scheduled.add"),
            ]
            .map(|(key, word)| {
                let id = v.nodes.id(key)?;
                let b = v.tree.get::<car_ui::chrome::Spoken<Button>>(id)?;
                Some((b.0.name().to_owned(), c.w(word)))
            })
            .to_vec();
        });
        captions.clone()
    };
    assert_eq!(stand(&mut book), [None, None, None, None]);
    plug.adopt_catalog("ko", &words);
    for caption in stand(&mut book) {
        let (stands, word) = caption.expect("there now");
        assert_eq!(stands, word);
        assert!(!stands.is_ascii(), "{stands}");
    }
}

/// A window the setup program closed comes back on the page it had, the edition's too.
#[test]
fn the_window_reopens_on_either_page_of_the_edition() {
    use car_window::start::{Start, parse_with};
    let plug = Advanced::default();
    let parse = |line: Vec<String>| {
        let Start::Window(request) = parse_with(&line, |s, r| plug.argument(s, r)).unwrap() else {
            panic!()
        };
        request
    };
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../setup/rust/install.ps1");
    let script = std::fs::read_to_string(script).unwrap();
    let pages = script
        .lines()
        .skip_while(|l| !l.starts_with("function Open-ClosedDashboard "))
        .take_while(|l| !l.starts_with('}'))
        .find_map(|l| l.trim().strip_prefix("$pages = '")?.strip_suffix('\''))
        .expect("the pages it opens again");
    for page in ["advanced", "chat"] {
        let request = parse(vec![format!("--page={page}")]);
        assert_eq!(request.page.as_deref(), Some(page));
        let line = request.arguments(&plug.reopen_arguments(&request), false, false);
        assert_eq!(line.iter().filter(|a| a.starts_with("--page=")).count(), 1);
        assert_eq!(parse(line).page.as_deref(), Some(page));
        assert!(pages.split('|').any(|name| name == page), "{pages}");
    }
}

/// The rounds [`the_editions_pages_keep_nothing_over_their_rounds`] counts, in a process of their own.
#[test]
#[ignore = "run by the_editions_pages_keep_nothing_over_their_rounds, alone in a process"]
fn rounds() {
    let drawing = Drawing::new().unwrap();
    let setter = setter(&drawing, "en");
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let clock = Clock::new(Motion::Nothing);
    let plug = edition("en", Some(true));
    let mut d = data(
        r#"{"ok":true,"status":{"advanced":{"fleet_on":true}},"pending":[],"history":[],"week":{}}"#,
    );
    d.now = 1.8e9;
    let hero = Hero::read("en", &d, d.now);
    let room = Room {
        width: 1400,
        height: 618,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let mut book = Book::default();
    let listing = r#"{"done":true,"generation":1,"capabilities":[{"id":"account_auto_switch","state":"armed","stored":"armed"},{"id":"codex_chat","state":"armed"}]}"#;
    let accounts = r#"{"done":true,"store":"usable","read_state":"reading","profiles":[{"id":"p1","mask":"a***","state":"ready","five_hour":{"used":10}}]}"#;
    let mut round = || {
        for page in [
            "overview", "advanced", "pending", "history", "chat", "advanced",
        ] {
            d.page = page.into();
            d.snapshot_revision += 1;
            let layout = Layout {
                locale: "en",
                room,
                measure: measure(&setter, room),
                theme: &theme,
                clock: &clock,
                commands: ["min", "max", "close"].map(String::from),
                dirty: false,
                note: false,
            };
            layout.mount(&d, &hero, &plug, &mut book);
            book.send(Message::Shown, &d);
            for (cmd, raw) in [
                ("advanced-list", listing),
                (
                    "advanced-statement",
                    r#"{"done":true,"capability":"account_auto_switch"}"#,
                ),
                ("advanced-watch-log", "{}"),
                ("advanced-accounts", accounts),
            ] {
                if page == "advanced" {
                    book.send(reply(cmd, raw), &d);
                }
            }
            book.flush(&mut d, 0);
            d.drain();
            layout.mount(&d, &hero, &plug, &mut book);
        }
    };
    // What is allocated, not what is committed: a heap under load takes a stretch of pages more or not, whatever is kept.
    let bytes = || car_platform::ownnumbers::heap().unwrap().0 as i64;
    // What is kept once - the fonts, the measured words - is all there after these.
    (0..240).for_each(|_| round());
    let before = bytes();
    (0..120).for_each(|_| round());
    println!("grew {}", bytes() - before);
}

/// Set for the program that runs one test alone.
pub(crate) const ALONE: &str = "CAR_TEST_ALONE";

/// One test of this program in a program of its own, without a console: its heap holds nothing of the other tests. The
/// one place of these tests that starts a program.
#[cfg(test)]
pub(crate) fn alone(test: &str, more: &[&str]) -> std::process::Output {
    use std::os::windows::process::CommandExt;
    let ran = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .args(more)
        .env(ALONE, "1")
        .creation_flags(0x0800_0000)
        .output();
    ran.unwrap()
}

#[test]
fn the_editions_pages_keep_nothing_over_their_rounds() {
    let ran = alone("ledger_tests::window::rounds", &["--ignored"]);
    let said = String::from_utf8_lossy(&ran.stdout);
    let grew: i64 = said
        .split("grew ")
        .nth(1)
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
        .unwrap_or_else(|| panic!("{said}"));
    // 120 rounds of six pages: a page kept once a round is hundreds of kilobytes, and one string of 683 bytes 80.
    assert!(grew < 60_000, "{grew} bytes more");
}
