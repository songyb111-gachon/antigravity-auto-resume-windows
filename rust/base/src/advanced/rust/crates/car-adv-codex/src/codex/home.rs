//! Codex home selection and host detection shared by the runtime and its sessions.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

use car_adv_machine::raised::Raised;
use car_codex::source::LocalSource;
use car_config::Paths;
use car_machine::json::Value;

/// `car_config::Links` over car-platform's link test (what the product's paths are made with).
#[derive(Debug)]
pub struct PlatformLinks;

impl car_config::Links for PlatformLinks {
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
}

/// `inuse.home(paths)`: the Codex home the watcher told, else CODEX_HOME's as the watcher finds it; the reference's
/// raise (`ConfigError`, `OSError`) where none can be named.
pub fn codex_home(paths: &Paths) -> Result<String, Raised> {
    if let Some(home) = CODEX_HOME.get() {
        return home(paths);
    }
    let env = |name: &str| std::env::var(name).ok();
    let os = car_config::Os::here(false, Arc::new(PlatformLinks));
    crate::codex::inuse::home(Some(&paths.home), &env, &os).map_err(Raised::new)
}

/// A Codex home that answers [`codex_home`] instead of the told home and CODEX_HOME's.
pub type CodexHome = dyn Fn(&Paths) -> Result<String, Raised> + Send + Sync;

static CODEX_HOME: std::sync::OnceLock<Box<CodexHome>> = std::sync::OnceLock::new();

/// A test seam, given once: the advanced proxy (advserve `ops_proxy4b2`) answers [`codex_home`] from the test's own
/// scratch home only, and refuses otherwise, so no read under the proxy reaches this PC's Codex home. The product
/// installs none (the told home, else CODEX_HOME's, as before).
pub fn install_codex_home(home: Box<CodexHome>) {
    let _ = CODEX_HOME.set(home);
}

/// car-codex's reader of the system (`PolicyOs`), as every reader of a Codex home here is made in the product.
pub fn codex_os() -> crate::codex::turns::SharedOs {
    Arc::new(car_codex::system::PolicyOs)
}

/// What each file said, kept while its size and time stay as they were: a waiting conversation is asked about at every
/// look and at every refresh of the page, and one here is over a gigabyte. A file that could not be read said nothing,
/// and nothing about it is kept: another program letting go of it moves neither its size nor its time (bug hunt ADVE-5).
type Read = HashMap<String, (u64, SystemTime, bool)>;
const READ_FILES: usize = 256;

pub fn requires_vscode(home: &str, thread: &Value) -> Option<bool> {
    static READ: OnceLock<Mutex<Read>> = OnceLock::new();
    let source = LocalSource::new(codex_os(), home, None).ok()?;
    let Value::Str(id) = thread else { return None };
    let path = source.rollout_path(id.as_str()?).ok()??;
    let found = std::fs::metadata(&path).ok()?;
    let (size, written) = (found.len(), found.modified().ok()?);
    let read = READ.get_or_init(Mutex::default);
    if let Some((held, at, said)) = read
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&path)
        && (*held, *at) == (size, written)
    {
        return Some(*said);
    }
    let said = car_codex::rollout::requires_vscode(&path)?;
    let mut kept = read.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.len() >= READ_FILES {
        kept.clear();
    }
    kept.insert(path, (size, written, said));
    Some(said)
}
