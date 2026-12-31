//! Shared parser and validation rules for disk and build-time catalogs.

use car_machine::compat::decode;
use car_machine::json::Value;
use indexmap::IndexMap;

/// A catalog file is not usable. Raised at load time, never at lookup time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogError(pub String);

impl std::fmt::Display for CatalogError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for CatalogError {}

/// A catalog: keys in the order the file (and then each layer's new keys) gives them.
pub type Catalog = IndexMap<String, String>;

/// `repr()` of a short text, as the Python's messages quote a key.
fn quoted(text: &str) -> String {
    let single = text.contains('\'') && !text.contains('"');
    let quote = if single { '"' } else { '\'' };
    let mut out = String::from(quote);
    for each in text.chars() {
        match each {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// `read_catalog(path)` for the bytes of one file named `name`: UTF-8 JSON, one object, every value text, no key twice.
pub fn read_catalog(name: &str, raw: &[u8]) -> Result<Catalog, CatalogError> {
    let not_json = |why: &str| CatalogError(format!("{name} is not JSON ({why})"));
    if raw.starts_with(b"\xEF\xBB\xBF") {
        return Err(not_json("Unexpected UTF-8 BOM"));
    }
    let loaded = match decode(raw, usize::MAX) {
        Ok(value) => value,
        Err(refused) if refused.code == "duplicate_key" => {
            return Err(CatalogError("duplicate key".into()));
        }
        Err(refused) => return Err(not_json(refused.code)),
    };
    let Value::Object(map) = &loaded else {
        return Err(CatalogError(format!(
            "{name} does not hold an object of key to string"
        )));
    };
    let mut found = Catalog::with_capacity(map.len());
    for (key, value) in map {
        let key = String::from_utf8_lossy(key.as_bytes()).into_owned();
        match value {
            Value::Str(text) => {
                found.insert(key, String::from_utf8_lossy(text.as_bytes()).into_owned());
            }
            _ => {
                return Err(CatalogError(format!(
                    "{name}: {} is not text",
                    quoted(&key)
                )));
            }
        }
    }
    Ok(found)
}

/// `placeholders(value)`: the `{name}` placeholders in one string, a name being `[a-z_][a-z0-9_]*`; sorted, once each.
pub fn placeholders(value: &str) -> Vec<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut found: Vec<String> = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        if chars[at] == '{'
            && chars
                .get(at + 1)
                .is_some_and(|each| each.is_ascii_lowercase() || *each == '_')
        {
            let mut end = at + 2;
            while chars.get(end).is_some_and(|each| {
                each.is_ascii_lowercase() || each.is_ascii_digit() || *each == '_'
            }) {
                end += 1;
            }
            if chars.get(end) == Some(&'}') {
                let name: String = chars[at + 1..end].iter().collect();
                if !found.contains(&name) {
                    found.push(name);
                }
                at = end + 1;
                continue;
            }
        }
        at += 1;
    }
    found.sort();
    found
}
