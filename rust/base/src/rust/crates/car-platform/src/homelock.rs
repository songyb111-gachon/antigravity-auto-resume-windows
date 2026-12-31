//! Two locks: the installer's, which is waited for, and our own home's, which is held (`win/homelock.py`,
//! `win/folderid.py`).
//!
//! While an installation, a repair or an update holds its lock nothing starts a watcher, and a watcher holds an
//! exclusive lock on the home it is watching for its whole life, so two of them cannot run over one state. The lock
//! is a byte-range lock on the first byte of a file of ours (`LockFileEx`, exclusive, fail at once) - the range
//! `msvcrt.locking` locks - so a Rust watcher and a Python watcher exclude one another.
//!
//! No `LockFileEx`/byte-lock probe exists anywhere in this tool on a file of Codex's, by design: acquiring the
//! thread writer lock, even for microseconds, could make the ChatGPT app's own try-lock fail.

use std::fs::File;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx,
    UnlockFileEx,
};
use windows::Win32::System::IO::OVERLAPPED;
use windows::core::HRESULT;

use crate::kernel::refuse_if_squatted;
use crate::names::{INSTALL_LOCK, identity_lock_path};
use crate::paths::wide;
use crate::win::Handle;
use car_machine::domain::errors::AdapterError;

const READ_CONTROL: u32 = 0x0002_0000;

/// True while an installation, repair or update holds its lock; it only opens the mutex, never waits on it and
/// never owns it, even for an instant. A name that does not exist is no installation - and nor is one a program of lower
/// rights or of another account made, which would keep every watcher from starting for as long as it liked.
pub fn install_in_progress() -> bool {
    installation_holds(INSTALL_LOCK)
}

fn installation_holds(name: &str) -> bool {
    match crate::win::open_mutex(READ_CONTROL, &wide(name)) {
        // The handle is closed at once: the lock is only looked at. One whose maker cannot be told is an installation's.
        Ok(handle) => {
            Handle::new(handle).is_none_or(|handle| match refuse_if_squatted(handle, true) {
                Ok(_) => true,
                Err(squatted) => squatted.open.is_some(),
            })
        }
        // Its maker may always ask who made it, and an installer lets this account: one refused is neither's.
        Err(error) => ![ERROR_FILE_NOT_FOUND, ERROR_ACCESS_DENIED]
            .map(|code| HRESULT::from_win32(code.0))
            .contains(&error.code()),
    }
}

/// `<volume serial>-<file index>` of the folder `path` names, as 8 and 16 lowercase hex digits - or None where it
/// cannot be told: no such folder, a file, or a folder Windows will not open. It names the folder whatever it is
/// spelled as (a junction, a subst drive, a share of the same disk). Read only.
pub fn folder_identity(path: &Path) -> Option<String> {
    if !path.is_dir() {
        return None;
    }
    let found = crate::files::information(path)?;
    if found.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0 {
        return None;
    }
    let index = (u64::from(found.nFileIndexHigh) << 32) | u64::from(found.nFileIndexLow);
    Some(format!("{:08x}-{:016x}", found.dwVolumeSerialNumber, index))
}

fn locked_range() -> OVERLAPPED {
    OVERLAPPED::default()
}

/// A file of ours with its first byte held exclusively.
struct Held {
    file: File,
}

/// A synced placeholder is the file itself. Accept only a recognised cloud tag
/// (IO_REPARSE_TAG_CLOUD and its numbered variants), never an unreadable tag.
fn cloud_entry(path: &Path, directory: bool, tag: impl FnOnce(&Path) -> Option<u32>) -> bool {
    tag(path).is_some_and(|value| value & !0x0000_f000 == 0x9000_001a)
        && std::fs::symlink_metadata(path).is_ok_and(|meta| {
            if directory {
                meta.is_dir()
            } else {
                meta.is_file()
            }
        })
}

