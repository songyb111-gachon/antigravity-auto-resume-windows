//! v0.6.27 (#75): the WindowsApps folders Windows reports the Codex app's package in, beside the folder Store apps are
//! installed in (`pairing::windows_apps`), and the VS Code extension's folder shape - `codex/pairing.py`
//! `_reported_apps`, `_elsewhere`, `_in_apps`'s second half and `_extension_engine`'s pattern, split out of pairing.rs
//! (I15: a pinned long file may only shrink).

use std::sync::Mutex;

use car_machine::domain::ids::codex_app_family;

use super::{INVENTORY_SECONDS, components, ends_with_publisher, lower};
use crate::refold::{self, points};
use crate::system::System;

/// The folders [`reported_apps`] read and when; kept as long as one process list and forgotten with it.
static REPORTED: Mutex<Option<(f64, Vec<String>)>> = Mutex::new(None);

fn kept() -> std::sync::MutexGuard<'static, Option<(f64, Vec<String>)>> {
    REPORTED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The next [`reported_apps`] asks the package manager afresh (`forget_inventory`, `reset`).
pub(super) fn forget() {
    *kept() = None;
}

/// v0.6.27 (#75): the WindowsApps folders Windows names for the Codex app's package. Windows moves a Store app to
/// another drive (Settings > Apps > Move) as `D:\WindowsApps\<package>`, leaves a junction at
/// `%ProgramW6432%\WindowsApps\<package>`, and names the moved app's processes by their D: path. For every folder of
/// the package (`System::package_roots`), as written and as resolved (the junction followed): its parent, where that
/// parent is called WindowsApps and the folder's own name has the package folder's shape (`OpenAI.Codex_...__<publisher>`),
/// and never a WindowsApps folder of any drive that Windows did not name. Nothing where the package manager cannot
/// answer. Read at most once per [`INVENTORY_SECONDS`] and forgotten with the process list, so an app moved while the
/// watcher runs is followed without a restart.
pub fn reported_apps(system: &dyn System) -> Vec<String> {
    let now = system.monotonic();
    let held = kept().clone();
    if let Some((at, folders)) = held
        && (0.0..=INVENTORY_SECONDS).contains(&(now - at))
    {
        return folders;
    }
    let roots = system
        .package_roots(&codex_app_family())
        .unwrap_or_default();
    let mut found: Vec<String> = Vec::new();
    for root in roots.into_iter().filter(|root| !root.is_empty()) {
        let resolved = system.resolve(&root);
        for form in std::iter::once(root).chain(resolved) {
            let name = points(&crate::paths::name_of(&form));
            let folder = crate::paths::parent_of(&form);
            let shaped = refold::literal(&name, 0, car_config::names::PACKAGE_PREFIX)
                .is_some_and(|at| ends_with_publisher(&name[at..]));
            let apps = refold::casefold_points(&points(&crate::paths::name_of(&folder)))
                == refold::casefold_points(&points("WindowsApps"));
            let known = found.iter().any(|each| {
                refold::casefold_points(&points(each)) == refold::casefold_points(&points(&folder))
            });
            if shaped && apps && !known {
                found.push(folder);
            }
        }
    }
    *kept() = Some((now, found.clone()));
    found
}

/// Whether `text` names a package in a WindowsApps folder (`\WindowsApps\OpenAI.Codex_`, without case) and is outside
/// the folder Store apps are installed in (`default`): the only paths [`reported_apps`] is asked for, so an app where
/// Store apps are installed asks the package manager nothing.
fn elsewhere(text: &[u32], default: &str) -> bool {
    (0..text.len()).any(|at| refold::literal(text, at, car_config::names::APP_NT_STORE).is_some())
        && refold::literal(text, 0, &format!("{default}\\")).is_none()
}

/// `package_parts`'s second try: where `text` is outside `default` and names a WindowsApps package, the end of
/// `<a reported folder>\OpenAI.Codex_` in it.
pub(super) fn at(system: &dyn System, text: &[u32], default: &str) -> Option<usize> {
    if !elsewhere(text, default) {
        return None;
    }
    reported_apps(system).iter().find_map(|folder| {
        refold::literal(
            text,
            0,
            &format!(car_config::product_text!(store_package), folder = folder),
        )
    })
}

/// `app_running`'s second try: whether `path` is outside `default`, names a WindowsApps package, and starts (lower
/// case) with `<a reported folder>\openai.codex_`.
pub(super) fn under(system: &dyn System, path: &str, default: &str) -> bool {
    let low = lower(path);
    elsewhere(&points(path), default)
        && reported_apps(system).iter().any(|folder| {
            let mut place = lower(folder);
            place.extend(points(car_config::names::APP_NT_PREFIX));
            low.starts_with(&place)
        })
}

/// `<prefix>\openai.chatgpt-[^\\]+\\(?:[^\\]+\\)*codex\.exe`, without case: `_extension_engine`'s pattern.
pub(super) fn extension_under(text: &[u32], prefix: &str) -> bool {
    let Some(at) = refold::literal(text, 0, &format!("{prefix}\\openai.chatgpt-")) else {
        return false;
    };
    let rest = &text[at..];
    let Some(end) = rest.iter().position(|c| *c == u32::from(b'\\')) else {
        return false;
    };
    if end == 0 {
        return false;
    }
    let Some(parts) = components(&rest[end..]) else {
        return false;
    };
    parts
        .last()
        .is_some_and(|last| refold::exactly(last, 0, car_config::names::APP_EXE))
}

/// The first folder under VS Code's Codex SDK cache is its version. An
/// unversioned executable still identifies the holder but cannot lift a wait.
pub fn agent_host_version(system: &dyn System, path: &str) -> Option<String> {
    let roaming = system.env("APPDATA").filter(|root| !root.is_empty())?;
    let text = points(path);
    for code in ["Code", "Code - Insiders"] {
        let root =
            car_config::winpath::join(&roaming, &format!(r"{code}\agent-host\sdk-cache\codex"));
        for base in std::iter::once(root.clone()).chain(system.resolve(&root)) {
            if base.is_empty() {
                continue;
            }
            let Some(at) = refold::literal(&text, 0, &base) else {
                continue;
            };
            let Some(parts) = components(&text[at..]) else {
                continue;
            };
            if !parts
                .last()
                .is_some_and(|last| refold::exactly(last, 0, car_config::names::APP_EXE))
                || parts.iter().any(|part| {
                    part == &points(".")
                        || part == &points("..")
                        || part.iter().any(|c| matches!(*c, 0 | 47 | 58))
                })
            {
                continue;
            }
            let version: String = parts[0].iter().filter_map(|&c| char::from_u32(c)).collect();
            return Some(
                if parts.len() > 1
                    && version.len() <= 80
                    && version.starts_with(|c: char| c.is_ascii_digit())
                    && version
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c))
                {
                    version
                } else {
                    String::new()
                },
            );
        }
    }
    None
}
