//! `l10n.py`: one catalog per language, one way to look a string up, one language to fall back to.
//!
//! * **Which language** - `resolve` takes what the user stored (`"system"` or a locale id) and turns it into exactly
//!   one locale; `"system"` reads what the desktop app reads (the Windows preferred UI languages, which only
//!   car-platform can ask, so they are handed in).
//! * **Which tag means which catalog** - `normalize` is the single place that maps a BCP-47-ish tag to a shipped
//!   locale; `None` is a language this product does not have.
//! * **What happens to a key a translator has not reached yet** - English is the source and every other catalog is a
//!   layer over it, so a missing key is impossible at runtime.
//!
//! The catalogs are compiled from the JSON files in `locales/` beside this crate. Nothing here reaches the network.

use std::sync::{Mutex, OnceLock, PoisonError};

use car_machine::json::Value;
use car_machine::pytext::{py_str, strip};

use crate::bidi_tables::{ARABIC_LETTER, LEFT_TO_RIGHT, RIGHT_TO_LEFT as RIGHT_TO_LEFT_CLASS};
use crate::vocab_gen::l10n as table;

/// The environment override the whole product honours, kept at its original name.
pub const ENV_LANG: &str = table::ENV_LANG;
/// The languages the product's own interface has a catalog for; English first.
pub const LOCALES: &[&str] = table::LOCALES;
pub const DEFAULT: &str = table::DEFAULT;
/// Languages with a complete catalog that a release does not offer (none now).
pub const HELD: &[&str] = table::HELD;
/// The languages a person can choose and Windows can reach: every catalog but the held ones.
pub const OFFERED: &[&str] = table::OFFERED;
/// The catalogs written right to left.
pub const RIGHT_TO_LEFT: &[&str] = table::RIGHT_TO_LEFT;
pub const SYSTEM: &str = table::SYSTEM;
pub const CHOICES: &[&str] = table::CHOICES;

pub use crate::catalog_data::{Catalog, CatalogError, placeholders, read_catalog};

struct CompiledTexts {
    blob: &'static str,
    offsets: &'static [u32],
}

impl CompiledTexts {
    fn get(&self, index: usize) -> &'static str {
        let start = self.offsets[index] as usize;
        let end = self.offsets[index + 1] as usize - 1;
        &self.blob[start..end]
    }
}

struct CompiledCatalog {
    locale: &'static str,
    keys: &'static [u16],
    values: CompiledTexts,
    sorted: &'static [u16],
}

impl CompiledCatalog {
    fn entries(&self) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        self.keys
            .iter()
            .enumerate()
            .map(|(index, &key)| (KEYS.get(usize::from(key)), self.values.get(index)))
    }

    fn get(&self, key: &str) -> Option<&'static str> {
        let index = self
            .sorted
            .binary_search_by_key(&key, |&i| KEYS.get(usize::from(self.keys[usize::from(i)])))
            .ok()?;
        Some(self.values.get(usize::from(self.sorted[index])))
    }
}

include!(concat!(env!("OUT_DIR"), "/catalogs.rs"));

fn compiled(locale: &str) -> Option<&'static CompiledCatalog> {
    CATALOGS.iter().find(|table| table.locale == locale)
}

fn english() -> &'static CompiledCatalog {
    &CATALOGS[0]
}

/// Every catalog key in the order of the English source, overlaid with the chosen locale's words.
pub fn catalog(locale: &str) -> Catalog {
    let mut result: Catalog = english()
        .entries()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
    if let Some(selected) = compiled(locale).filter(|table| table.locale != DEFAULT) {
        for (key, value) in selected.entries() {
            result.insert(key.to_owned(), value.to_owned());
        }
    }
    result
}

// ---------------------------------------------------------------- which language
const LANGUAGE_HOME: &[(&str, &str)] = &[
    ("en", "en"),
    ("ko", "ko"),
    ("ja", "ja"),
    ("es", "es"),
    ("de", "de"),
    ("fr", "fr"),
    ("pt", "pt-BR"),
    ("ru", "ru"),
    ("it", "it"),
    ("tr", "tr"),
    ("pl", "pl"),
    ("uk", "uk"),
    ("vi", "vi"),
    ("id", "id"),
    ("in", "id"),
    ("ar", "ar"),
    ("he", "he"),
    ("iw", "he"),
    ("fa", "fa"),
    ("cs", "cs"),
    ("hu", "hu"),
    ("th", "th"),
];

