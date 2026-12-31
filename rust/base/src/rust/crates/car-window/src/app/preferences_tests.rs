//! tests/test_gui_theme.py WindowThemeTests: what the window opens in, before its first control and the bridge's first read.
use super::*;
use car_platform::{registry::FakeRegistry, ui::Colour};

const SYSTEM: SystemColours = SystemColours {
    window: Colour::rgb(0, 0, 0),
    window_text: Colour::rgb(255, 255, 255),
    window_frame: Colour::rgb(255, 255, 255),
    control: Colour::rgb(0, 0, 0),
    grey_text: Colour::rgb(63, 242, 63),
    highlight: Colour::rgb(26, 235, 255),
    highlight_text: Colour::rgb(0, 0, 0),
};

fn registry(light: Option<u32>) -> FakeRegistry {
    let registry = FakeRegistry::new();
    if let Some(light) = light {
        registry.seed(
            Root::CurrentUser,
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            &[("AppsUseLightTheme", Stored::Int(light), TYPE_DWORD)],
        );
    }
    registry
}

#[test]
fn the_theme_is_the_setting_then_windows_app_mode_and_high_contrast_wins() {
    let m = plain_monitor();
    for stored in [
        Some("light"),
        Some("dark"),
        Some("system"),
        Some("Dark"),
        Some("other"),
        None,
    ] {
        for design in Design::ALL {
            let mut map = Map::from_iter([("design".into(), Value::from(design.name()))]);
            if let Some(theme) = stored {
                map.insert("theme".into(), theme.into());
            }
            for mode in [None, Some(0), Some(1)] {
                let registry = registry(mode);
                let resolve = |contrast| {
                    let p =
                        Preferences::resolve(&map, &Request::default(), &m, &registry, contrast);
                    (p.theme.appearance(), p.theme.design())
                };
                let drawn = match (stored, mode) {
                    (Some("light"), _) => Appearance::Light,
                    (Some("dark"), _) | (_, Some(0)) => Appearance::Dark,
                    _ => Appearance::Light,
                };
                assert_eq!(resolve(None), (drawn, design), "{stored:?} {mode:?}");
                assert_eq!(
                    resolve(Some(SYSTEM)),
                    (Appearance::Contrast(SYSTEM), Design::Soft),
                    "{stored:?} {mode:?}"
                );
            }
        }
    }
}

