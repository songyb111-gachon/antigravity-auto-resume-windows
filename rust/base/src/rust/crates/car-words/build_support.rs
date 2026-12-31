//! Validation and deterministic Rust source rendering shared by the build and its fixture tests.

use std::fmt::Write;

use crate::catalog_data::{Catalog, CatalogError, placeholders, read_catalog};

pub fn parse(name: &str, bytes: &[u8]) -> Result<Catalog, CatalogError> {
    // Use the disk reader first for the exact refusal class/text, including duplicate keys.
    let checked = read_catalog(name, bytes)?;
    let serde_json::Value::Object(object) = serde_json::from_slice(bytes)
        .map_err(|_| CatalogError(format!("{name} is not JSON (not_json)")))?
    else {
        return Err(CatalogError(format!(
            "{name} does not hold an object of key to string"
        )));
    };
    // serde_json's preserve_order feature keeps the input order. Check it against the reference reader.
    let parsed: Catalog = object
        .into_iter()
        .map(|(key, value)| (key, value.as_str().expect("validated string").to_owned()))
        .collect();
    if parsed.iter().ne(checked.iter()) {
        return Err(CatalogError(format!(
            "{name}: catalog representation differs"
        )));
    }
    Ok(parsed)
}

/// How a sentence that speaks of the app itself is known: the product's own words may hold none of these.
pub const CODEX_WORDS: [&str; 8] = [
    "codex",
    "openai",
    "app_server",
    "app-server",
    "app server",
    "rollout",
    "state_5",
    "agents.md",
];

/// Another product's words laid over Codex's: `own` replaces and adds, and our own name in what is left becomes `title`.
/// What then still speaks of Codex has to be in `left_out`, the keys whose place the product does not show; the rest is
/// given back, because a sentence of another product is never taken in silence.
pub fn lay_over(base: &mut Catalog, own: &Catalog, title: &str, left_out: &[&str]) -> Vec<String> {
    for text in base.values_mut() {
        *text = text.replace("Codex Auto Resume", title);
    }
    for (key, text) in own {
        base.insert(key.clone(), text.clone());
    }
    let speaks = |text: &str| {
        let text = text.to_lowercase();
        CODEX_WORDS.iter().any(|word| text.contains(word))
    };
    base.iter()
        .filter(|(key, text)| speaks(text) && !left_out.contains(&key.as_str()))
        .map(|(key, _)| key.clone())
        .collect()
}

// Store each text once, with a boundary byte between adjacent entries. The offset
// table gives exact UTF-8 slices even if a catalog string itself contains a NUL.
fn texts(
    output: &mut String,
    values: impl Iterator<Item = impl AsRef<str>>,
) -> Result<(), CatalogError> {
    output.push_str("CompiledTexts { blob: concat!(\n");
    let mut length = 0_usize;
    let mut offsets = vec![0_u32];
    for text in values {
        let text = text.as_ref();
        for part in text.split('\0') {
            writeln!(output, "        {part:?}, \"\\x00\",").unwrap();
        }
        length += text.len() + 1;
        offsets.push(
            u32::try_from(length).map_err(|_| CatalogError("catalog text too large".into()))?,
        );
    }
    output.push_str("    ), offsets: &[");
    for offset in offsets {
        write!(output, "{offset},").unwrap();
    }
    output.push_str("] }");
    Ok(())
}

pub fn render(catalogs: &[(&str, Catalog)]) -> Result<String, CatalogError> {
    let Some(("en", english)) = catalogs.first() else {
        return Err(CatalogError("en.json is unreadable".into()));
    };
    let mut output = String::from("static KEYS: CompiledTexts = ");
    texts(&mut output, english.keys())?;
    output.push_str(";\nstatic CATALOGS: &[CompiledCatalog] = &[\n");
    for (locale, entries) in catalogs {
        for (key, text) in english {
            let translated = entries
                .get(key)
                .ok_or_else(|| CatalogError(format!("{locale}.json: missing English key {key}")))?;
            if placeholders(text) != placeholders(translated) {
                return Err(CatalogError(format!(
                    "{locale}.json: placeholder mismatch for {key}"
                )));
            }
        }
        if let Some(key) = entries.keys().find(|key| !english.contains_key(*key)) {
            return Err(CatalogError(format!(
                "en.json: missing key {key} present in {locale}.json"
            )));
        }
        write!(
            output,
            "    CompiledCatalog {{ locale: {locale:?}, keys: &["
        )
        .unwrap();
        for key in entries.keys() {
            let index = u16::try_from(english.get_index_of(key).expect("checked key"))
                .map_err(|_| CatalogError(format!("{locale}.json: too many keys")))?;
            write!(output, "{index},").unwrap();
        }
        output.push_str("], values: ");
        texts(&mut output, entries.values())?;
        output.push_str(", sorted: &[");
        let mut sorted: Vec<_> = (0..entries.len()).collect();
        sorted.sort_by_key(|&index| entries.get_index(index).unwrap().0);
        for i in sorted {
            let i = u16::try_from(i)
                .map_err(|_| CatalogError(format!("{locale}.json: too many keys")))?;
            write!(output, "{i},").unwrap();
        }
        output.push_str("] },\n");
    }
    output.push_str("];\n");
    Ok(output)
}
