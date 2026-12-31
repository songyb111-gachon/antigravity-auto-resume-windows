use std::path::{Path, PathBuf};

pub(crate) struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(label: &str) -> Self {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target/scratch")
            .join(format!("facts-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

pub fn facts() -> serde_json::Value {
    serde_json::from_str(include_str!("../tests/facts.json")).unwrap()
}
