use super::{desktop::Tree, win};
use antigravity_io::relay::child::Launcher;

pub fn wrapper() -> Option<bool> {
    if !win::has_address()? {
        return Some(false);
    }
    // shutil.which uses its standard extensions only without PATHEXT.
    // A supplied list can omit BAT or prefer an arbitrary extension.
    // Its presence is observable, its contents are private.
    if win::has_extension_list()? {
        return None;
    }
    let Some(path) = win::search("agentapi.bat")? else {
        return Some(false);
    };
    // The CRT includes the current directory even when PATH does not.
    // Never accept a local shadow or choose between competing launchers.
    if path.parent()? == std::env::current_dir().ok()? || !path.is_file() {
        return Some(false);
    }
    for ext in [
        "", ".com", ".exe", ".cmd", ".vbs", ".vbe", ".js", ".jse", ".wsf", ".wsh", ".msc", ".ps1",
    ] {
        if win::search(&format!("agentapi{ext}"))?.is_some() {
            return Some(false);
        }
    }
    Some(true)
}

pub fn launcher(tree: &Tree) -> Option<Launcher> {
    if !wrapper()? || !tree.alive()? {
        return None;
    }
    Launcher::new(tree.program.clone(), vec!["agentapi".into()])
}
