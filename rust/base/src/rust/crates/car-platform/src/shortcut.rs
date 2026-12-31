//! The Start Menu shortcut that gives this tool a Windows application identity (`shortcut.py`).
//!
//! Windows will not show a toast from an unpackaged application until a Start Menu shortcut carries the same
//! AppUserModelID the notification is sent under. The shortcut is written and read through the shell's own COM
//! interfaces (`IShellLinkW`, `IPropertyStore` for `System.AppUserModel.ID`, `IPersistFile`), here, in this process: the
//! reference drove the same interfaces from PowerShell, whose `Add-Type` compiled C# in `%TEMP%` at every install (the
//! maintainer, 2026-12-20). Its two scripts are a test's fixtures now (`tests/shortcut_scripts/`); `tests/shortcut.rs`
//! makes and reads the same shortcuts with both and holds every property equal.
//!
//! The Desktop copy is the person's folder, not a singleton of ours: nothing here writes over or removes one unless
//! its target is inside this installation.

use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::E_ABORT;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, IShellLinkW, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath, ShellLink,
};
use windows::core::{Interface, PCWSTR, PWSTR};

use crate::cmdline::resolved;
use crate::paths::{from_wide, normcase, pathlib_text, wide};
use crate::pwsh::MAX_VALUE;
use crate::startup::AUMID;

pub const SHORTCUT_NAME: &str = include!("../../car-brand/src/product.in").shortcut;
pub const TIMEOUT_SECONDS: u64 = 60;
/// Where the Desktop shortcut goes instead of the person's Desktop: what a smoke run or a test sets.
pub const DESKTOP_ENV: &str = include!("../../car-brand/src/product.in").env_desktop;

/// Why a shortcut could not be made or removed: a static reason, never a shell transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutError {
    Failed(&'static str),
    /// A shortcut with our name is on the Desktop, and it is not ours. It stays as it is.
    DesktopTaken,
}

impl ShortcutError {
    pub fn reason(&self) -> &'static str {
        match self {
            ShortcutError::Failed(reason) => reason,
            ShortcutError::DesktopTaken => "Another shortcut with this name is on the Desktop",
        }
    }
}

impl std::fmt::Display for ShortcutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason())
    }
}

impl std::error::Error for ShortcutError {}

fn failed(reason: &'static str) -> ShortcutError {
    ShortcutError::Failed(reason)
}

/// `%APPDATA%\Microsoft\Windows\Start Menu\Programs` (APPDATA, else `~\AppData\Roaming`).
pub fn start_menu_dir() -> PathBuf {
    let base = match std::env::var("APPDATA") {
        Ok(value) if !value.is_empty() => value,
        // `str(Path.home() / "AppData" / "Roaming")`: raises RuntimeError where no home can be told.
        _ => format!("{}\\AppData\\Roaming", crate::paths::path_home()),
    };
    PathBuf::from(pathlib_text(&base))
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
}

pub fn shortcut_path() -> PathBuf {
    start_menu_dir().join(SHORTCUT_NAME)
}

pub fn exists() -> bool {
    shortcut_path().is_file()
}

/// What one shortcut file holds: the `values` of the reference's `_write`, each as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    pub link: String,
    pub target: String,
    pub arguments: String,
    pub working_folder: String,
    pub icon: String,
    pub aumid: String,
    pub description: String,
}

impl Contents {
    pub fn of(destination: &Path, shortcut: &Shortcut) -> Contents {
        let target = resolved(&shortcut.target.to_string_lossy());
        Contents {
            link: pathlib_text(&destination.to_string_lossy()),
            working_folder: Path::new(&target)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            target,
            arguments: shortcut.arguments.to_string(),
            icon: shortcut
                .icon
                .map(|path| resolved(&path.to_string_lossy()))
                .unwrap_or_default(),
            aumid: shortcut.aumid.unwrap_or(AUMID).to_string(),
            description: shortcut.description.to_string(),
        }
    }
}

/// What the shell is asked. The answer is a number, as the reference's scripts ended with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Write this shortcut: 0 written, 1 refused by the shell.
    Make(Contents),
    /// Read `link` and save nothing: its target is inside `root` (0) or not (3); 4: it has no target, or the file is
    /// no shortcut the shell can load; 1: it cannot be told.
    Read { link: String, root: String },
}

/// No answer came: a value the shell is never handed, or a shell that did not answer in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoAnswer;

