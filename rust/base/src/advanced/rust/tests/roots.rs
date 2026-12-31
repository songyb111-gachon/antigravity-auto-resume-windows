//! Source roots shared by the suspend and measurement guards.
use std::path::{Path, PathBuf};

pub fn libraries() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut roots = Vec::new();
    for entry in std::fs::read_dir(crates).expect("advanced crates") {
        let path = entry.expect("crate").path();
        if path.join("Cargo.toml").is_file()
            && !matches!(
                path.file_name().and_then(|s| s.to_str()),
                Some("car-adv-bin" | "car-adv-host")
            )
        {
            let src = path.join("src");
            assert!(src.join("lib.rs").is_file(), "missing {}", src.display());
            roots.push(src);
        }
    }
    assert!(roots.contains(&crates.join("car-adv/src")));
    roots
}
