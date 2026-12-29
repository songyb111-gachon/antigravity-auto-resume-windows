//! Read which copy of our plugin stands in Antigravity's plugin folder (`relay.plugin_copy`).
//!
//! Opens, bounds and checks links and forbidden paths here; the pure classifier in
//! `app_antigravity::readiness::plugin` decides the answer.
use crate::files::{self, Fault, Sharing};
use app_antigravity::{
    forbidden::is_forbidden,
    readiness::plugin::{self, Edition, PluginCopy, PluginFolder},
    relay::MAX_RECORD,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Folder name of our plugin inside Antigravity's plugin store.
pub const PLUGIN_NAME: &str = "antigravity-auto-resume";

/// Antigravity's plugin store beside its data folder (`paths.plugins_root`).
pub fn plugins_root(home: &Path) -> Option<PathBuf> {
    Some(home.parent()?.join("config").join("plugins"))
}

/// Inspect the installed plugin in Antigravity's folder (`relay.plugin_copy`).
pub fn plugin_copy(home: Option<&Path>, product: &Path, installed: Edition) -> PluginCopy {
    let Some(home) = home else {
        return PluginCopy::Unreadable;
    };
    let Some(root) = plugins_root(home) else {
        return PluginCopy::Unreadable;
    };
    plugin_copy_in(&root, Some(product), installed)
}

/// The same for a plugin store named directly. Without a product folder the binding stays unknown.
pub fn plugin_copy_in(root: &Path, product: Option<&Path>, installed: Edition) -> PluginCopy {
    let Some(config_dir) = root.parent() else {
        return PluginCopy::Unreadable;
    };
    let Some(gemini_dir) = config_dir.parent() else {
        return PluginCopy::Unreadable;
    };
    let folder = root.join(PLUGIN_NAME);
    let sidecars = folder.join("sidecars");
    let relay_dir = sidecars.join("relay");
    let sidecar = relay_dir.join("sidecar.json");

    // Check every directory on the walk before stating the plugin folder, matching Python's order:
    // a link or forbidden ancestor is Unreadable even when the plugin folder itself is absent.
    for path in [
        gemini_dir,
        config_dir,
        root,
        folder.as_path(),
        sidecars.as_path(),
        relay_dir.as_path(),
    ] {
        if path.to_str().is_none_or(|text| is_forbidden(text, true)) {
            return plugin::plugin_copy(PluginFolder::Unsafe, installed);
        }
        match fs::symlink_metadata(path) {
            Ok(meta) if files::is_link(&meta) => {
                return plugin::plugin_copy(PluginFolder::Unsafe, installed);
            }
            Ok(_) => {}
            Err(err) if Fault::of(&err) == Fault::NotFound => {}
            Err(_) => return plugin::plugin_copy(PluginFolder::Unsafe, installed),
        }
    }

    match fs::metadata(&folder) {
        Ok(_) => {}
        Err(err) if Fault::of(&err) == Fault::NotFound => {
            return plugin::plugin_copy(PluginFolder::Missing, installed);
        }
        Err(_) => return plugin::plugin_copy(PluginFolder::Unsafe, installed),
    }

    let plugin_json = files::read(&folder.join("plugin.json"), MAX_RECORD, Sharing::Everyone).ok();
    let sidecar_json = files::read(&sidecar, MAX_RECORD, Sharing::Everyone).ok();
    let same_home = sidecar_json
        .as_deref()
        .and_then(plugin::bound_home)
        .zip(product)
        .map(|(bound, product)| files::same_file(product, Path::new(&bound)));

    plugin::plugin_copy(
        PluginFolder::There {
            plugin_json: plugin_json.as_deref(),
            sidecar_json: sidecar_json.as_deref(),
            same_home,
        },
        installed,
    )
}
