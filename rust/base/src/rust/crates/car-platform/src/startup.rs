//! Per-user Windows registration: login autostart, and the toast button's URL protocol (`startup.py`).
//!
//! Both are optional, both are HKCU only, and both need no administrator rights. The only things ever written are
//! the single `CodexAutoResume` value under the current user's Run key and the `codex-auto-resume:` protocol keys
//! under the user's own class registrations - and, through `read_key`/`write_key`/`delete_key` at the foot of this
//! module, the one key of `addremove` under the user's Uninstall key. Every call goes through a [`Registry`], so a
//! test gives it a stand-in and nothing real is touched.
//!
//! Not ported, because they are about the Python interpreter that ran the reference: `python_launcher` and
//! `remote_debug_on`/`again_without_remote_debug` (PEP 768). The Rust core has no interpreter to find or to protect;
//! the launcher a value names is a parameter, and the options the reference puts after it (`NO_REMOTE_DEBUG`) are
//! one too, so a value written for an old install (D9's stand-ins) can still be made the same.

use std::path::{Path, PathBuf};

use crate::cmdline::{parse_command, quote_all, resolved};
use crate::paths::{identity_text, pathlib_text};
use crate::registry::{KEY_READ, KEY_SET_VALUE, Open, RegError, Registry, Root, TYPE_SZ, Value};

pub const RUN_KEY: &str = include!("../../car-brand/src/product.in").run_key;
pub const VALUE_NAME: &str = include!("../../car-brand/src/product.in").windows;
pub const PROTOCOL_SCHEME: &str = include!("../../car-brand/src/product.in").slug;
pub const PROTOCOL_KEY: &str = include!("../../car-brand/src/product.in").protocol_key;
pub const PROTOCOL_COMMAND_KEY: &str = include!("../../car-brand/src/product.in").command_key;
pub const AUMID: &str = include!("../../car-brand/src/product.in").aumid;
pub const AUMID_KEY: &str = include!("../../car-brand/src/product.in").aumid_key;
pub const AUMID_DISPLAY_NAME: &str = include!("../../car-brand/src/product.in").name;
/// The installed launchers a legacy registry command may name (`scripts/plugin_setup.bundled_python`).
const BUNDLED_PYTHON: [&str; 2] = ["runtime", "python.exe"];
pub const BUNDLED_PYTHONW: [&str; 2] = ["runtime", "pythonw.exe"];
/// `-X disable-remote-debug`: what the reference puts right after an interpreter (PEP 768), hyphens and all.
pub const NO_REMOTE_DEBUG: [&str; 2] = ["-X", "disable-remote-debug"];

/// A static reason only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupError(pub &'static str);

impl std::fmt::Display for StartupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for StartupError {}

/// The pythonw.exe a value Windows starts later names, where the installation at `home` has its bundled one.
pub fn bundled_pythonw(home: &Path) -> Option<PathBuf> {
    let bundled = BUNDLED_PYTHONW
        .iter()
        .fold(home.to_path_buf(), |path, part| path.join(part));
    bundled.is_file().then_some(bundled)
}

/// The Rust installation's watcher, relative to its home: the host (PLAN 6.4), which `setup` starts and the sign-in
/// value names.
pub const HOST_PROGRAM: [&str; 3] = [
    include!("../../car-brand/src/product.in").app_dir,
    include!("../../car-brand/src/product.in").app_bin,
    include!("../../car-brand/src/product.in").host,
];

/// `<home>\app\bin\CodexAutoResume.exe`: the watcher of the Rust installation at `home`.
pub fn host_program(home: &Path) -> PathBuf {
    HOST_PROGRAM
        .iter()
        .fold(home.to_path_buf(), |path, part| path.join(part))
}

/// The Rust watcher's start, as `setup` makes it and the sign-in value names it: the host, `--home <home>`, `run`.
/// One list for every starter (setup's start, the Dashboard's Start, the start with Codex), so none can disagree.
pub fn host_argv(home: &str) -> Vec<String> {
    vec![
        host_program(Path::new(home)).to_string_lossy().into_owned(),
        "--home".to_owned(),
        home.to_owned(),
        "run".to_owned(),
    ]
}