#[test]
fn the_stored_look_is_read_as_the_settings_layer_reads_it_in_one_parse() {
    // tests/test_gui_theme.py STORED: the theme and the design it opens in, and whether motion is reduced.
    let large = format!(
        r#"{{"theme":"dark","custom_message":"{}"}}"#,
        "a".repeat(4 << 20)
    );
    type Case<'a> = (&'a str, Option<&'a [u8]>, &'a str, &'a str, bool);
    let cases: [Case<'_>; 32] = [
        ("missing", None, "system", "soft", false),
        ("dark", Some(br#"{"theme": "dark"}"#), "dark", "soft", false),
        (
            "light",
            Some(br#"{"theme": "light", "interface_language": "ko"}"#),
            "light",
            "soft",
            false,
        ),
        (
            "system",
            Some(br#"{"theme": "system"}"#),
            "system",
            "soft",
            false,
        ),
        (
            "no theme",
            Some(br#"{"interface_language": "ko"}"#),
            "system",
            "soft",
            false,
        ),
        (
            "other case",
            Some(br#"{"theme": "Dark"}"#),
            "system",
            "soft",
            false,
        ),
        (
            "not a string",
            Some(br#"{"theme": 1}"#),
            "system",
            "soft",
            false,
        ),
        (
            "damaged",
            Some(br#"{"theme": "dark""#),
            "system",
            "soft",
            false,
        ),
        (
            "not an object",
            Some(br#"["dark"]"#),
            "system",
            "soft",
            false,
        ),
        (
            "white space",
            Some(b" \r\n\t{\"theme\": \"light\"}\r\n"),
            "light",
            "soft",
            false,
        ),
        (
            "versioned",
            Some(br#"{"config_version": 3, "theme": "dark"}"#),
            "dark",
            "soft",
            false,
        ),
        (
            "byte order mark",
            Some(b"\xef\xbb\xbf{\"theme\": \"dark\"}"),
            "system",
            "soft",
            false,
        ),
        (
            "not UTF-8",
            Some(b"{\"theme\": \"dark\", \"custom_message\": \"\xb0\xe8\xbc\xd3\"}"),
            "system",
            "soft",
            false,
        ),
        (
            "trailing",
            Some(br#"{"theme": "dark"} {"theme": "light"}"#),
            "system",
            "soft",
            false,
        ),
        ("too large", Some(large.as_bytes()), "system", "soft", false),
        ("empty", Some(b""), "system", "soft", false),
        (
            "design",
            Some(br#"{"theme": "dark", "design": "classic"}"#),
            "dark",
            "classic",
            false,
        ),
        (
            "design only",
            Some(br#"{"design": "plain"}"#),
            "system",
            "plain",
            false,
        ),
        (
            "still",
            Some(br#"{"theme": "light", "design": "still"}"#),
            "light",
            "soft",
            true,
        ),
        (
            "still, motion off",
            Some(br#"{"config_version": 2, "design": "still", "reduce_motion": false}"#),
            "system",
            "soft",
            true,
        ),
        (
            "motion",
            Some(br#"{"reduce_motion": true, "theme": "dark"}"#),
            "dark",
            "soft",
            true,
        ),
        (
            "motion off",
            Some(br#"{"config_version": 2, "reduce_motion": false, "design": "plain"}"#),
            "system",
            "plain",
            false,
        ),
        (
            "motion not a bool",
            Some(br#"{"reduce_motion": "true", "design": "classic"}"#),
            "system",
            "classic",
            false,
        ),
        (
            "motion a number",
            Some(br#"{"reduce_motion": 1}"#),
            "system",
            "soft",
            false,
        ),
        (
            "motion damaged",
            Some(br#"{"reduce_motion": true, "theme": "dark""#),
            "system",
            "soft",
            false,
        ),
        (
            "Still",
            Some(br#"{"design": "Still"}"#),
            "system",
            "soft",
            false,
        ),
        (
            "Classic",
            Some(br#"{"theme": "dark", "design": "Classic"}"#),
            "dark",
            "soft",
            false,
        ),
        (
            "design a number",
            Some(br#"{"design": 1}"#),
            "system",
            "soft",
            false,
        ),
        (
            "design null",
            Some(br#"{"design": null, "theme": "light"}"#),
            "light",
            "soft",
            false,
        ),
        (
            "design damaged",
            Some(br#"{"theme": "dark", "design": "plain""#),
            "system",
            "soft",
            false,
        ),
        (
            "design with a mark",
            Some(b"\xef\xbb\xbf{\"theme\": \"dark\", \"design\": \"plain\"}"),
            "system",
            "soft",
            false,
        ),
        (
            "theme null",
            Some(br#"{"theme": null, "design": "plain"}"#),
            "system",
            "plain",
            false,
        ),
    ];
    let root = std::env::temp_dir().join(format!("car-window-stored-{}", std::process::id()));
    let config = root.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let m = plain_monitor();
    for (name, bytes, theme, design, reduced) in cases {
        let file = config.join("settings.json");
        let _ = std::fs::remove_file(&file);
        if let Some(bytes) = bytes {
            std::fs::write(&file, bytes).unwrap();
        }
        // Which of the three it is shows in both of Windows' own modes. High contrast of this machine would hide it.
        for (mode, system) in [(0, Appearance::Dark), (1, Appearance::Light)] {
            let p = Preferences::resolve(
                &stored(root.join("config/settings.json")),
                &Request::default(),
                &m,
                &registry(Some(mode)),
                None,
            );
            let expected = match theme {
                "dark" => Appearance::Dark,
                "light" => Appearance::Light,
                _ => system,
            };
            assert_eq!(p.theme.appearance(), expected, "{name}");
            assert_eq!(p.theme.design().name(), design, "{name}");
            assert_eq!(p.reduced, reduced, "{name}");
        }
        // read() is that file and nothing else.
        let read = Preferences::read(&root, &Request::default(), &m, &registry(None));
        assert_eq!(read.reduced, reduced, "{name}");
    }
    std::fs::remove_dir_all(&root).unwrap();
}

// The Python settings reader and the opening window see exactly the same scratch files.
#[test]
#[ignore = "test_gui_theme supplies scratch files and compares the two readers"]
fn python_appearance_cases() {
    use car_ui::theme::{Corner, Recipe, Token};
    let root = std::path::PathBuf::from(std::env::var_os("CAR_APPEARANCE_CASES").unwrap());
    for entry in std::fs::read_dir(root).unwrap() {
        let case = entry.unwrap();
        let file = case.path().join("config/settings.json");
        let map = stored(file);
        let resolve = |mode| {
            Preferences::resolve(
                &map,
                &Request::default(),
                &plain_monitor(),
                &registry(Some(mode)),
                None,
            )
        };
        let dark = resolve(0);
        let light = resolve(1);
        let theme = match (dark.theme.appearance(), light.theme.appearance()) {
            (Appearance::Dark, Appearance::Light) => "system",
            (Appearance::Dark, Appearance::Dark) => "dark",
            (Appearance::Light, Appearance::Light) => "light",
            _ => panic!("invalid appearance"),
        };
        println!(
            "case {} {theme} {} {}",
            case.file_name().to_str().unwrap(),
            dark.theme.design().name(),
            dark.reduced
        );
    }
    let system = SystemColours {
        window: Colour::rgb(1, 0, 0),
        window_text: Colour::rgb(2, 0, 0),
        window_frame: Colour::rgb(3, 0, 0),
        control: Colour::rgb(4, 0, 0),
        grey_text: Colour::rgb(5, 0, 0),
        highlight: Colour::rgb(6, 0, 0),
        highlight_text: Colour::rgb(7, 0, 0),
    };
    for design in Design::ALL {
        let name = design.name();
        for (light, a) in [
            ("light", Appearance::Light),
            ("dark", Appearance::Dark),
            ("contrast", Appearance::Contrast(system)),
        ] {
            let theme = Theme::new(a, design, None);
            for t in Token::ALL {
                let v = theme.colour(t);
                println!(
                    "colour {name} {light} {t:?} #{:02X}{:02X}{:02X}",
                    v.r, v.g, v.b
                );
            }
            for corner in [Corner::Card, Corner::Control, Corner::Small, Corner::Check] {
                println!(
                    "radius {name} {light} {corner:?} {}",
                    theme.radius(corner, 100.)
                );
            }
            for recipe in Recipe::ALL {
                for s in theme.shadows(recipe) {
                    println!(
                        "shadow {name} {light} {recipe:?} {} {} {} {} {} {}",
                        s.token,
                        s.dx.f(),
                        s.dy.f(),
                        s.blur.f(),
                        s.alpha.f(),
                        s.inset
                    );
                }
            }
        }
    }
}
