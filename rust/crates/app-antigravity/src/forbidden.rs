//! Which files are never opened, whatever asks for them (`antigravity/paths.py`, B11): Antigravity's sign-in, its
//! browser's stores, and what is named like a secret.
//!
//! The caller asks this of every path under Antigravity's folder before it opens it, and of the resolved path once
//! more: a link or an 8.3 short name hides the name that is judged here. Nothing is made of a refusal but an error.

/// Folders of other products that this one never reads from (`config.LEGACY_PROFILE_DIRS`).
const OTHER_PROFILES: [&str; 2] = [".codex", ".codex-auto-resume"];
const EXACT: [&str; 7] = [
    "app_storage.json",
    "cookies",
    "local state",
    "network",
    "local storage",
    "session storage",
    "indexeddb",
];
const WORDS: [&str; 10] = [
    "auth", "oauth", "cookie", "cred", "csrf", "token", "secret", "password", "api_key", "apikey",
];

/// The names a path is made of, in lower case. Windows opens `Cookies.`, `Cookies ` and `Cookies::$DATA` as `Cookies`,
/// so what it leaves out is left out here.
fn names(path: &str) -> Vec<String> {
    path.split(['\\', '/'])
        .enumerate()
        .map(|(at, name)| match name.split_once(':') {
            // The drive.
            Some((_, rest)) if at == 0 && name.find(':') == Some(1) => rest,
            Some((name, _)) => name,
            None => name,
        })
        .map(|name| name.trim_end_matches(['.', ' ']).to_lowercase())
        .filter(|name| !name.is_empty())
        .collect()
}

/// Whether this path is never opened (`paths.is_forbidden_secret_path`). `above` says that it may be a folder above
/// Antigravity's data, whose name is the person's.
///
/// Inside `.gemini` each name counts. Above it only a whole name does, and not the words: an account called Gauthier
/// or a folder called "tokens" says nothing about the files below. `true` also for a path with a NUL, which names no
/// file, or with `..`, which a resolved path does not hold.
pub fn is_forbidden(path: &str, above: bool) -> bool {
    if path.contains('\0') || path.split(['\\', '/']).any(|name| name == "..") {
        return true;
    }
    let all = names(path);
    let inside = all
        .iter()
        .rposition(|name| name == ".gemini")
        .and_then(|at| all.get(at + 1..));
    let exact = |name: &String| EXACT.contains(&name.as_str());
    let word = |name: &String| WORDS.iter().any(|word| name.contains(word));
    if all
        .iter()
        .any(|name| OTHER_PROFILES.contains(&name.as_str()))
        || inside.unwrap_or(&all).iter().any(exact)
    {
        return true;
    }
    if let [.., folder, file] = all.as_slice()
        && folder == "daemon"
        && file.starts_with("hub_")
        && file.ends_with(".json")
    {
        return true;
    }
    match inside {
        Some(inside) => inside.iter().any(word),
        None => !above && all.last().is_some_and(word),
    }
}
