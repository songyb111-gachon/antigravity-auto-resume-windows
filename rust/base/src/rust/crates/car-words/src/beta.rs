//! Words the v0.6.27 betas added, read from the catalogs in `locales/` like every other word.
//!
//! Until seat catjson (the maintainer, 2026-12-09: one source per language, the JSON catalogs) this file held the betas'
//! words in its own tables and laid the translated ones into the Dashboard's strings ([`crate::interface::catalog`]).
//! They are now keys of every language's catalog, here and in the Python's (`src/codex_auto_resume/locales`), in the
//! same place and words (tests/test_catalog_copies.py), so the language checks read them like any other:
//! `power.unavailable.no_power_action` (O4), `reason.channel_not_taken` (P23), `selfcheck.unknown_label` and
//! `selfcheck.unknown_label.pointer` (NU5). A beta key a language has not been translated into yet is simply missing
//! from that language's catalog: [`crate::l10n::catalog`] lays every key over the English one, so English stands in.
//! What is left here is the one sentence the core composes from those words.

/// NU5: the self-check's line for a label of Codex's this version does not know, in `locale`: `kind` (`thread_source` or
/// `originator`) and `word` kept one run each, and `count` (how many conversations in the last day). With `pointer`, the
/// advanced edition's, which says which capability takes such conversations up. The product's own words only: a word
/// is a kind and a plain word `domain/skips.py` made, never a conversation's text.
pub fn label_text(locale: &str, kind: &str, word: &str, count: i64, pointer: bool) -> String {
    let key = if pointer {
        "selfcheck.unknown_label.pointer"
    } else {
        "selfcheck.unknown_label"
    };
    let run = |text: &str| crate::l10n::embedded(&car_machine::json::Value::from(text), locale);
    crate::l10n::text(
        key,
        locale,
        &[
            ("kind", run(kind)),
            ("word", run(word)),
            ("n", run(&count.to_string())),
        ],
    )
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words the betas added, now catalog keys (seat catjson).
    const MOVED: &[&str] = &[
        "power.unavailable.no_power_action",
        "reason.channel_not_taken",
        "selfcheck.unknown_label",
        "selfcheck.unknown_label.pointer",
    ];

    #[test]
    fn every_beta_word_is_in_every_catalog_in_its_own_language() {
        let english = crate::l10n::catalog("en");
        for key in MOVED {
            let sentence = english.get(*key).expect("the English catalog has it");
            for locale in crate::l10n::LOCALES {
                let said = crate::l10n::text(key, locale, &[]).expect("a sentence");
                assert!(!said.trim().is_empty(), "{key} {locale}");
                if *locale != "en" {
                    assert_ne!(&said, sentence, "{key} is English in {locale}");
                }
            }
        }
        // The Dashboard's power card's line follows the line it stands beside, as beta.rs laid it in.
        let keys: Vec<&String> = english.keys().collect();
        let at = keys
            .iter()
            .position(|key| *key == "power.unavailable.no_power_action")
            .expect("the turned-off line");
        assert_eq!(keys[at - 1], "power.unavailable.privilege");
    }

    #[test]
    fn the_unknown_label_line_is_filled_in_every_language_and_embeds_its_runs() {
        for locale in crate::l10n::LOCALES {
            let plain = label_text(locale, "thread_source", "brand_new", 12, false);
            for pointer in [false, true] {
                let said = label_text(locale, "thread_source", "brand_new", 12, pointer);
                assert!(
                    !said.contains('{') && !said.contains('}'),
                    "{locale}: {said}"
                );
                assert!(
                    said.contains("brand_new") && said.contains("thread_source"),
                    "{locale}: {said}"
                );
                assert!(said.contains("12"), "{locale}: {said}");
                if pointer {
                    assert!(
                        said.chars().count() > plain.chars().count() + 20,
                        "{locale}"
                    );
                }
            }
        }
        // A right-to-left language keeps each run in its own direction.
        let arabic = label_text("ar", "thread_source", "brand_new", 3, false);
        assert!(arabic.contains('\u{202a}'), "{arabic}");
        assert_eq!(
            label_text("en", "originator", "codex_next", 2, false),
            "Codex marks some of your conversations in a way this version does not know: originator codex_next (2 in the last day). They are not recovered."
        );
    }
}