impl Held {
    fn take(path: &Path, startup: bool) -> Result<Held, AdapterError> {
        if let Some(parent) = path.parent() {
            let safe = || {
                let check = |p: &Path, directory| {
                    use std::os::windows::fs::MetadataExt;
                    match std::fs::symlink_metadata(p) {
                        Ok(m) if m.file_attributes() & 0x400 != 0 => {
                            cloud_entry(p, directory, crate::links::reparse_tag)
                        }
                        Ok(m) => {
                            if directory {
                                m.is_dir()
                            } else {
                                m.is_file()
                            }
                        }
                        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
                    }
                };
                parent.parent().is_some_and(|top| check(top, true))
                    && check(parent, true)
                    && check(path, false)
            };
            if !safe() {
                return Err(AdapterError("home_lock_unavailable"));
            }
            std::fs::create_dir_all(parent).map_err(|_| AdapterError("home_lock_unavailable"))?;
            if !safe() {
                return Err(AdapterError("home_lock_unavailable"));
            }
        }
        // Shared for reading and writing only, as os.open shares: a held lock cannot be deleted (Remove-HomeLocks).
        // Never truncate a previous writer's bytes. Retry sharing violations
        // only at startup, not a held byte-range lock or a periodic probe.
        let open = || {
            car_machine::pyfile::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path)
        };
        let mut file = open();
        if startup {
            for millis in [50, 150, 350, 550] {
                if file.as_ref().err().and_then(std::io::Error::raw_os_error) != Some(32) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(millis));
                file = open();
            }
        }
        let file = file.map_err(|_| AdapterError("home_lock_unavailable"))?;
        let mut range = locked_range();
        // SAFETY: the handle belongs to `file`, which outlives the lock.
        let locked = unsafe {
            LockFileEx(
                HANDLE(file.as_raw_handle()),
                LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                None,
                1,
                0,
                &mut range,
            )
        };
        if locked.is_err() {
            return Err(AdapterError("home_lock_busy"));
        }
        Ok(Held { file })
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut range = locked_range();
        // SAFETY: the range this value locked.
        unsafe {
            let _ = UnlockFileEx(HANDLE(self.file.as_raw_handle()), None, 1, 0, &mut range);
        }
    }
}

/// An exclusive lock, for the watcher's whole life, on our own files for one Codex home: the one named by the
/// home's resolved path (as since v0.6.0, so a watcher of an earlier version is still excluded by the same
/// spelling) and one named by the folder's identity, which no spelling changes. Either busy is busy, and nothing is
/// left held. Only a missing default home can reserve its path alone until it appears.
pub struct HomeLock {
    pub home: PathBuf,
    pub root: String,
    pub path: PathBuf,
    pub require_identity: bool,
    pub identity: Option<String>,
    path_lock: Option<Held>,
    id_lock: Option<Held>,
}

impl HomeLock {
    pub fn new(
        codex_home: &str,
        base: Option<&str>,
        require_identity: bool,
    ) -> Result<Self, AdapterError> {
        let root = crate::names::lock_root(base).ok_or(AdapterError("home_lock_unavailable"))?;
        let path = crate::names::home_lock_path(codex_home, Some(&root))
            .ok_or(AdapterError("windows_required"))?;
        Ok(HomeLock {
            home: PathBuf::from(codex_home),
            root,
            path,
            require_identity,
            identity: None,
            path_lock: None,
            id_lock: None,
        })
    }

    pub fn held(&self) -> bool {
        self.path_lock.is_some()
            && self.id_lock.is_some()
            && folder_identity(&self.home) == self.identity
    }

    /// A default home can appear after startup. Bind it before building its engine.
    /// Never transfer a running engine's claims to a replacement folder.
    pub fn ready(&mut self) -> bool {
        if self.path_lock.is_some() && self.id_lock.is_none() {
            let Some(id) = folder_identity(&self.home) else {
                return false;
            };
            let Ok(lock) = Held::take(&identity_lock_path(&self.root, &id), false) else {
                return false;
            };
            self.id_lock = Some(lock);
            self.identity = Some(id);
        }
        self.held()
    }

    pub fn enter(&mut self) -> Result<(), AdapterError> {
        self.enter_with(folder_identity)
    }

