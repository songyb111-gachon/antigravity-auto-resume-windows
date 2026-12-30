//! The published plugins the installer knows, against what each release's own setup writes (`rust/fixtures/published`).
use antigravity_plugin::payload;
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/published")
}

/// A published form that a template's change would lose has to be kept in `src/published.rs` or `payload.rs`.
#[test]
fn every_published_plugin_is_known_and_no_other() {
    let kept: Value =
        serde_json::from_slice(&fs::read(fixtures().join("plugins.json")).unwrap()).unwrap();
    let path = |key: &str| Path::new(kept[key].as_str().unwrap());
    let known = payload::originals(path("home"), path("plugin")).unwrap();
    let rows = kept["plugins"].as_array().unwrap();
    assert_eq!(known.len(), rows.len());
    for (known, row) in known.iter().zip(rows) {
        let files: BTreeMap<String, String> = serde_json::from_value(row["files"].clone()).unwrap();
        assert_eq!(*known, files, "{} {}", row["tag"], row["edition"]);
    }
    // Every release with a sample home is among them.
    for entry in fs::read_dir(fixtures()).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if entry.file_type().unwrap().is_dir() {
            assert!(rows.iter().any(|row| row["tag"] == *name), "{name}");
        }
    }
}