/// `normalize(tag)`: the offered locale a language tag belongs to, or `None` if this product has none.
pub fn normalize(tag: &str) -> Option<&'static str> {
    let replaced = strip(tag).replace('_', "-");
    let parts: Vec<&str> = replaced
        .split('-')
        .filter(|part| !part.is_empty())
        .collect();
    let language = parts.first()?.to_lowercase();
    let rest: Vec<String> = parts[1..].iter().map(|part| part.to_lowercase()).collect();
    if language == "zh" {
        for part in &rest {
            if part == "hant" || matches!(part.as_str(), "tw" | "hk" | "mo") {
                return Some("zh-TW");
            }
            if part == "hans" {
                return Some("zh-CN");
            }
        }
        return Some("zh-CN");
    }
    let home = LANGUAGE_HOME
        .iter()
        .find(|(each, _)| *each == language)
        .map(|(_, home)| *home)?;
    OFFERED.iter().copied().find(|offered| *offered == home)
}

/// The environment as a lookup: a name's value, or none.
pub type Environ<'a> = &'a dyn Fn(&str) -> Option<String>;

/// `preferred_languages(environ)`: the override, else the Windows user's preferred UI languages (`windows`, asked
/// of the platform by the caller), else the POSIX variables.
pub fn preferred_languages(environ: Environ, windows: &dyn Fn() -> Vec<String>) -> Vec<String> {
    let override_ = environ(ENV_LANG).unwrap_or_default();
    let override_ = strip(&override_);
    if !override_.is_empty() {
        return vec![override_.to_owned()];
    }
    let tags = windows();
    if !tags.is_empty() {
        return tags;
    }
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        let value = environ(name).unwrap_or_default();
        let value = strip(&value);
        if !value.is_empty() && value != "C" && value != "POSIX" {
            let head = value.split('.').next().unwrap_or("");
            return vec![head.replace('_', "-")];
        }
    }
    Vec::new()
}

/// `from_system(environ)`: the locale Windows asks for, or English. Only the most preferred language counts.
pub fn from_system(environ: Environ, windows: &dyn Fn() -> Vec<String>) -> &'static str {
    match preferred_languages(environ, windows).first() {
        Some(tag) => normalize(tag).unwrap_or(DEFAULT),
        None => DEFAULT,
    }
}

/// `resolve(preference, environ)`: the one locale to render in, from what the user stored. `preference` is the
/// stored value where it is text; anything else (`None`) follows Windows.
pub fn resolve(
    preference: Option<&str>,
    environ: Environ,
    windows: &dyn Fn() -> Vec<String>,
) -> &'static str {
    if let Some(stored) = preference {
        let chosen = strip(stored);
        if !chosen.is_empty() && chosen != SYSTEM {
            if let Some(offered) = OFFERED.iter().copied().find(|each| *each == chosen) {
                return offered;
            }
            return normalize(chosen).unwrap_or(DEFAULT);
        }
    }
    from_system(environ, windows)
}

// ---------------------------------------------------------------- preference
fn preference_cell() -> &'static Mutex<String> {
    static PREFERENCE: OnceLock<Mutex<String>> = OnceLock::new();
    PREFERENCE.get_or_init(|| Mutex::new(SYSTEM.to_owned()))
}

/// `set_preference(value)`: adopt a stored Interface language; anything unrecognised is `system`. Returns the
/// locale it now resolves to.
pub fn set_preference(
    value: Option<&str>,
    environ: Environ,
    windows: &dyn Fn() -> Vec<String>,
) -> &'static str {
    let adopted = value
        .filter(|each| CHOICES.contains(each))
        .unwrap_or(SYSTEM)
        .to_owned();
    *preference_cell()
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = adopted;
    current(environ, windows)
}

