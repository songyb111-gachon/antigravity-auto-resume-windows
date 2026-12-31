//! INST-6, the advanced half of car-config's tests/bughunt_install.rs: a purge names the compatibility data this edition
//! downloads and keeps in config.

use std::path::Path;
use std::sync::Arc;

use car_adv_codex::compatdata::{ADOPTED, DOWNLOAD};
use car_config::Links;
use car_config::paths::{OWNER_MARKER, Os, Paths};

#[derive(Debug)]
struct NoLinks;

impl Links for NoLinks {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
}

#[test]
fn a_purge_names_the_compatibility_data_of_this_edition() {
    let scratch = std::env::temp_dir().join(format!("car-purge-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let config = scratch.join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join(OWNER_MARKER), "marker").unwrap();
    for name in [ADOPTED, DOWNLOAD] {
        std::fs::write(config.join(name), "synthetic").unwrap();
    }
    let env = |name: &str| (name == "USERPROFILE").then(|| "C:\\Users\\ExampleUser".to_owned());
    let os = Os::here(false, Arc::new(NoLinks));
    let paths = Paths::new(scratch.to_str(), "C:\\root", &env, os).unwrap();
    let owned = paths.owned_state_files();
    let _ = std::fs::remove_dir_all(&scratch);
    for name in [ADOPTED, DOWNLOAD] {
        let tail = format!("\\{name}");
        assert!(
            owned.iter().any(|path| path.ends_with(&tail)),
            "{name} is left behind by a purge"
        );
    }
}
