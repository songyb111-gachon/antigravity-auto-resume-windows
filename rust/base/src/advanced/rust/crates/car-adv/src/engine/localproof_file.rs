//! Where the local evidence store's file is kept (`localproof::ProofFile`): the real `localproof.json` in the advanced
//! folder, or a test's memory. A child of `localproof.rs`, whose length may only shrink (I15).

use super::*;

/// Where the file is kept: the real file in the advanced folder, or a test's memory.
pub trait ProofFile: Send + Sync {
    /// The file's value; None where there is none or it cannot be read as JSON.
    fn read(&self) -> Option<Value>;
    /// Whether a file is there at all, readable or not: one there but unreadable or damaged is never overwritten.
    fn present(&self) -> bool;
    /// The whole file replaced; false where it could not be written.
    fn write(&self, value: &Value) -> bool;
}

/// `config/advanced/localproof.json`, written as `goaltries.json` is: the home's folders made, the advanced folder ours (no
/// link, inside the home, the owner's marker), then car-machine's writer, replaced atomically.
pub struct RealFile {
    pub paths: Paths,
}

impl RealFile {
    fn path(&self) -> PathBuf {
        Path::new(&self.paths.advanced_dir).join(FILE)
    }
}

impl ProofFile for RealFile {
    fn read(&self) -> Option<Value> {
        let path = self.path();
        let found = std::fs::metadata(&path).ok()?;
        if found.len() > MAX_BYTES {
            return None;
        }
        let raw = car_machine::pyfile::read(&path).ok()?;
        car_machine::json::from_str(std::str::from_utf8(&raw).ok()?).ok()
    }

    fn present(&self) -> bool {
        std::fs::symlink_metadata(self.path()).is_ok()
    }

    fn write(&self, value: &Value) -> bool {
        if self.paths.ensure().is_err() {
            return false;
        }
        let folder = PathBuf::from(&self.paths.advanced_dir);
        let text = folder.to_string_lossy().into_owned();
        if car_config::paths::is_link(&text) || (folder.exists() && !self.paths.confined(&text)) {
            return false;
        }
        match std::fs::create_dir(&folder) {
            Ok(()) => {}
            Err(_) if folder.is_dir() => {}
            Err(_) => return false,
        }
        let marker = folder.join(car_config::paths::OWNER_MARKER);
        if !marker.exists()
            && std::fs::write(&marker, crate::state::session::owner_text().as_bytes()).is_err()
        {
            return false;
        }
        car_codex::compat::files::write_json_atomic(
            &self.path().to_string_lossy(),
            value,
            "localproof",
        )
        .is_ok()
    }
}

/// A test's file: held in memory as JSON text, a write refused while `refuse` is set.
#[derive(Default)]
pub struct MemoryFile {
    pub text: Mutex<Option<String>>,
    pub refuse: AtomicBool,
    pub writes: AtomicUsize,
}

impl ProofFile for MemoryFile {
    fn read(&self) -> Option<Value> {
        let held = self.text.lock().unwrap_or_else(PoisonError::into_inner);
        car_machine::json::from_str(held.as_deref()?).ok()
    }

    fn present(&self) -> bool {
        self.text
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    fn write(&self, value: &Value) -> bool {
        if self.refuse.load(Ordering::SeqCst) {
            return false;
        }
        let Ok(text) = car_machine::json::to_string(
            value,
            &car_machine::json::Options::wire()
                .separators(",", ":")
                .sort_keys(true),
        ) else {
            return false;
        };
        *self.text.lock().unwrap_or_else(PoisonError::into_inner) = Some(text);
        self.writes.fetch_add(1, Ordering::SeqCst);
        true
    }
}
