//! Discover the running program's installation or source tree and its version.
use std::path::{Path, PathBuf};

/// `config.PROJECT_ROOT` of the running program: `app` for `app\bin\<program>.exe` (the host, the console core). A
/// program with no such parents answers its own folder's parent or an empty path, where nothing of an installation
/// is found (the plug is then NULL, as the reference's look finds no package).
pub fn project_root() -> PathBuf {
    std::env::current_exe()
        .ok()
        .map(|exe| project_root_of(&exe))
        .unwrap_or_default()
}

/// [`project_root`] for the program at `exe`. A program built in a source tree's cargo workspace
/// (`<tree>\src\rust\target\...` or `<tree>\src\advanced\rust\target\...`, `<tree>` holding the plugin manifest and core's
/// package) answers `<tree>`, as v0.6.26's `config.PROJECT_ROOT` was the source tree there: its version is the tree's
/// manifest, never "unknown", and its advanced package is found in `<tree>\src\advanced\src` (`package_src`) - seat
/// smallbeh, beta.2's acceptance finding 2 (b): the m2b-try run from `src\advanced\rust\target\release` found no plug and
/// recorded `product_version` "unknown". Every other program answers its folder's parent, as before.
pub fn project_root_of(exe: &Path) -> PathBuf {
    source_tree_of(exe).unwrap_or_else(|| {
        exe.parent()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_default()
    })
}

/// The source tree a program built in one of its cargo workspaces belongs to, read from the program's path as it was
/// started (never resolved: the workspaces' `target` folders may be links to another drive).
fn source_tree_of(exe: &Path) -> Option<PathBuf> {
    let target = exe.ancestors().skip(1).find(|folder| {
        folder
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("target"))
    })?;
    let workspace = target.parent()?;
    if !workspace
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("rust"))
    {
        return None;
    }
    let above = workspace.parent()?;
    let advanced = above
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("advanced"));
    let source = if advanced { above.parent()? } else { above };
    let tree = if source
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("src"))
        && !source
            .join(car_config::names::PLUGIN_DIR)
            .join(car_config::names::PLUGIN_FILE)
            .is_file()
    {
        source.parent()?
    } else {
        source
    };
    let manifest = tree
        .join(car_config::names::PLUGIN_DIR)
        .join(car_config::names::PLUGIN_FILE);
    let core = tree.join("src").join(car_config::names::PACKAGE);
    (manifest.is_file() && core.is_dir()).then(|| tree.to_path_buf())
}

/// `config.version()` of the running program: its installation's (or source tree's) manifest.
pub fn version() -> String {
    car_config::codex::version(&project_root().to_string_lossy(), &mut |_| {})
}