/// Who answers an [`Ask`]: the shell ([`SystemShell`]), or a test's stand-in.
pub trait Shell {
    fn ask(&self, ask: &Ask, limit: Duration) -> Result<i32, NoAnswer>;
}

/// Windows' own shell.
pub struct SystemShell;

impl Shell for SystemShell {
    fn ask(&self, ask: &Ask, limit: Duration) -> Result<i32, NoAnswer> {
        let values: Vec<&String> = match ask {
            Ask::Make(contents) => vec![
                &contents.link,
                &contents.target,
                &contents.arguments,
                &contents.working_folder,
                &contents.icon,
                &contents.aumid,
                &contents.description,
            ],
            Ask::Read { link, root } => vec![link, root],
        };
        // The reference's bounds (`pwsh.environment`): a NUL would cut a value short, one this long is a bug.
        if values
            .iter()
            .any(|value| value.contains('\0') || value.chars().count() > MAX_VALUE)
        {
            return Err(NoAnswer);
        }
        let ask = ask.clone();
        within(limit, move |abandoned| answer(&ask, abandoned))
    }
}

/// `work` on a thread of its own, and its answer if it comes within `limit`. The thread is the work's alone, so what it
/// does to its COM apartment reaches no caller, and a panic in it ends it without an answer. A thread cannot be stopped
/// as the reference's child process was: one that is late is left behind and told so (`abandoned`), and it ends
/// with the process at the latest.
pub fn within(
    limit: Duration,
    work: impl FnOnce(&AtomicBool) -> i32 + Send + 'static,
) -> Result<i32, NoAnswer> {
    let abandoned = Arc::new(AtomicBool::new(false));
    let told = abandoned.clone();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("shortcut".to_owned())
        .spawn(move || {
            // A panic in the work ends the thread without an answer: the sender goes with it, and the wait below reads
            // that as no answer, as it reads a late one.
            if let Ok(code) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&told)))
            {
                let _ = send.send(code);
            }
        })
        .map_err(|_| NoAnswer)?;
    receive.recv_timeout(limit).map_err(|_| {
        abandoned.store(true, Ordering::SeqCst);
        NoAnswer
    })
}

/// The number the reference's script would have ended with.
fn answer(ask: &Ask, abandoned: &AtomicBool) -> i32 {
    match (ask, through_the_shell(ask, abandoned)) {
        (_, Err(_)) => 1,
        // WScript.Shell, which the reference read with, opens no other name.
        (Ask::Read { link, .. }, _) if !normcase(link).ends_with(".lnk") => 1,
        (Ask::Make(_), Ok(_)) => 0,
        (Ask::Read { .. }, Ok(target)) if target.is_empty() => 4,
        (Ask::Read { root, .. }, Ok(target)) => match (full_path(root), full_path(&target)) {
            (Some(root), Some(target)) => {
                let root = format!("{}\\", root.trim_end_matches('\\'));
                if normcase(&target).starts_with(&normcase(&root)) {
                    0
                } else {
                    3
                }
            }
            _ => 1,
        },
    }
}

/// `[IO.Path]::GetFullPath`, None where it throws: an empty path, a character no path has, a colon that is not the
/// drive's.
fn full_path(text: &str) -> Option<String> {
    let verbatim = text.starts_with("\\\\?\\");
    let refused = |(index, character): (usize, char)| match character {
        '"' | '<' | '>' | '|' | '*' => true,
        '?' => !verbatim,
        ':' => !verbatim && index != 1,
        other => other < ' ',
    };
    if text.trim().is_empty() || text.char_indices().any(refused) {
        return None;
    }
    let full = std::path::absolute(text).ok()?;
    Some(full.to_string_lossy().into_owned())
}