/// `preference()`.
pub fn preference() -> String {
    preference_cell()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// `current(environ)`: the locale this process renders in right now.
pub fn current(environ: Environ, windows: &dyn Fn() -> Vec<String>) -> &'static str {
    resolve(Some(&preference()), environ, windows)
}

/// `ENDONYMS[locale]`: each language named in itself.
pub fn endonym(locale: &str) -> Option<&'static str> {
    table::ENDONYMS
        .get(locale)
        .and_then(car_machine::vocab::Node::as_str)
}

/// `offered_endonyms()`: the names a surface labels its language pickers with, the OFFERED languages' only.
pub fn offered_endonyms() -> Vec<(&'static str, &'static str)> {
    OFFERED
        .iter()
        .filter_map(|locale| endonym(locale).map(|name| (*locale, name)))
        .collect()
}

// ---------------------------------------------------------------- strings
/// `fill(value, **fields)`: `value` with every `{name}` the caller supplies filled in, one after another in the order
/// given, and nothing else touched.
pub fn fill(value: &str, fields: &[(&str, String)]) -> String {
    let mut text = value.to_owned();
    for (name, supplied) in fields {
        text = text.replace(&format!("{{{name}}}"), supplied);
    }
    text
}

/// `text(key, locale, **fields)`: one string, formatted; a key the catalog lacks is a KeyError (`None`).
pub fn text(key: &str, locale: &str, fields: &[(&str, String)]) -> Option<String> {
    compiled(locale)
        .and_then(|table| table.get(key))
        .or_else(|| english().get(key))
        .map(|value| fill(value, fields))
}

/// `messages(locale)`: the plugin's own sentences in one locale, keyed without their `msg.` prefix.
pub fn messages(locale: &str) -> Catalog {
    catalog(locale)
        .into_iter()
        .filter_map(|(key, value)| {
            key.strip_prefix("msg.")
                .map(|short| (short.to_owned(), value))
        })
        .collect()
}

/// `message(key, environ)`: one of the plugin's own sentences, in the language this process speaks.
pub fn message(key: &str, environ: Environ, windows: &dyn Fn() -> Vec<String>) -> Option<String> {
    text(&format!("msg.{key}"), current(environ, windows), &[])
}

// ---------------------------------------------------------------- direction
const LEFT_TO_RIGHT_EMBEDDING: char = '\u{202a}';
const RIGHT_TO_LEFT_EMBEDDING: char = '\u{202b}';
const POP: char = '\u{202c}';

/// `right_to_left(locale)`: whether a surface in `locale` is drawn right to left.
pub fn right_to_left(locale: &str) -> bool {
    RIGHT_TO_LEFT.contains(&locale)
}

