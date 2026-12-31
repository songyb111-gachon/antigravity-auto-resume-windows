//! The version's pill: there from the first frame, without a pre-release's word, and in the tabs' row as long as they can
//! make room for it.
use super::*;
use crate::{app::preferences::local_version, data::Read, plug::WindowPlug};
use car_platform::ui::frame::Bounds;
use car_ui::{
    access::Role,
    chrome::Spoken,
    controls::{pill::Pill, tab::Tab},
    layout::Measuring,
    tree::Widget,
};

/// Lays the window out at `size` in DIPs and hands over what stands there.
fn laid(
    plug: &dyn WindowPlug,
    (width, height): (f32, f32),
    scale: f32,
    data: &Data,
    hero: &Hero,
    look: impl FnOnce(&crate::header::Shell, Vec<String>),
) {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let measure = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale,
    };
    let shell = Layout {
        locale: "en",
        room: Room {
            width: (width * scale) as i32,
            height: (height * scale) as i32,
            scale,
            flow: Flow::LeftToRight,
        },
        measure,
        theme: skin.theme(),
        clock: &clock,
        commands: ["min", "max", "close"].map(String::from),
        dirty: false,
        note: false,
    }
    .build(data, hero, plug);
    let lines = shell.audit(&skin, measure);
    look(&shell, lines)
}
fn boxes(shell: &crate::header::Shell) -> Vec<car_platform::ui::Pixels> {
    shell
        .tabs
        .iter()
        .chain(&shell.pill)
        .map(|&id| shell.tree.pixels(id))
        .collect()
}
fn said(shell: &crate::header::Shell) -> Option<String> {
    let pill = shell.tree.get::<Spoken<Pill>>(shell.pill?)?;
    Some(pill.said().name.to_string())
}

/// An installation's own files, as far as the pill reads them.
struct Installed(std::path::PathBuf);
impl Installed {
    fn new(version: Option<&str>, advanced: bool) -> Self {
        let root = std::env::temp_dir().join(format!(
            "car-v0629-gaps-pill-{}",
            car_platform::random::token_hex(8).unwrap()
        ));
        let app = root.join(car_brand::names::APP_DIR);
        std::fs::create_dir_all(app.join("src")).unwrap();
        if let Some(version) = version {
            std::fs::create_dir(app.join(car_brand::names::PLUGIN_DIR)).unwrap();
            std::fs::write(
                app.join(car_brand::names::MANIFEST_PATH),
                format!(r#"{{"version":"{version}"}}"#),
            )
            .unwrap();
        }
        if advanced {
            let package = app.join("src").join(car_installer::look::ADVANCED_PACKAGE);
            std::fs::create_dir(&package).unwrap();
            std::fs::write(package.join("__init__.py"), "").unwrap();
        }
        Self(root)
    }
}
impl Drop for Installed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn answered(version: &str, edition: &str) -> Data {
    let mut data = Data::new();
    let text = format!(
        r#"{{"ok":true,"status":{{"watcher_running":true,"enabled":true,"version":"{version}","edition":"{edition}"}},"pending":[],"history":[],"week":{{}}}}"#
    );
    let reply = car_surface::wire::Reply::read(car_machine::json::from_str(&text).unwrap());
    data.complete(Read::Dashboard, Ok(reply.unwrap()), 0);
    data
}

/// PillFirstPaintTests.
#[test]
fn the_first_state_moves_neither_the_pill_nor_a_tab() {
    for (edition, name) in [
        ("standard", "0.6.27".to_owned()),
        (
            "advanced",
            format!("0.6.27 {}", word("en", "edition.advanced")),
        ),
    ] {
        let home = Installed::new(Some("0.6.27-beta.2"), edition == "advanced");
        for scale in [1., 1.5, 2.] {
            let data = Data::new();
            let mut hero = Hero::read("en", &data, 0.);
            assert!(hero.version.is_empty());
            local_version(&home.0, &data, "en", &mut hero);
            let mut first = vec![];
            laid(
                &NoPlug,
                (1000., 618.),
                scale,
                &data,
                &hero,
                |shell, lines| {
                    assert_eq!(said(shell), Some(name.clone()));
                    assert!(!shell.pill_in_header);
                    assert_eq!(lines, Vec::<String>::new());
                    first = boxes(shell);
                },
            );
            assert_eq!(first.len(), 7);
            let data = answered("0.6.27-beta.2", edition);
            let state = Hero::read("en", &data, 0.);
            // Neither is a reason to build the window anew.
            assert_eq!(
                (&state.version, &state.edition),
                (&hero.version, &hero.edition)
            );
            laid(&NoPlug, (1000., 618.), scale, &data, &state, |shell, _| {
                assert_eq!(boxes(shell), first);
            });
        }
    }
}

#[test]
fn a_window_with_no_plugin_json_waits_for_the_state() {
    let home = Installed::new(None, true);
    let data = Data::new();
    let mut hero = Hero::read("en", &data, 0.);
    local_version(&home.0, &data, "en", &mut hero);
    assert_eq!((hero.version.as_str(), &hero.edition), ("", &None));
    laid(&NoPlug, (1000., 618.), 1., &data, &hero, |shell, _| {
        assert!(shell.pill.is_none());
    });
    let data = answered("0.6.27", "standard");
    let hero = Hero::read("en", &data, 0.);
    laid(&NoPlug, (1000., 618.), 1., &data, &hero, |shell, _| {
        assert_eq!(said(shell).as_deref(), Some("0.6.27"));
    });
}

/// NoPreReleaseTests: from both routes, and nothing that is no pre-release is cut.
#[test]
fn the_pill_leaves_a_pre_releases_word_out() {
    for (version, shown) in [
        ("0.6.27-beta", "0.6.27"),
        ("0.6.27-alpha", "0.6.27"),
        ("0.6.27-beta.2", "0.6.27"),
        ("0.6.27-beta.2+build.5", "0.6.27"),
        ("0.6.27-rc.1", "0.6.27"),
        ("0.6.27", "0.6.27"),
        ("1.2-x-y", "1.2"),
        ("0.6.27+build.5", "0.6.27+build.5"),
        ("-beta", "-beta"),
        ("abc-beta", "abc-beta"),
        ("", ""),
    ] {
        assert_eq!(crate::hero::release(version), shown);
        let status = answered(version, "advanced");
        assert_eq!(Hero::read("en", &status, 0.).version, shown);
        let home = Installed::new(Some(version), false);
        let data = Data::new();
        let mut hero = Hero::read("en", &data, 0.);
        local_version(&home.0, &data, "en", &mut hero);
        assert_eq!(hero.version, shown);
    }
}

/// The advanced edition's row: two tabs more.
struct Eight;
impl WindowPlug for Eight {
    fn pages(&self) -> &[crate::pages::PageSpec] {
        const fn page(name: &'static str) -> crate::pages::PageSpec {
            crate::pages::PageSpec {
                name,
                tab: name,
                create: crate::tools::create,
            }
        }
        const PAGES: &[crate::pages::PageSpec] = &[page("advanced"), page("chat")];
        PAGES
    }
    fn tab_text(&self, key: &str) -> Option<String> {
        match key {
            "advanced" => Some("Advanced features".into()),
            "chat" => Some("Chat".into()),
            _ => None,
        }
    }
}
/// What is free beside a tab's word on each side, in pixels.
fn pad(shell: &crate::header::Shell, scale: f32) -> i32 {
    let tab = shell.tree.get::<Spoken<Tab>>(shell.tabs[0]).unwrap();
    assert_eq!(tab.said().role, Role::Tab);
    let least = car_ui::controls::tab::PAD_LEAST;
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let m = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale,
    };
    let mut narrow = Tab::new(tab.said().name, car_ui::controls::tab::Stand::Strip);
    narrow.set_pad(least);
    let more = shell.tree.pixels(shell.tabs[0]).w - m.up(narrow.widths(&m).ideal);
    (least * scale) as i32 + more / 2
}

