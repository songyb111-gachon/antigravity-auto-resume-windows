//! The words of the app: the published Python catalogs and the ones compiled in for this product.

use std::collections::BTreeMap;
use std::path::Path;

/// Other words on purpose: the native app brings no Python, so it does not say that none is needed.
/// The shared engine fills in the quota program's word under a name of its own, and the shared window asks before a
/// Rescan with `confirm.rescan`, where the published window used the desktop's own question (see SAME).
const OTHER: [&str; 3] = ["check.desktop", "confirm.rescan", "msg.not_installed_hint"];

/// Words the shared window asks for under its own names, and the published ones they say.
const SAME: [(&str, &str); 8] = [
    ("compat.title", "desktop.title"),
    ("confirm.rescan", "desktop.rescan.confirm"),
    ("diag.plugin_copy.mismatch", "desktop.plugin.mismatch"),
    ("diag.plugin_copy.missing", "desktop.plugin.missing"),
    (
        "diag.plugin_copy.other_installation",
        "desktop.plugin.other_installation",
    ),
    ("diag.plugin_copy.unreadable", "desktop.plugin.unreadable"),
    ("diag.relay", "desktop.relay"),
    ("overview.relay", "desktop.relay"),
];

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
        for (key, from) in SAME {
            assert_eq!(ours[&key.to_owned()], &published[from], "{locale} {key}");
        }
        assert_eq!(
            ours[&"check.desktop".to_owned()],
            &published["check.desktop"].replace("{agy}", "{quota}"),
            "{locale}"
        );
    }
}

#[test]
fn memory_now_is_localized_distinct_from_peak_in_every_language() {
    let locales = car_words::l10n::available();
    assert_eq!(locales.len(), 22);
    for locale in locales {
        let now = car_words::l10n::text("diag.memory_now", locale, &[]).unwrap();
        let peak = car_words::l10n::text("diag.memory_peak", locale, &[]).unwrap();
        assert!(!now.trim().is_empty(), "{locale}");
        assert_ne!(now, peak, "{locale}");
    }
    assert_eq!(
        car_words::l10n::text("diag.memory_now", "en", &[]).as_deref(),
        Some("Current memory")
    );
    assert_eq!(
        car_words::l10n::text("diag.memory_now", "ko", &[]).as_deref(),
        Some("현재 메모리")
    );
}

fn foreign(sentence: &str) -> bool {
    let lower = sentence.to_lowercase();
    ["codex", "openai", "chatgpt"]
        .iter()
        .any(|word| lower.contains(word))
}

#[test]
fn the_page_has_its_own_words_before_english_fallback() {
    use car_control::mcp::panel::{panel_catalogs, panel_keys};
    use car_machine::{json::Value, pyval};
    let (keys, prefixes) = panel_keys();
    let pages = panel_catalogs();
    for &locale in car_words::l10n::LOCALES {
        let Value::Object(page) = pyval::get(&pages, locale).unwrap() else {
            panic!()
        };
        let source = published(locale);
        // English is the published app's. The other languages may hold a translation the core mended since.
        let ours: BTreeMap<_, _> = if locale == "en" {
            source.clone()
        } else {
            car_words::l10n::catalog(locale).into_iter().collect()
        };
        for key in source.keys() {
            if keys.contains(key) || prefixes.iter().any(|prefix| key.starts_with(prefix)) {
                assert_eq!(
                    page.get(key.as_str()).and_then(pyval::text),
                    Some(ours[key].as_str()),
                    "{locale} {key}"
                );
            }
        }
        for (key, value) in page {
            let key = key.as_str().unwrap();
            assert!(source.contains_key(key), "{locale} {key}");
            assert!(!car_words::l10n::LEFT_OUT.contains(&key), "{locale} {key}");
            assert!(!foreign(pyval::text(value).unwrap()), "{locale} {key}");
        }
    }
}

#[test]
fn foreign_names_are_confined_to_unused_catalog_entries() {
    let mut seen = std::collections::BTreeSet::new();
    for &locale in car_words::l10n::LOCALES {
        for (key, line) in car_words::l10n::catalog(locale) {
            if foreign(&line) {
                assert!(
                    car_words::l10n::LEFT_OUT.contains(&key.as_str()),
                    "{locale} {key}"
                );
                seen.insert(key);
            }
        }
    }
    // The page omits more keys than these. A new exception needs review even
    // when the key was already hidden for a different reason.
    let hidden = [
        "check.cloud",
        "check.codex",
        "check.home_default",
        "check.home_other",
        "check.homes_title",
        "check.summary.cloud",
        "compat.capability.engine_present",
        "compat.capability.projection_freshness",
        "compat.capability.usage_probe",
        "compat.engine",
        "compat.meaning.CHECKED",
        "compat.meaning.COMPATIBLE",
        "compat.meaning.FAILED_HERE",
        "compat.meaning.INCOMPATIBLE",
        "compat.meaning.VERIFIED",
        "compat.read.documented",
        "compat.route.app_server",
        "compat.route.meaning",
        "compat.route.queue",
        "compat.server",
        "compat.server.notice",
        "compat.status.engine_changed",
        "diag.engine",
        "diag.plugin_copy.advanced",
        "diag.plugin_copy.standard",
        "diag.state_access.codex_sandbox",
        "help.allow_agent_created_threads",
        "homes.add",
        "homes.alias",
        "homes.help",
        "homes.pick",
        "homes.state.duplicate",
        "homes.state.other_home",
        "homes.suggest.full",
        "homes.suggest.help",
        "homes.suggest.line",
        "homes.suggest.switch",
        "homes.title",
        "homes.unmeasured",
        "installer.done.plugin_left",
        "installer.step.codex",
        "installer.step.codex_wait",
        "installer.steps.codex",
        "installer.steps.codex_wait",
        "overview.engine",
        "panel.start_ends_with_codex",
        "panel.start_may_end_with_codex",
        "reason.channel_not_taken",
        "selfcheck.held_elsewhere",
        "selfcheck.locks_unread",
        "selfcheck.stale_database",
        "why.home_removed",
    ];
    assert!(seen.iter().map(String::as_str).eq(hidden), "{seen:?}");
    assert!(foreign("CoDeX") && foreign("OPENAI") && foreign("ChatGPT"));
    assert!(!foreign("Antigravity Auto Resume"));
}
