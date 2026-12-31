//! Seat catjson: every word car-words puts in front of a person, as one JSON table, so a change to where the words live
//! can be shown to change none of them (`python -X utf8 tests/rustdiff/words_table.py`, which runs this before and after
//! and compares).
//!
//!     cargo run -q -p car-words --example words_table -- <out.json>
//!
//! The table, for each of the 22 locales:
//! * `text` - every key the core reads, with its sentence as the core reads it (`l10n::text`, nothing filled in);
//! * `strings` - the Dashboard's strings, the bridge's `strings` (`interface::catalog`), key and sentence in their order;
//! * `label` - the self-check's line for an unknown label of Codex's (`label_text`), both editions' forms, filled in.

use car_machine::json::{Map, Str, Value, to_string};
use car_words::{interface, l10n};

/// A key's sentence in `locale` as the core reads it. (Before seat catjson moved the betas' words into the catalogs, a
/// key the catalog lacked was read from beta.rs's tables: `.or_else(|| car_words::beta::text(key, locale, &[]))`.)
fn core_text(key: &str, locale: &str) -> Option<String> {
    l10n::text(key, locale, &[])
}

/// Every key the core reads: the catalogs' (English holds every key). (Before seat catjson, beta.rs's `EN` and
/// `TRANSLATED` keys were added to these.)
fn keys() -> Vec<String> {
    l10n::catalog("en").keys().cloned().collect()
}

fn pair(key: &str, value: Value) -> Value {
    Value::Array(vec![Value::from(key), value])
}

fn main() {
    let out = std::env::args().nth(1).expect("the table's path");
    let keys = keys();
    let mut table = Map::new();
    for locale in l10n::LOCALES {
        let mut text = Map::new();
        for key in &keys {
            let said = core_text(key, locale).map_or(Value::Null, Value::from);
            text.insert(Str::from(key.as_str()), said);
        }
        let environ = |name: &str| (name == l10n::ENV_LANG).then(|| (*locale).to_owned());
        let windows = Vec::new;
        let strings = interface::catalog(&environ, &windows)
            .into_iter()
            .map(|(key, value)| pair(&key, Value::from(value)))
            .collect();
        let mut label = Map::new();
        for (kind, word, count) in [
            ("thread_source", "brand_new", 12),
            ("originator", "codex_next", 2),
        ] {
            for pointer in [false, true] {
                let said = car_words::beta::label_text(locale, kind, word, count, pointer);
                label.insert(
                    Str::from(format!("{kind} {word} {count} pointer={pointer}")),
                    Value::from(said),
                );
            }
        }
        let mut each = Map::new();
        each.insert(Str::from("text"), Value::Object(text));
        each.insert(Str::from("strings"), Value::Array(strings));
        each.insert(Str::from("label"), Value::Object(label));
        table.insert(Str::from(*locale), Value::Object(each));
    }
    let options = car_machine::json::Options::new()
        .ensure_ascii(false)
        .indent(1);
    let written = to_string(&Value::Object(table), &options).expect("a JSON table");
    std::fs::write(&out, written + "\n").expect("the table is written");
}
