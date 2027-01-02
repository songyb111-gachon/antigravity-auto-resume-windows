//! Compiles the canonical catalogs into ordered tables with a lookup index.

mod build_support;
#[path = "src/catalog_data.rs"]
mod catalog_data;
#[rustfmt::skip]
#[path = "src/vocab_gen.rs"]
mod vocab_gen;

use std::path::PathBuf;

// A product selects a complete directory at compile time. Missing translations
// fail the build rather than silently taking words from another product.
macro_rules! catalog {
    ($directory:literal; $($locale:literal),* $(,)?) => {
        &[$(($locale, concat!($directory, "/", $locale, ".json"),
             include_bytes!(concat!($directory, "/", $locale, ".json")) as &[u8])),*]
    };
}

const CODEX: &[(&str, &str, &[u8])] = catalog!["locales";
    "en", "ko", "ja", "zh-CN", "zh-TW", "es", "de", "fr", "pt-BR", "ru", "it", "tr", "pl", "uk",
    "vi", "id", "ar", "he", "fa", "cs", "hu", "th"
];

const SOURCES: &[(&str, &str, &[u8])] = CODEX;

/// The product's own words: one file per language beside `left-out.txt`, or Codex's own files (`locales/`).
const OWN: &str = include!("../car-brand/src/product.in").words;
const TITLE: &str = include!("../car-brand/src/product.in").name;

fn read(path: &str) -> Vec<u8> {
    println!("cargo:rerun-if-changed={path}");
    std::fs::read(path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The words of the product the names table is of, laid over Codex's.
fn lay_over(catalogs: &mut [(&'static str, catalog_data::Catalog)]) -> String {
    let list = OWN.replace("{locale}.json", "left-out.txt");
    let list = String::from_utf8(read(&list)).expect("UTF-8");
    let left_out: Vec<_> = list.lines().map(str::trim).collect();
    let mut english = None;
    for (locale, base) in catalogs {
        let path = OWN.replace("{locale}", locale);
        let own = build_support::parse(&path, &read(&path)).unwrap_or_else(|e| panic!("{e}"));
        let english = english.get_or_insert_with(|| own.clone());
        let missing: Vec<_> = english
            .keys()
            .filter(|key| !own.contains_key(*key))
            .collect();
        assert!(missing.is_empty(), "{path}: not translated: {missing:?}");
        let foreign = build_support::lay_over(base, &own, TITLE, &left_out);
        assert!(
            foreign.is_empty(),
            "{path}: these still speak of Codex; word them, or name them in left-out.txt: {foreign:?}"
        );
    }
    format!("{left_out:?}")
}

fn main() {
    println!("cargo:rerun-if-changed=src/catalog_data.rs");
    println!("cargo:rerun-if-changed=src/vocab_gen.rs");
    println!("cargo:rerun-if-changed=build_support.rs");
    assert!(
        SOURCES
            .iter()
            .map(|&(locale, _, _)| locale)
            .eq(vocab_gen::l10n::LOCALES.iter().copied())
    );
    let mut catalogs = Vec::new();
    for &(locale, path, bytes) in SOURCES {
        let name = format!("{locale}.json");
        println!("cargo:rerun-if-changed={path}");
        catalogs.push((
            locale,
            build_support::parse(&name, bytes).unwrap_or_else(|error| panic!("{error}")),
        ));
    }
    let omitted = if OWN != "locales/{locale}.json" {
        lay_over(&mut catalogs)
    } else {
        if TITLE != "Codex Auto Resume" {
            println!(
                "cargo:warning=the words are Codex's; the row `words` names this product's own"
            );
        }
        "[]".to_owned()
    };
    let mut generated = build_support::render(&catalogs).unwrap_or_else(|error| panic!("{error}"));
    generated.push_str(&format!("\npub const LEFT_OUT: &[&str] = &{omitted};\n"));
    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(output.join("catalogs.rs"), generated).expect("write compiled catalogs");
}
