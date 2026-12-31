//! The review of v0.6.29 step R4: lookups in the compiled tables that miss, nearly miss, or run while the language changes.

use car_words::l10n;

fn none(_: &str) -> Option<String> {
    None
}

#[test]
fn a_key_that_nearly_matches_is_no_key_in_any_language() {
    let english = l10n::catalog("en");
    for locale in l10n::LOCALES
        .iter()
        .copied()
        .chain(["", "KO", " ko", "xx", "한국어"])
    {
        let words = l10n::catalog(locale);
        for (key, value) in &words {
            assert_eq!(
                l10n::text(key, locale, &[]).as_ref(),
                Some(value),
                "{locale} {key}"
            );
            for near in [
                format!("{key}\0"),
                format!("{key} "),
                format!("\0{key}"),
                key[..key.len() - 1].to_owned(),
                key.to_uppercase(),
            ] {
                assert_eq!(
                    l10n::text(&near, locale, &[]).as_ref(),
                    words.get(&near),
                    "{locale} {near:?}"
                );
            }
        }
        for missing in ["", "\0", "~", "\u{10ffff}", "키"] {
            assert_eq!(l10n::text(missing, locale, &[]), None);
        }
        if !l10n::LOCALES.contains(&locale) {
            assert!(words.iter().eq(english.iter()), "{locale:?} is not English");
        }
    }
}

#[test]
fn words_read_while_the_language_changes_are_of_one_language() {
    let said: Vec<String> = ["en", "ko", "ar"]
        .map(|locale| l10n::text("action.cancel", locale, &[]).unwrap())
        .to_vec();
    std::thread::scope(|scope| {
        for seat in 0..4 {
            let said = &said;
            scope.spawn(move || {
                for turn in 0..2000 {
                    let locale = ["en", "ko", "ar"][(turn + seat) % 3];
                    l10n::set_preference(Some(locale), &none, &Vec::new);
                    let now = l10n::current(&none, &Vec::new);
                    assert!(said.contains(&l10n::text("action.cancel", now, &[]).unwrap()));
                }
            });
        }
    });
}

#[test]
fn usage_windows_use_the_catalogs_short_units_for_one_and_many() {
    for (locale, units) in [
        ("es", ["min", "h", "d"]),
        ("pt-BR", ["min", "h", "d"]),
        ("de", ["Min.", "Std.", "Tg."]),
    ] {
        let say = |key: &str, fields: &[(&str, String)]| l10n::text(key, locale, fields).unwrap();
        for (size, unit) in [1, 60, 1440].into_iter().zip(units) {
            for n in [1, 2] {
                let shown =
                    car_words::words::window_name(&car_machine::json::Value::from(n * size), &say);
                assert_eq!(shown, format!("{n} {unit}"), "{locale}");
            }
        }
    }
}