/// The shell's work, on the calling thread: a single-threaded apartment up for it and down again after, as the
/// reference's `powershell.exe` ran it. Making answers an empty text; reading answers the target, empty where the file
/// is no shortcut the shell loads or names no file.
fn through_the_shell(ask: &Ask, abandoned: &AtomicBool) -> windows::core::Result<String> {
    let mut target = [0u16; 260];
    // SAFETY: the apartment is this thread's own (`within`), closed once and only where it opened, after the closure has
    // released every interface it made; each text handed over is a NUL-terminated vector that outlives its call; the
    // buffer is this frame's, its length passed with it; the property's value borrows `aumid`, which outlives both calls
    // that read it, and `ManuallyDrop` keeps PropVariantClear from freeing a vector COM never allocated.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let done = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let file: IPersistFile = link.cast()?;
            let contents = match ask {
                Ask::Read { link: from, .. } => {
                    // A file that does not load leaves an empty shortcut: no target, as WScript.Shell reads it.
                    if file.Load(PCWSTR(wide(from).as_ptr()), STGM_READ).is_ok() {
                        let _ = link.GetPath(&mut target, std::ptr::null_mut(), 0);
                    }
                    return Ok(());
                }
                Ask::Make(contents) => contents,
            };
            link.SetPath(PCWSTR(wide(&contents.target).as_ptr()))?;
            if !contents.arguments.is_empty() {
                link.SetArguments(PCWSTR(wide(&contents.arguments).as_ptr()))?;
            }
            if !contents.working_folder.is_empty() {
                link.SetWorkingDirectory(PCWSTR(wide(&contents.working_folder).as_ptr()))?;
            }
            if !contents.icon.is_empty() {
                link.SetIconLocation(PCWSTR(wide(&contents.icon).as_ptr()), 0)?;
            }
            link.SetDescription(PCWSTR(wide(&contents.description).as_ptr()))?;
            let mut aumid = wide(&contents.aumid);
            let value = ManuallyDrop::new(PROPVARIANT {
                Anonymous: PROPVARIANT_0 {
                    Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                        vt: VT_LPWSTR,
                        Anonymous: PROPVARIANT_0_0_0 {
                            pwszVal: PWSTR(aumid.as_mut_ptr()),
                        },
                        ..Default::default()
                    }),
                },
            });
            let store: IPropertyStore = link.cast()?;
            store.SetValue(&PKEY_AppUserModel_ID, &*value)?;
            store.Commit()?;
            if abandoned.load(Ordering::SeqCst) {
                // The caller has already said that it failed: nothing is written behind its back.
                return Err(windows::core::Error::from_hresult(E_ABORT));
            }
            file.Save(PCWSTR(wide(&contents.link).as_ptr()), true)
        })();
        CoUninitialize();
        done?;
    }
    let read = from_wide(&target);
    if let Ask::Read { link, .. } = ask
        && read.is_empty()
    {
        // The shell builds the path from the shortcut's item list, which it can only walk through the registry's shell
        // folders; in a process whose registry is a private, empty one (car-core-stub's, `registry::NO_REAL_REGISTRY`)
        // some Windows builds answer nothing. The path the file itself records is the one WScript.Shell read.
        return Ok(recorded_target_of(Path::new(link)).unwrap_or_default());
    }
    Ok(read)
}

/// The most of a shortcut file read for its recorded path: a shortcut is a few kilobytes.
const LINK_BYTES: u64 = 1 << 20;

