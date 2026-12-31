//! Saved accounts on Windows. Only the live host needs swap recovery and the private folder.

use std::path::{Path, PathBuf};

use car_machine::json::Value;

use crate::state::seam::accounts::{Failure, Host, mutex_folder};

/// The named mutex held for as long as this lives (`held.__exit__` on drop).
struct Held(car_platform::sync::Mutex);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.exit();
    }
}

/// The product's saved accounts' host for the folder `directory`: DPAPI with the product's label, the named mutex,
/// the private access list, and the switch's own sweep and put-back.
#[derive(Clone)]
pub struct Windows {
    pub directory: PathBuf,
}

/// A test seam (the advanced proxy, seat proxy5c): the seal (`true`) and its opening (`false`) the product's own host
/// uses in place of DPAPI, so a harness never seals with Windows' data protection and reads what its own stand-in
/// sealed. The product installs none: every seal is `win::dpapi`'s.
pub type Seal = dyn Fn(&[u8], bool) -> Result<Vec<u8>, Failure> + Send + Sync;

static SEAL: std::sync::OnceLock<Box<Seal>> = std::sync::OnceLock::new();

/// Install the test seam [`Seal`], once (advserve).
pub fn install_seal(seal: Box<Seal>) {
    let _ = SEAL.set(seal);
}

impl Host for Windows {
    fn seal(&self, data: &[u8]) -> Result<Vec<u8>, Failure> {
        if let Some(seal) = SEAL.get() {
            return seal(data, true);
        }
        crate::win::dpapi::protect(data).map_err(|error| Failure(format!("{error:?}")))
    }
    fn open(&self, blob: &[u8]) -> Result<Vec<u8>, Failure> {
        if let Some(seal) = SEAL.get() {
            return seal(blob, false);
        }
        crate::win::dpapi::unprotect(blob).map_err(|error| Failure(format!("{error:?}")))
    }
    fn lock(&self, directory: &Path, seconds: f64) -> Result<Box<dyn std::any::Any>, Failure> {
        let name = format!("account-switch:{}", mutex_folder(directory));
        let mut mutex = car_platform::sync::Mutex::new(&name, seconds)
            .map_err(|error| Failure(error.0.to_owned()))?;
        mutex.enter().map_err(|error| Failure(error.0.to_owned()))?;
        Ok(Box::new(Held(mutex)))
    }
    fn private(&self, directory: &Path) {
        crate::codex::authfile::private_dacl(directory);
    }
    fn sweep(&self, directory: &Path, codex_home: Option<&Path>) {
        crate::codex::authfile::sweep(
            directory,
            codex_home,
            crate::state::session::wall_clock(),
            0.0,
        );
    }
    fn unwind(&self, _intent: &Value, codex_home: Option<&Path>) -> bool {
        let store = crate::profiles::Profiles {
            directory: self.directory.clone(),
            host: std::sync::Arc::new(self.clone()),
            clock: Box::new(crate::state::session::wall_clock),
        };
        let live = crate::codex::swap::Live::new();
        // A put-back that raised what the reference lets go on is a put-back that waits: nothing is deleted.
        crate::codex::swap::unwind(&live.world(), &store, codex_home).unwrap_or(false)
    }
    fn token(&self, count: usize) -> String {
        use crate::state::seam::Tokens;
        crate::credentials::SystemTokens.hex(count)
    }
}

/// `Profiles(home)`: the saved accounts of the product home `home`, with the product's own host and the wall clock.
pub fn live_profiles(home: &Path) -> crate::profiles::Profiles {
    let directory = home.join(crate::profiles::FOLDER);
    crate::profiles::Profiles {
        directory: directory.clone(),
        host: std::sync::Arc::new(Windows { directory }),
        clock: Box::new(crate::state::session::wall_clock),
    }
}