/// The sign-in (Run) value of a Rust installation: [`host_argv`], every word quoted - what `setup` writes and the
/// Dashboard's Start at sign-in writes, so the two writers of the value cannot disagree (`plugin_setup.py`'s rule).
pub fn host_command(home: &str) -> String {
    quote_all(&host_argv(home))
}

fn resolved_path(path: &Path) -> String {
    resolved(&path.to_string_lossy())
}

/// The sign-in (Run) value's command line - or, with `options`, one the product starts itself: every argument
/// quoted, always. `launcher` is what the reference found beside its interpreter; here the caller says.
pub fn command_line(
    entry_script: &Path,
    home: Option<&Path>,
    launcher: &str,
    options: &[&str],
) -> String {
    let mut argv: Vec<String> = vec![launcher.to_string()];
    argv.extend(options.iter().map(|option| option.to_string()));
    argv.push(resolved_path(entry_script));
    if let Some(home) = home {
        argv.push("--home".into());
        argv.push(resolved_path(home));
    }
    argv.push("run".into());
    quote_all(&argv)
}

/// The command Windows runs when a toast button activates our URI.
pub fn protocol_command_line(
    entry_script: &Path,
    home: &Path,
    launcher: &str,
    options: &[&str],
) -> String {
    let mut argv: Vec<String> = vec![launcher.to_string()];
    argv.extend(options.iter().map(|option| option.to_string()));
    argv.push(resolved_path(entry_script));
    argv.push("--home".into());
    argv.push(resolved_path(home));
    argv.push("--quiet".into());
    argv.push("activate".into());
    format!("{} \"%1\"", quote_all(&argv))
}

/// `startup._canonical`: one spelling for one location, so two can be compared.
pub fn canonical(value: &str) -> String {
    identity_text(value)
}

pub fn same_path(left: &str, right: &str) -> bool {
    canonical(left) == canonical(right)
}

/// True when `child` is `parent` or lives under it, both canonicalised.
pub fn inside(child: &str, parent: &str) -> bool {
    let (child_text, parent_text) = (canonical(child), canonical(parent));
    if child_text == parent_text {
        return true;
    }
    child_text.starts_with(&format!("{}\\", parent_text.trim_end_matches(['\\', '/'])))
}

/// Only the two command shapes setup writes, including the Python installations a Rust update replaces.
pub fn belongs_to(command: &str, home: &str) -> bool {
    owned_command(command, home, false) || protocol_belongs_to(command, home)
}

pub fn protocol_belongs_to(command: &str, home: &str) -> bool {
    owned_command(command, home, true)
}

pub fn run_belongs_to(command: &str, home: &str) -> bool {
    owned_command(command, home, false)
}