fn recorded_target_of(link: &Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(link)
        .ok()?
        .take(LINK_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    recorded_target(&bytes)
}

/// The local path a shortcut file records for what it opens (MS-SHLLINK 2.1 and 2.3: the header, the item list skipped,
/// then the LinkInfo's local base path and common path suffix, in UTF-16 where the file carries it and otherwise in the
/// system's ANSI code page). None for bytes that are not a shortcut, a shortcut that records no local path (one to a
/// network share or to no file), or one whose offsets point outside it.
pub fn recorded_target(bytes: &[u8]) -> Option<String> {
    const HEADER: usize = 0x4C;
    const LINK_CLSID: [u8; 16] = [
        0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x46,
    ];
    const HAS_ITEM_LIST: u32 = 0x1;
    const HAS_LINK_INFO: u32 = 0x2;
    const LOCAL_BASE_PATH: u32 = 0x1;
    const UNICODE_HEADER: usize = 0x24;
    let at = |from: &[u8], offset: usize| -> Option<u32> {
        let four = from.get(offset..offset.checked_add(4)?)?;
        Some(u32::from_le_bytes([four[0], four[1], four[2], four[3]]))
    };
    if at(bytes, 0)? as usize != HEADER || bytes.get(4..20)? != LINK_CLSID {
        return None;
    }
    let flags = at(bytes, 0x14)?;
    let mut info_start = HEADER;
    if flags & HAS_ITEM_LIST != 0 {
        let two = bytes.get(HEADER..HEADER + 2)?;
        info_start = HEADER + 2 + usize::from(u16::from_le_bytes([two[0], two[1]]));
    }
    if flags & HAS_LINK_INFO == 0 {
        return None;
    }
    let info_size = at(bytes, info_start)? as usize;
    let info = bytes.get(info_start..info_start.checked_add(info_size)?)?;
    let header = at(info, 4)? as usize;
    if at(info, 8)? & LOCAL_BASE_PATH == 0 {
        return None;
    }
    let (base, suffix) = if header >= UNICODE_HEADER {
        (
            utf16_at(info, at(info, 28)? as usize)?,
            utf16_at(info, at(info, 32)? as usize)?,
        )
    } else {
        (
            ansi_at(info, at(info, 16)? as usize)?,
            ansi_at(info, at(info, 24)? as usize)?,
        )
    };
    let path = base + &suffix;
    (!path.is_empty()).then_some(path)
}

/// The NUL-terminated UTF-16 text at `offset` of `info`.
fn utf16_at(info: &[u8], offset: usize) -> Option<String> {
    let mut units = Vec::new();
    for pair in info.get(offset..)?.as_chunks::<2>().0 {
        match u16::from_le_bytes(*pair) {
            0 => return Some(String::from_utf16_lossy(&units)),
            unit => units.push(unit),
        }
    }
    None
}

/// The NUL-terminated text at `offset` of `info`, in the system's ANSI code page.
pub(crate) fn ansi_at(info: &[u8], offset: usize) -> Option<String> {
    use windows::Win32::Globalization::{
        CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar,
    };
    let rest = info.get(offset..)?;
    let text = &rest[..rest.iter().position(|&byte| byte == 0)?];
    if text.is_ascii() {
        return Some(text.iter().map(|&byte| char::from(byte)).collect());
    }
    // SAFETY: both calls read `text`, a slice of ours, and the second writes at most `wide.len()` units into `wide`,
    // which is ours and as long as the first call said the text needs.
    let wide = unsafe {
        let units = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), text, None);
        let mut wide = vec![0u16; usize::try_from(units).ok().filter(|&n| n > 0)?];
        let written = MultiByteToWideChar(
            CP_ACP,
            MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
            text,
            Some(&mut wide),
        );
        (written == units).then_some(wide)?
    };
    Some(String::from_utf16_lossy(&wide))
}

/// What a shortcut opens and how it is described: the arguments of `install` that travel together.
pub struct Shortcut<'a> {
    pub target: &'a Path,
    pub arguments: &'a str,
    pub icon: Option<&'a Path>,
    pub aumid: Option<&'a str>,
    pub description: &'a str,
}

fn write(
    shell: &dyn Shell,
    destination: &Path,
    shortcut: &Shortcut,
    cannot_create: &'static str,
    not_written: &'static str,
) -> Result<bool, ShortcutError> {
    let ask = Ask::Make(Contents::of(destination, shortcut));
    match shell.ask(&ask, Duration::from_secs(TIMEOUT_SECONDS)) {
        Ok(0) if destination.is_file() => Ok(true),
        Ok(_) => Err(failed(not_written)),
        Err(_) => Err(failed(cannot_create)),
    }
}

/// Create or replace our Start Menu shortcut. True when written.
pub fn install(
    shell: &dyn Shell,
    target: &Path,
    arguments: &str,
    icon: Option<&Path>,
    aumid: Option<&str>,
    description: &str,
) -> Result<bool, ShortcutError> {
    let destination = shortcut_path();
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|_| failed("Cannot create the Start Menu folder"))?;
    }
    write(
        shell,
        &destination,
        &Shortcut {
            target,
            arguments,
            icon,
            aumid,
            description,
        },
        "Cannot create the Start Menu entry",
        "The Start Menu entry could not be written",
    )
}

/// Remove only the shortcut at our own name and location. Idempotent.
pub fn uninstall() -> bool {
    try_uninstall().unwrap_or(false)
}

pub fn try_uninstall() -> std::io::Result<bool> {
    let path = shortcut_path();
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => (),
        Ok(_) => return Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    }
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// The person's Desktop, where Windows says it is (a Desktop redirected to OneDrive is there, never under the
/// profile). None where Windows cannot say.
pub fn desktop_dir() -> Option<PathBuf> {
    desktop_from(std::env::var(DESKTOP_ENV).ok(), known_desktop)
}
fn desktop_from(given: Option<String>, known: impl FnOnce() -> Option<String>) -> Option<PathBuf> {
    if let Some(given) = given.filter(|given| !given.is_empty()) {
        return Some(PathBuf::from(pathlib_text(&given)));
    }
    let text = known()?;
    (!text.is_empty()).then(|| PathBuf::from(pathlib_text(&text)))
}
fn known_desktop() -> Option<String> {
    // SAFETY: the folder id is a constant; the call answers a NUL-terminated string that is ours, read up to its NUL and
    // then freed once with CoTaskMemFree.
    let text = unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Desktop, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let length = (0..).take_while(|&offset| *path.0.add(offset) != 0).count();
        let text = from_wide(std::slice::from_raw_parts(path.0, length));
        CoTaskMemFree(Some(path.0 as *const _));
        text
    };
    Some(text)
}