    fn enter_with(
        &mut self,
        mut identify: impl FnMut(&Path) -> Option<String>,
    ) -> Result<(), AdapterError> {
        let mut identity = identify(&self.home);
        // A scanner can briefly deny the lookup. Retry only at default-home startup,
        // never in held() or ready(), and never substitute a path for an existing folder.
        if identity.is_none() && !self.require_identity && self.home.is_dir() {
            for delay in [50, 150, 350, 550] {
                std::thread::sleep(std::time::Duration::from_millis(delay));
                identity = identify(&self.home);
                if identity.is_some() {
                    break;
                }
            }
            if identity.is_none() {
                return Err(AdapterError("home_unavailable"));
            }
        }
        // A default home that does not exist yet may bind later (ready). A folder
        // Windows cannot identify, including a dangling link, is not such a home.
        if identity.is_none()
            && (self.require_identity
                || !std::fs::symlink_metadata(&self.home)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound))
        {
            return Err(AdapterError("home_unavailable"));
        }
        let first = Held::take(&self.path, !self.require_identity)?;
        let second = match &identity {
            Some(identity) => Some(Held::take(
                &identity_lock_path(&self.root, identity),
                !self.require_identity,
            )?),
            None => None,
        };
        self.path_lock = Some(first);
        self.id_lock = second;
        self.identity = identity;
        Ok(())
    }

    pub fn exit(&mut self) {
        self.id_lock = None;
        self.path_lock = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::PCWSTR;

    #[test]
    fn an_older_nonempty_lock_is_taken_without_truncating_it() {
        existing_lock("bytes", false);
    }

    #[test]
    fn an_exclusive_open_for_a_second_does_not_stop_startup() {
        existing_lock("held", true);
    }

    fn existing_lock(name: &str, held: bool) {
        use std::os::windows::fs::OpenOptionsExt;
        let base = std::env::temp_dir().join(format!("car-setup-{name}-{}", std::process::id()));
        let root = base.join("locks");
        let home = base.join("codex");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let make = || HomeLock::new(home.to_str().unwrap(), root.to_str(), false).unwrap();
        let mut lock = make();
        let bytes: &[u8] = if held { b"" } else { b"older" };
        std::fs::write(&lock.path, bytes).unwrap();
        let release = held.then(|| {
            let file = std::fs::File::options()
                .read(true)
                .share_mode(0)
                .open(&lock.path)
                .unwrap();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(1));
                drop(file);
            })
        });
        let result = lock.enter();
        if let Some(release) = release {
            release.join().unwrap();
        }
        if result.is_ok() {
            assert_eq!(make().enter().unwrap_err().0, "home_lock_busy");
        }
        lock.exit();
        let after = std::fs::read(&lock.path).unwrap();
        std::fs::remove_dir_all(base).unwrap();
        assert_eq!(after, bytes);
        result.unwrap();
    }

    #[test]
    fn a_briefly_unreadable_identity_is_checked_again_before_starting() {
        let base = std::env::temp_dir().join(format!("car-lock-retry-{}", std::process::id()));
        let home = base.join("\u{d55c}\u{ae00}.User");
        std::fs::create_dir_all(&home).unwrap();
        let mut lock = HomeLock::new(
            home.to_str().unwrap(),
            base.join("new/locks").to_str(),
            false,
        )
        .unwrap();
        let mut first = true;
        let result = lock.enter_with(|path| {
            if std::mem::take(&mut first) {
                None
            } else {
                folder_identity(path)
            }
        });
        let held = lock.held();
        lock.exit();
        let denied = lock.enter_with(|_| None);
        assert_eq!(denied.unwrap_err().0, "home_unavailable");
        assert!(!lock.held());
        std::fs::remove_dir_all(base).unwrap();
        result.unwrap();
        assert!(held);
    }

    #[test]
    fn a_redirected_lock_directory_can_be_a_cloud_placeholder_but_never_a_junction() {
        let path = std::env::temp_dir().join(format!("car-cloud-lock-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let accepts = |tag| cloud_entry(&path, true, |_| tag);
        let cloud = accepts(Some(0x9000_001a));
        let unknown = accepts(None);
        let junction = accepts(Some(crate::links::MOUNT_POINT_TAG));
        std::fs::remove_dir(path).unwrap();
        assert!(cloud && !unknown && !junction);
    }

    /// A mutex made with the security `sddl` says.
    fn made(name: &str, sddl: &str) -> Handle {
        let (name, sddl) = (wide(name), wide(sddl));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: terminated names that outlive the calls; the descriptor is freed once the mutex is made.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .unwrap();
            let _descriptor = crate::win::Local::new(descriptor.0);
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            Handle::new(CreateMutexW(Some(&attributes), true, PCWSTR(name.as_ptr())).unwrap())
                .unwrap()
        }
    }

    /// Never the installer's own name: the watcher of this PC looks at that one.
    #[test]
    fn an_installation_holds_only_a_lock_of_this_account_at_its_own_level() {
        let name = format!(
            "Local\\car-install-lock-{}",
            crate::random::token_hex(8).unwrap()
        );
        assert!(!installation_holds(&name), "nobody holds it");
        let own = crate::win::create_mutex(&wide(&name)).0.unwrap();
        assert!(installation_holds(&name), "an installer's, as it makes it");
        drop(Handle::new(own));
        // Made by a program of low rights, which may put anything on it: open to everyone, or to nobody.
        for low in [
            "D:(A;;GA;;;WD)S:(ML;;NW;;;LW)",
            "D:(D;;0x100000;;;WD)S:(ML;;NW;;;LW)",
        ] {
            let held = made(&name, low);
            assert!(!installation_holds(&name), "{low}");
            drop(held);
        }
        // One that refuses even its maker's question is no installer's.
        let held = made(&name, "D:(D;;GA;;;WD)(D;;GA;;;OW)");
        assert!(!installation_holds(&name));
        drop(held);
    }
}