fn owned_command(command: &str, home: &str, protocol: bool) -> bool {
    let argv = parse_command(command);
    let Some((program, args)) = argv.split_first() else {
        return false;
    };
    let at =
        |word: &str, name: &str| same_path(word, &Path::new(home).join(name).to_string_lossy());
    let here = |flag: &str, root: &str| flag == "--home" && same_path(root, home);
    if protocol {
        if let [flag, root, verb, target] = args {
            return here(flag, root)
                && verb == "activate"
                && target == "%1"
                && (at(
                    program,
                    concat!(r"app\bin\", car_machine::product_text!(link)),
                ) || at(
                    program,
                    concat!(r"app\bin\", car_machine::product_text!(launcher)),
                ));
        }
    } else if let [flag, root, verb] = args {
        return here(flag, root)
            && verb == "run"
            && same_path(program, &host_program(Path::new(home)).to_string_lossy());
    }
    if ![BUNDLED_PYTHONW, BUNDLED_PYTHON]
        .iter()
        .any(|parts| at(program, &parts.join("\\")))
    {
        return false;
    }
    let args = match args {
        [x, option, rest @ ..] if x == "-X" && option == NO_REMOTE_DEBUG[1] => rest,
        rest => rest,
    };
    let entry =
        |script: &str| at(script, r"app\src\auto_resume.py") || at(script, "watcher-launcher.py");
    match args {
        [script, verb, target] => {
            protocol && at(script, "watcher-launcher.py") && verb == "activate" && target == "%1"
        }
        [script, verb] => !protocol && at(script, "watcher-launcher.py") && verb == "run",
        [script, flag, root, verb] => {
            !protocol && entry(script) && here(flag, root) && verb == "run"
        }
        [script, flag, root, quiet, verb, target] => {
            protocol
                && entry(script)
                && here(flag, root)
                && quiet == "--quiet"
                && verb == "activate"
                && target == "%1"
        }
        _ => false,
    }
}

fn read_error(error: RegError, what: &'static str) -> Result<Option<()>, StartupError> {
    match error {
        RegError::NotFound => Ok(None),
        RegError::Other(_) => Err(StartupError(what)),
    }
}

/// A value read as a string only where it is one (`REG_SZ`); other types are no answer.
fn string_of(typed: crate::registry::Typed) -> Option<String> {
    match typed {
        (Value::Str(text), kind) if kind == TYPE_SZ => Some(text),
        _ => None,
    }
}

/// The current display name and icon for our AUMID, or None if unregistered.
pub fn aumid_registration(
    registry: &dyn Registry,
) -> Result<Option<Vec<(String, String)>>, StartupError> {
    let key = match Open::read(registry, Root::CurrentUser, AUMID_KEY, KEY_READ) {
        Ok(key) => key,
        Err(error) => {
            return read_error(error, "Cannot read the notification identity registration")
                .map(|_| None);
        }
    };
    let mut values = Vec::new();
    for name in [
        include!("../../car-brand/src/product.in").reg_display_name,
        include!("../../car-brand/src/product.in").icon_uri,
    ] {
        match key.query(name) {
            Ok(typed) => {
                if let Some(text) = string_of(typed) {
                    values.push((name.to_string(), text));
                }
            }
            Err(RegError::NotFound) => {}
            Err(RegError::Other(_)) => {
                return Err(StartupError(
                    "Cannot read the notification identity registration",
                ));
            }
        }
    }
    Ok(if values.is_empty() {
        None
    } else {
        Some(values)
    })
}

fn lookup<'a>(values: &'a [(String, String)], name: &str) -> Option<&'a str> {
    values
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// Claim our AUMID for the current user. Idempotent; true when something was written.
pub fn register_aumid(
    registry: &dyn Registry,
    icon_path: Option<&Path>,
) -> Result<bool, StartupError> {
    let icon = icon_path.map(resolved_path);
    let current = aumid_registration(registry)?.unwrap_or_default();
    if lookup(
        &current,
        include!("../../car-brand/src/product.in").reg_display_name,
    ) == Some(AUMID_DISPLAY_NAME)
        && lookup(
            &current,
            include!("../../car-brand/src/product.in").icon_uri,
        ) == icon.as_deref()
    {
        return Ok(false);
    }
    let error = StartupError("Cannot register the notification identity");
    let key = Open::create(registry, Root::CurrentUser, AUMID_KEY, KEY_SET_VALUE)
        .map_err(|_| error.clone())?;
    key.set(
        include!("../../car-brand/src/product.in").reg_display_name,
        &Value::Str(AUMID_DISPLAY_NAME.into()),
    )
    .map_err(|_| error.clone())?;
    if let Some(icon) = icon.as_deref().filter(|icon| !icon.is_empty()) {
        key.set(
            include!("../../car-brand/src/product.in").icon_uri,
            &Value::Str(icon.into()),
        )
        .map_err(|_| error)?;
    }
    Ok(true)
}

/// Whether the registered notification identity belongs to `home`; None when nothing is registered.
pub fn notification_identity_owner(
    registry: &dyn Registry,
    home: &str,
) -> Result<Option<bool>, StartupError> {
    let Some(registration) = aumid_registration(registry)? else {
        return Ok(None);
    };
    match lookup(
        &registration,
        include!("../../car-brand/src/product.in").icon_uri,
    ) {
        Some(icon) if !icon.is_empty() => Ok(Some(inside(icon, home))),
        _ => Ok(Some(false)),
    }
}

/// Remove only our own AUMID key. Idempotent.
pub fn unregister_aumid(registry: &dyn Registry) -> bool {
    registry.delete_key(Root::CurrentUser, AUMID_KEY).is_ok()
}

pub fn protocol_value(registry: &dyn Registry) -> Result<Option<String>, StartupError> {
    let key = match Open::read(registry, Root::CurrentUser, PROTOCOL_COMMAND_KEY, KEY_READ) {
        Ok(key) => key,
        Err(error) => {
            return read_error(
                error,
                "Cannot read the current user's URL protocol registration",
            )
            .map(|_| None);
        }
    };
    match key.query("") {
        Ok(typed) => Ok(string_of(typed)),
        Err(RegError::NotFound) => Ok(None),
        Err(RegError::Other(_)) => Err(StartupError(
            "Cannot read the current user's URL protocol registration",
        )),
    }
}

/// The protocol key's own two values, each with what a registration holds. `URL Protocol` is what makes Windows treat
/// the key as a protocol at all: with it gone, the command below it is never run.
const PROTOCOL_VALUES: [(&str, &str); 2] = [
    ("", include!("../../car-brand/src/product.in").scheme_label),
    (include!("../../car-brand/src/product.in").url_protocol, ""),
];

/// Whether the protocol key holds its own values as a registration writes them; a key or a value that is missing, or
/// cannot be read, is not one that does, and the registration then writes them (or says why it cannot).
fn protocol_marked(registry: &dyn Registry) -> bool {
    let Ok(key) = Open::read(registry, Root::CurrentUser, PROTOCOL_KEY, KEY_READ) else {
        return false;
    };
    PROTOCOL_VALUES
        .iter()
        .all(|(name, wanted)| key.query(name).ok().and_then(string_of).as_deref() == Some(*wanted))
}

/// Register the per-user URL protocol. Idempotent; true when something was written. A registration of which only the
/// command survived is made whole again (PLAT-4).
pub fn install_protocol(registry: &dyn Registry, command: &str) -> Result<bool, StartupError> {
    let error = StartupError("Cannot register the URL protocol for the current user");
    if let Some(old) = protocol_value(registry)? {
        if old == command && protocol_marked(registry) {
            return Ok(false);
        }
        if old != command && !old.is_empty() {
            let args = parse_command(command);
            let home = args
                .windows(2)
                .find(|pair| pair[0] == "--home")
                .map(|pair| &pair[1]);
            if !home.is_some_and(|home| protocol_belongs_to(&old, home)) {
                return Err(error);
            }
        }
    }
    {
        let key = Open::create(registry, Root::CurrentUser, PROTOCOL_KEY, KEY_SET_VALUE)
            .map_err(|_| error.clone())?;
        for (name, text) in PROTOCOL_VALUES {
            key.set(name, &Value::Str(text.into()))
                .map_err(|_| error.clone())?;
        }
    }
    let key = Open::create(
        registry,
        Root::CurrentUser,
        PROTOCOL_COMMAND_KEY,
        KEY_SET_VALUE,
    )
    .map_err(|_| error.clone())?;
    key.set("", &Value::Str(command.into()))
        .map_err(|_| error)?;
    Ok(true)
}

/// Remove only the keys this tool creates, deepest first. Idempotent.
pub fn uninstall_protocol(registry: &dyn Registry) -> bool {
    let mut removed = false;
    let open = format!("{PROTOCOL_KEY}\\shell\\open");
    let shell = format!("{PROTOCOL_KEY}\\shell");
    for path in [
        PROTOCOL_COMMAND_KEY,
        open.as_str(),
        shell.as_str(),
        PROTOCOL_KEY,
    ] {
        match registry.delete_key(Root::CurrentUser, path) {
            Ok(()) => removed = true,
            Err(RegError::NotFound) => continue,
            // A subkey added by something else must not be force-deleted.
            Err(RegError::Other(_)) => break,
        }
    }
    removed
}

/// The Run value, or None.
pub fn current_value(registry: &dyn Registry) -> Result<Option<String>, StartupError> {
    let key = match Open::read(registry, Root::CurrentUser, RUN_KEY, KEY_READ) {
        Ok(key) => key,
        Err(error) => {
            return read_error(error, "Cannot read the current user's Run key").map(|_| None);
        }
    };
    match key.query(VALUE_NAME) {
        Ok(typed) => Ok(string_of(typed)),
        Err(RegError::NotFound) => Ok(None),
        Err(RegError::Other(_)) => Err(StartupError("Cannot read the current user's Run key")),
    }
}

/// Idempotent: true when the value was created or changed.
pub fn install(registry: &dyn Registry, command: &str) -> Result<bool, StartupError> {
    if current_value(registry)?.as_deref() == Some(command) {
        return Ok(false);
    }
    let error = StartupError("Cannot write the current user's Run key");
    let key = Open::create(registry, Root::CurrentUser, RUN_KEY, KEY_SET_VALUE)
        .map_err(|_| error.clone())?;
    key.set(VALUE_NAME, &Value::Str(command.into()))
        .map_err(|_| error)?;
    Ok(true)
}

/// Idempotent: true when a value was removed.
pub fn uninstall(registry: &dyn Registry) -> Result<bool, StartupError> {
    let key = match Open::read(registry, Root::CurrentUser, RUN_KEY, KEY_SET_VALUE) {
        Ok(key) => key,
        Err(RegError::NotFound) => return Ok(false),
        Err(RegError::Other(_)) => {
            return Err(StartupError("Cannot remove the current user's Run value"));
        }
    };
    match key.delete_value(VALUE_NAME) {
        Ok(()) => Ok(true),
        Err(RegError::NotFound) => Ok(false),
        Err(RegError::Other(_)) => Err(StartupError("Cannot remove the current user's Run value")),
    }
}

// ------------------------------------------------------------------------------------------ a key's own values

/// The values of `names` under the HKCU key `path` that exist, or None when the key does not.
pub fn read_key(
    registry: &dyn Registry,
    path: &str,
    names: &[&str],
) -> Result<Option<Vec<(String, Value)>>, StartupError> {
    let key = match Open::read(registry, Root::CurrentUser, path, KEY_READ) {
        Ok(key) => key,
        Err(RegError::NotFound) => return Ok(None),
        Err(RegError::Other(_)) => {
            return Err(StartupError("Cannot read the current user's registry key"));
        }
    };
    let mut found = Vec::new();
    for name in names {
        match key.query(name) {
            Ok((value, _)) => found.push(((*name).to_string(), value)),
            Err(RegError::NotFound) => {}
            Err(RegError::Other(_)) => {
                return Err(StartupError("Cannot read the current user's registry key"));
            }
        }
    }
    Ok(Some(found))
}

/// Create the HKCU key `path` and set each value: a string as REG_SZ, a number as REG_DWORD.
pub fn write_key(
    registry: &dyn Registry,
    path: &str,
    values: &[(String, Value)],
) -> Result<(), StartupError> {
    write_tagged(registry, path, values, None)
}

pub(crate) fn write_tagged(
    registry: &dyn Registry,
    path: &str,
    values: &[(String, Value)],
    class: Option<&str>,
) -> Result<(), StartupError> {
    let error = StartupError("Cannot write the current user's registry key");
    let key = match class {
        Some(tag) => Open::tagged(registry, path, tag),
        None => Open::create(registry, Root::CurrentUser, path, KEY_SET_VALUE),
    }
    .map_err(|_| error.clone())?;
    for (name, value) in values {
        key.set(name, value).map_err(|_| error.clone())?;
    }
    Ok(())
}

/// Idempotent: true when the HKCU key `path` was removed. A key with subkeys is refused by Windows, as it should be.
pub fn delete_key(registry: &dyn Registry, path: &str) -> Result<bool, StartupError> {
    match registry.delete_key(Root::CurrentUser, path) {
        Ok(()) => Ok(true),
        Err(RegError::NotFound) => Ok(false),
        Err(RegError::Other(_)) => Err(StartupError(
            "Cannot remove the current user's registry key",
        )),
    }
}

/// `str(Path(text))`, for callers that compare what they read to what they wrote.
pub fn path_text(text: &str) -> String {
    pathlib_text(text)
}