/// PillRoomTests: the opening window keeps the pill in the row of all eight tabs.
#[test]
fn eight_tabs_leave_the_pill_its_room_at_the_opening_size() {
    let mut hero = Hero::read("en", &Data::new(), 0.);
    hero.version = "0.6.29".into();
    for scale in [1., 1.5, 2.] {
        laid(
            &Eight,
            (1000., 618.),
            scale,
            &Data::new(),
            &hero,
            |shell, lines| {
                assert_eq!(shell.tabs.len(), 8);
                assert!(!shell.pill_in_header, "{scale}");
                assert_eq!(lines, Vec::<String>::new());
                let all = boxes(shell);
                assert!(all[..8].iter().all(|tab| tab.y == all[0].y), "one row");
            },
        );
    }
}

#[test]
fn the_tabs_stand_closer_only_as_much_as_the_pill_needs() {
    let mut hero = Hero::read("en", &Data::new(), 0.);
    hero.version = "0.6.29".into();
    let scale = 1.;
    let (mut widest, mut between) = (0, 0);
    for width in (800..1300).step_by(7) {
        laid(
            &Eight,
            (width as f32, 618.),
            scale,
            &Data::new(),
            &hero,
            |shell, _| {
                if shell.pill_in_header {
                    return;
                }
                let all = boxes(shell);
                let (last, pill) = (all[7], all[8]);
                let free = pill.x - 12 - (last.right() + 2);
                assert!(free >= 0, "{width}: the pill's own room");
                match pad(shell, scale) {
                    18 => widest += 1,
                    pad => {
                        assert!((9..18).contains(&pad), "{width}: {pad}");
                        // One pixel more on each side of every tab would not have fitted.
                        assert!(free < 2 * 8, "{width}: {free} px left at {pad}");
                        between += i32::from(pad > 9);
                    }
                }
            },
        );
    }
    assert!(widest > 5 && between > 5, "{widest} {between}");
}

#[path = "pill_room_tests.rs"]
mod room;
