use super::*;
use crate::log::Log;
use car_ui::combo::Combo;

#[test]
fn picker_names_and_windows_tags_follow_the_language_table() {
    use car_words::l10n;
    let expected = [
        ("en", "English"),
        ("ko", "한국어"),
        ("ja", "日本語"),
        ("zh-CN", "简体中文"),
        ("zh-TW", "繁體中文"),
        ("es", "Español"),
        ("de", "Deutsch"),
        ("fr", "Français"),
        ("pt-BR", "Português (Brasil)"),
        ("ru", "Русский"),
        ("it", "Italiano"),
        ("tr", "Türkçe"),
        ("pl", "Polski"),
        ("uk", "Українська"),
        ("vi", "Tiếng Việt"),
        ("id", "Bahasa Indonesia"),
        ("ar", "العربية"),
        ("he", "עברית"),
        ("fa", "فارسی"),
        ("cs", "Čeština"),
        ("hu", "Magyar"),
        ("th", "ไทย"),
    ];
    assert_eq!(l10n::LOCALES, expected.map(|e| e.0));
    assert!(l10n::HELD.is_empty());
    assert_eq!(l10n::OFFERED, expected.map(|e| e.0));
    #[cfg(not(car_product_file))]
    {
        let python = include_str!("../../../../../codex_auto_resume/l10n.py");
        for (tag, name) in expected {
            assert!(python.contains(&format!(r#""{tag}": "{name}""#)));
        }
    }
    for (tag, want) in [
        ("ko-KR", "ko"),
        ("en-US", "en"),
        ("zh", "zh-CN"),
        ("zh-Hant-TW", "zh-TW"),
        ("zh-HK", "zh-TW"),
        ("zh-Hans", "zh-CN"),
        ("pt-PT", "pt-BR"),
        ("pt", "pt-BR"),
        ("es-419", "es"),
        ("in", "id"),
        ("iw", "he"),
        ("ar-EG", "ar"),
        ("fa-IR", "fa"),
        ("fa_AF", "fa"),
        ("cs-CZ", "cs"),
        ("hu-HU", "hu"),
        ("th-TH", "th"),
        ("sk-SK", "en"),
        ("xx", "en"),
        ("", "en"),
        ("de_AT", "de"),
    ] {
        assert_eq!(Words::new(tag).0, want, "{tag}");
        sheets::measure(want, 1., |layout, _| {
            let w = Window::new(Flow::setup(Facts::default(), &[]), Words::new(tag));
            let v = layout.build(&w);
            let picker = v
                .tree
                .get::<Combo>(v.node(Action::Language).unwrap())
                .unwrap();
            assert_eq!(picker.items(), expected.map(|e| e.1));
            assert_eq!(picker.selected(), expected.iter().position(|e| e.0 == want));
        })
    }
}

#[test]
fn a_release_shows_only_its_own_plain_notes_in_the_editor() {
    // Main has no Korean documents: there only the English entry is read. That dev has every twin is tests/test_korean.py's.
    let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs");
    let korean = match std::fs::read_to_string(docs.join("CHANGELOG.ko.md")) {
        Ok(log) => Some(log),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => panic!("{error}"),
    };
    let english = std::fs::read_to_string(docs.join("CHANGELOG.md")).unwrap();
    for (locale, log) in [("en", Some(english)), ("ko", korean)] {
        let Some(log) = log.as_deref() else { continue };
        assert_eq!(notes::section(log, "9.9.9"), None);
        for version in ["0.6.16-beta", "0.6.16-beta.3", "0.6.16"] {
            let section = notes::section(log, version).unwrap();
            assert!(section.starts_with(&format!("v{version} — ")));
            assert!(!section.contains("\n## v"));
            assert_eq!(notes::brief(&section, 3).lines().count(), 3);
            sheets::measure(locale, 1., |layout, _| {
                let c = Clock::at_moment(Duration::ZERO);
                let mut w = work::running(Flow::update(Facts::default(), false), &c);
                w.words = Words::new(locale);
                w.ask(&c, Some(section));
                let v = layout.build(&w);
                let editor = v.tree.get::<Log>(v.node(Action::Notes).unwrap()).unwrap();
                let text = editor.display();
                assert!(text.starts_with(&format!("v{version} — ")));
                for mark in ["](", "**", "`", "## ", "\n- ", "*Check"] {
                    assert!(!text.contains(mark), "{version} {mark}");
                }
                if version == "0.6.16" && log.contains("Check for updates") {
                    assert!(text.contains("Check for updates offers it"));
                }
            })
        }
    }
}
