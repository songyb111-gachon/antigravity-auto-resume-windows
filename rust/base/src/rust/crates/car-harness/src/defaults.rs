//! The bridge's `defaults` command, and nothing else of the settings: S0.4's end-to-end proof.
//!
//! The policy crate owns the defaults. This stub keeps no previous values.

use std::path::Path;

use car_machine::json::{Error, Map, Options, Value, to_string};

/// settings.py's CONFIG_VERSION, written beside the values in settings.json.
pub const CONFIG_VERSION: i64 = 2;

/// The actual product defaults, including the Rust-only switches.
pub fn defaults() -> Map {
    car_policy::settings::defaults()
}

/// settings.save's bytes: the values with config_version, indent 2, keys sorted, UTF-8.
pub fn settings_file_bytes(values: &Map) -> Result<Vec<u8>, Error> {
    let mut payload = values.clone();
    payload.insert("config_version".into(), Value::from(CONFIG_VERSION));
    let options = Options::wire().indent(2).sort_keys(true);
    Ok(to_string(&Value::Object(payload), &options)?.into_bytes())
}

/// What `defaults` does to a fresh home: settings.json written, and the reply's settings returned.
pub fn restore(home: &Path) -> std::io::Result<Map> {
    let values = defaults();
    let data =
        settings_file_bytes(&values).map_err(|_| std::io::Error::other("unwritable settings"))?;
    let folder = home.join("config");
    std::fs::create_dir_all(&folder)?;
    // settings.save writes a temporary file and replaces; the same here, so a reader never sees half a file.
    let temporary = folder.join("settings.harness.json.tmp");
    std::fs::write(&temporary, &data)?;
    std::fs::rename(&temporary, folder.join("settings.json"))?;
    Ok(values)
}
