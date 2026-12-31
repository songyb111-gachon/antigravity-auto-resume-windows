//! One atomic replacement operation for sign-in files and saved accounts.

use std::path::Path;

/// A test seam (the advanced proxy, seat proxy5c): what `os.replace` raises while a test has it patched to raise
/// (`patch.object(authfile.os, "replace", side_effect=OSError(...))`), asked before each rename of the sign-in file's and the
/// saved accounts' atomic writes. The product installs none: every rename is car-platform's.
pub type ReplaceFault = dyn Fn() -> Option<std::io::Error> + Send + Sync;

static REPLACE_FAULT: std::sync::OnceLock<Box<ReplaceFault>> = std::sync::OnceLock::new();

/// Install the test seam [`ReplaceFault`], once (advserve).
pub fn install_replace_fault(fault: Box<ReplaceFault>) {
    let _ = REPLACE_FAULT.set(fault);
}

/// `os.replace(from, to)`: MoveFileExW alone (car-platform), or what the test seam says the patched one raises.
pub fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(error) = REPLACE_FAULT.get().and_then(|fault| fault()) {
        return Err(error);
    }
    car_platform::files::replace(from, to)
}