fn in_ranges(table: &[(u32, u32)], point: u32) -> bool {
    table
        .binary_search_by(|&(low, high)| {
            if point < low {
                std::cmp::Ordering::Greater
            } else if point > high {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// The bidirectional class of a character, as far as the first-strong rule needs it: `L`, `R` (R or AL), or none.
pub fn strong(each: char) -> Option<char> {
    let point = each as u32;
    if in_ranges(LEFT_TO_RIGHT, point) {
        Some('L')
    } else if in_ranges(RIGHT_TO_LEFT_CLASS, point) || in_ranges(ARABIC_LETTER, point) {
        Some('R')
    } else {
        None
    }
}

/// `first_strong(value)`: "L" or "R" by the first character of `str(value)` with a direction of its own (Unicode's
/// rule P2), none when it has none.
pub fn first_strong(value: &Value) -> Option<char> {
    py_str(value).chars().find_map(strong)
}

/// `embedded(value, locale)`: `value` kept one run inside a sentence of `locale`: in a right-to-left language embedded
/// in its own first strong direction (left to right when it has none); otherwise itself.
pub fn embedded(value: &Value, locale: &str) -> String {
    let text = py_str(value);
    if !right_to_left(locale) || text.is_empty() {
        return text;
    }
    let mark = if first_strong(value) == Some('R') {
        RIGHT_TO_LEFT_EMBEDDING
    } else {
        LEFT_TO_RIGHT_EMBEDDING
    };
    format!("{mark}{text}{POP}")
}

/// `available()`: the locales that have a catalog shipped, which is every one of them.
pub fn available() -> Vec<&'static str> {
    LOCALES
        .iter()
        .copied()
        .filter(|locale| compiled(locale).is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(locale: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("locales")
            .join(format!("{locale}.json"));
        std::fs::read_to_string(path).unwrap()
    }

    fn none(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn every_locale_has_its_catalog_and_english_has_every_key() {
        assert_eq!(available(), LOCALES);
        let english = catalog("en");
        assert!(english.len() > 1000);
        for locale in LOCALES {
            let layered = catalog(locale);
            assert_eq!(layered.len(), english.len(), "{locale}");
            let raw = read_catalog(&format!("{locale}.json"), source(locale).as_bytes()).unwrap();
            let table = compiled(locale).unwrap();
            assert_eq!(
                table.entries().collect::<Vec<_>>(),
                raw.iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect::<Vec<_>>()
            );
            let mut wanted = read_catalog("en.json", source("en").as_bytes()).unwrap();
            for (key, value) in raw {
                wanted.insert(key, value);
            }
            assert_eq!(
                layered.iter().collect::<Vec<_>>(),
                wanted.iter().collect::<Vec<_>>()
            );
            for (key, value) in wanted {
                assert_eq!(text(&key, locale, &[]).as_deref(), Some(value.as_str()));
            }
        }
    }

    #[test]
    fn tags() {
        assert_eq!(normalize("ko-KR"), Some("ko"));
        assert_eq!(normalize("zh-Hant-TW"), Some("zh-TW"));
        assert_eq!(normalize("zh"), Some("zh-CN"));
        assert_eq!(normalize("pt_PT"), Some("pt-BR"));
        assert_eq!(normalize("xx"), None);
        assert_eq!(normalize(""), None);
        assert_eq!(resolve(Some("ko"), &none, &Vec::new), "ko");
        assert_eq!(resolve(Some("KO-kr"), &none, &Vec::new), "ko");
        assert_eq!(resolve(Some("klingon"), &none, &Vec::new), "en");
        assert_eq!(resolve(None, &none, &|| vec!["de-AT".to_owned()]), "de");
    }

    #[test]
    fn filling_and_placeholders() {
        assert_eq!(placeholders("{b} {{a}} {a_1} {1} {B}"), ["a", "a_1", "b"]);
        assert_eq!(
            fill("{a}{b}", &[("a", "{b}".to_owned()), ("b", "x".to_owned())]),
            "xx"
        );
    }

    #[test]
    fn embedding() {
        let version = Value::from("0.6.1");
        assert_eq!(embedded(&version, "ar"), "\u{202a}0.6.1\u{202c}");
        assert_eq!(embedded(&version, "en"), "0.6.1");
        assert_eq!(
            embedded(&Value::from("\u{5d0}b"), "he"),
            "\u{202b}\u{5d0}b\u{202c}"
        );
    }

    #[test]
    fn a_catalog_is_held_to_its_rules() {
        assert!(read_catalog("x.json", b"{\"a\": 1}").is_err());
        assert!(read_catalog("x.json", b"{\"a\": \"1\", \"a\": \"2\"}").is_err());
        assert!(read_catalog("x.json", b"[]").is_err());
        assert!(read_catalog("x.json", b"\xEF\xBB\xBF{}").is_err());
        assert!(read_catalog("x.json", b"{\"a\": \"1\"}").is_ok());
    }

    #[test]
    fn a_panic_while_a_process_lock_is_held_leaves_the_words_readable() {
        // D15: a boundary may poison the preference lock. Compiled catalogs remain readable,
        // and the next preference read must recover from the poisoned lock.
        let poisoned = std::panic::catch_unwind(|| {
            let _preference = preference_cell().lock();
            panic!("a panic under the preference lock");
        });
        assert!(poisoned.is_err());
        assert!(preference_cell().is_poisoned());
        assert!(text("app.name", "en", &[]).is_some() || catalog("en").len() > 1000);
        let _ = preference();
    }
}
