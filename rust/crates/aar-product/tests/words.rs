//! The words of the app: the published Python catalogs and the ones compiled in for this product.

use std::collections::BTreeMap;
use std::path::Path;

/// Other words on purpose: the native app brings no Python, so it does not say that none is needed.
const OTHER: [&str; 1] = ["msg.not_installed_hint"];

/// Codex's own words for these are wrong here, whatever the language.
const OURS: [&str; 10] = [
    "field.notify_needs_you_policy",
    "installer.options.delete_saved_accounts",
    "installer.options.saved_accounts",
    "installer.uninstall.saved_accounts",
    "msg.toast_switch_not_finished_body",
    "overlay.app_server_unmatched",
    "reason.terminal_policy",
    "selfcheck.unpaired_after_update",
    "why.app_server_unmatched",
    "why.app_server_unmatched:named_engine",
];

fn published(locale: &str) -> BTreeMap<String, String> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/antigravity_auto_resume/locales")
        .join(format!("{locale}.json"));
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

#[test]
fn english_says_what_the_published_app_says() {
    let ours = car_words::l10n::catalog("en");
    let ours: BTreeMap<_, _> = ours.iter().collect();
    let differ: Vec<_> = published("en")
        .into_iter()
        .filter(|(key, text)| ours.get(key).is_none_or(|own| *own != text))
        .map(|(key, _)| key)
        .collect();
    assert_eq!(differ, OTHER);
}

#[test]
fn every_language_has_this_products_own_words() {
    let locales = car_words::l10n::available();
    assert_eq!(locales.len(), 22);
    for locale in locales {
        let ours = car_words::l10n::catalog(locale);
        let ours: BTreeMap<_, _> = ours.iter().collect();
        let published = published(locale);
        for key in OURS {
            assert_eq!(ours[&key.to_owned()], &published[key], "{locale} {key}");
        }
    }
}