#[test]
fn redirected_desktop_follows_the_known_folder() {
    let redirected = r"D:\ExampleUser\Cloud\Desktop";
    for given in [None, Some(String::new())] {
        assert_eq!(
            desktop_from(given, || Some(redirected.into())),
            Some(PathBuf::from(redirected))
        );
    }
    assert_eq!(desktop_from(None, || None), None);
    assert_eq!(
        desktop_from(Some(redirected.into()), || panic!()),
        Some(PathBuf::from(redirected))
    );
}

pub fn desktop_path() -> Option<PathBuf> {
    desktop_dir().map(|folder| folder.join(SHORTCUT_NAME))
}

fn present(link: &Path) -> bool {
    std::fs::symlink_metadata(link).is_ok()
}

/// Whether the shortcut `link` opens something inside the installation at `home`, asked of the shell, which reads it
/// and saves nothing. Errors where it cannot be told, which is never an answer of yes.
pub fn inside(shell: &dyn Shell, link: &Path, home: &Path) -> Result<bool, ShortcutError> {
    let is_link = std::fs::symlink_metadata(link)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    if !link.is_file() || is_link {
        return Ok(false);
    }
    let ask = Ask::Read {
        link: pathlib_text(&link.to_string_lossy()),
        root: resolved(&home.to_string_lossy()),
    };
    match shell.ask(&ask, Duration::from_secs(TIMEOUT_SECONDS)) {
        Ok(code @ (0 | 3 | 4)) => Ok(code == 0),
        _ => Err(failed("The shortcut on the Desktop could not be read")),
    }
}

/// `root` is `target`'s folder or above it, as pathlib compares: `Path.parents`, case-insensitively.
fn is_ancestor(root: &str, target: &str) -> bool {
    let wanted = normcase(root);
    let mut current = pathlib_text(target);
    while let Some(cut) = current.rfind('\\') {
        let mut parent = current[..cut].to_string();
        if parent.len() == 2 && parent.ends_with(':') {
            parent.push('\\');
        }
        if parent.is_empty() {
            parent = "\\".to_string();
        }
        if normcase(&parent) == wanted {
            return true;
        }
        if parent.ends_with('\\') {
            break;
        }
        current = parent;
    }
    false
}

/// Create or replace this installation's shortcut on the Desktop. Refused where another shortcut has the name
/// (`DesktopTaken`) or where it cannot be written; what it opens must be inside the installation.
pub fn install_desktop(
    shell: &dyn Shell,
    home: &Path,
    target: &Path,
    arguments: &str,
    icon: Option<&Path>,
    aumid: Option<&str>,
    description: &str,
) -> Result<bool, ShortcutError> {
    let root = resolved(&home.to_string_lossy());
    if !is_ancestor(&root, &resolved(&target.to_string_lossy())) {
        return Err(failed(
            "What the Desktop shortcut would open is not inside this installation",
        ));
    }
    let link = desktop_path().ok_or_else(|| failed("Windows did not say where the Desktop is"))?;
    if present(&link) && !inside(shell, &link, Path::new(&root))? {
        return Err(ShortcutError::DesktopTaken);
    }
    if !link.parent().is_some_and(Path::is_dir) {
        return Err(failed("The Desktop folder is not there"));
    }
    write(
        shell,
        &link,
        &Shortcut {
            target,
            arguments,
            icon,
            aumid,
            description,
        },
        "Cannot create the Desktop shortcut",
        "The Desktop shortcut could not be written",
    )
}

pub const DESKTOP_DELETE_FAILED: &str = "The Desktop shortcut could not be removed";

/// Remove the shortcut on the Desktop if it is this installation's, and nothing else. Idempotent.
pub fn uninstall_desktop(shell: &dyn Shell, home: &Path) -> Result<bool, ShortcutError> {
    let Some(link) = desktop_path() else {
        return Ok(false);
    };
    if !present(&link) || !inside(shell, &link, home)? {
        return Ok(false);
    }
    std::fs::remove_file(&link).map_err(|_| failed(DESKTOP_DELETE_FAILED))?;
    Ok(true)
}
