//! Compile the optional log sentences. A build without the row opens no catalog.
#[macro_use]
#[path = "../car-brand/src/literal.rs"]
mod literal;
#[rustfmt::skip]
#[path = "src/logbook_gen.rs"]
mod logbook_gen;
mod log_words;
#[path = "src/recorded.rs"]
mod recorded;

use std::io::Read;
use std::path::PathBuf;

fn render(path: &str, extra_skips: &str) -> Result<String, String> {
    if path.is_empty() {
        return Ok("{ let _ = (code, reason); None }\n".into());
    }
    let mut source = String::from("match (code, reason) {\n");
    println!("cargo:rerun-if-changed={path}");
    let mut raw = String::new();
    let limit = 1_000_000;
    let size = std::fs::File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_string(&mut raw))
        .map_err(|e| format!("{path}: {e}"))?;
    if size > limit as usize {
        return Err(format!("{path}: log words exceed {limit} bytes"));
    }
    let words = log_words::replacements(&raw, extra_skips).map_err(|e| format!("{path}: {e}"))?;
    for (key, sentence) in words {
        let (code, reason) = key
            .split_once('/')
            .map_or((key.as_str(), None), |(c, r)| (c, Some(r)));
        source.push_str(&format!("({code:?}, {reason:?}) => Some({sentence:?}),\n"));
    }
    source.push_str("_ => None,\n}\n");
    Ok(source)
}

fn main() -> Result<(), String> {
    let source = render(product_text!(log_words, ""), product_text!(extra_skips, ""))?;
    let out = PathBuf::from(std::env::var_os("OUT_DIR").ok_or("missing OUT_DIR")?);
    std::fs::write(out.join("log_words.rs"), source).map_err(|e| e.to_string())
}
