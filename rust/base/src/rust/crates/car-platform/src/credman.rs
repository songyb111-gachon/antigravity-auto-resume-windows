//! Windows Credential Manager (seat S7.2a; the advanced edition's `credentials.py`, `WindowsCredentials`): generic
//! credentials of the signed-in user, persisted on this machine, under targets the caller built.
//!
//! [`Backend`] is what the caller stores through; [`Windows`] is the real one (`CredReadW`, `CredWriteW`,
//! `CredDeleteW`), refusing any target outside the prefix it was made with; [`Memory`] is the stand-in every test and
//! probe hands in. No test reaches the real Credential Manager (P7-DESIGN 4): [`Windows`] has no test here, and its one
//! live round trip, if ever, is the main session's in acceptance.

use std::collections::BTreeMap;
use std::sync::Mutex;

use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_PERSIST, CRED_TYPE, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
};
use windows::core::{PCWSTR, PWSTR};

/// A secret that could not be named, read, written or deleted (`SecretError`). Never says what it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CredError(pub &'static str);

impl std::fmt::Display for CredError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for CredError {}

/// Where secrets are stored: `read`, `write`, `delete` by target.
pub trait Backend: Send + Sync {
    /// The secret under `target`, or None where there is none.
    fn read(&self, target: &str) -> Result<Option<String>, CredError>;
    fn write(&self, target: &str, secret: &str) -> Result<(), CredError>;
    /// Whether there was one to delete.
    fn delete(&self, target: &str) -> Result<bool, CredError>;
}

/// The real Credential Manager, for targets under `prefix` alone.
pub struct Windows {
    pub prefix: &'static str,
}

const NOT_OURS: CredError = CredError("not a target of this edition");
/// `CRED_TYPE_GENERIC`, `CRED_PERSIST_LOCAL_MACHINE` and `ERROR_NOT_FOUND`, as `credentials.py` names them.
pub const GENERIC: u32 = 1;
pub const PERSIST_LOCAL_MACHINE: u32 = 2;
pub const NOT_FOUND: u32 = 1168;
/// The user name every credential of this edition is written with.
pub const USER: &str = include!("../../car-brand/src/product.in").slug;

/// One credential as `CredWriteW` is handed it (`_CREDENTIAL`'s fields this edition sets; the others are zero).
pub struct Credential<'a> {
    pub flags: u32,
    pub kind: u32,
    pub target: &'a str,
    pub blob: &'a [u8],
    pub persist: u32,
    pub user: &'a str,
}

/// What `CredReadW` found: its blob (`string_at(CredentialBlob, CredentialBlobSize)`), and the handle `CredFree` is
/// handed back.
pub struct Found {
    pub blob: Vec<u8>,
    pub handle: usize,
}

/// advapi32's four credential calls as [`Windows`] makes them: each its call's result, a failed one the error it left
/// (`GetLastError`, `ctypes.get_last_error()`). The product's are [`System`]'s. **Test seam** (seat proxy5b4): a harness
/// hands a stand-in to [`Through`] (the reference's `WindowsCredentials(library)`), which the product never makes.
pub trait Calls: Send + Sync {
    /// `CredWriteW(&credential, flags)`.
    fn cred_write(&self, credential: &Credential<'_>, flags: u32) -> Result<(), u32>;
    /// `CredReadW(target, kind, flags, &found)`.
    fn cred_read(&self, target: &str, kind: u32, flags: u32) -> Result<Found, u32>;
    /// `CredFree(found)`.
    fn cred_free(&self, found: Found);
    /// `CredDeleteW(target, kind, flags)`.
    fn cred_delete(&self, target: &str, kind: u32, flags: u32) -> Result<(), u32>;
}

/// Windows' own advapi32.
pub struct System;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The Win32 error a failed call left (`GetLastError`), from the HRESULT the `windows` crate made of it.
fn last_error(error: &windows::core::Error) -> u32 {
    let code = error.code().0 as u32;
    if code & 0xFFFF_0000 == 0x8007_0000 {
        code & 0xFFFF
    } else {
        code
    }
}

impl Calls for System {
    fn cred_write(&self, credential: &Credential<'_>, flags: u32) -> Result<(), u32> {
        let mut name = wide(credential.target);
        let mut user = wide(credential.user);
        let mut data = credential.blob.to_vec();
        let made = CREDENTIALW {
            Flags: CRED_FLAGS(credential.flags),
            Type: CRED_TYPE(credential.kind),
            TargetName: PWSTR(name.as_mut_ptr()),
            CredentialBlobSize: data.len() as u32,
            CredentialBlob: data.as_mut_ptr(),
            Persist: CRED_PERSIST(credential.persist),
            UserName: PWSTR(user.as_mut_ptr()),
            ..Default::default()
        };
        // SAFETY: every pointer in `made` points at a buffer that outlives the call.
        unsafe { CredWriteW(&made, flags) }.map_err(|error| last_error(&error))
    }

    fn cred_read(&self, target: &str, kind: u32, flags: u32) -> Result<Found, u32> {
        let name = wide(target);
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: `name` is NUL-terminated and outlives the call; `found` is freed with CredFree (`cred_free`).
        unsafe {
            CredReadW(
                PCWSTR(name.as_ptr()),
                CRED_TYPE(kind),
                Some(flags),
                &mut found,
            )
        }
        .map_err(|error| last_error(&error))?;
        // SAFETY: CredReadW succeeded, so `found` points at a credential whose blob is `CredentialBlobSize` bytes.
        let blob = unsafe {
            let credential = &*found;
            if credential.CredentialBlob.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(
                    credential.CredentialBlob,
                    credential.CredentialBlobSize as usize,
                )
                .to_vec()
            }
        };
        Ok(Found {
            blob,
            handle: found as usize,
        })
    }

    fn cred_free(&self, found: Found) {
        // SAFETY: `handle` is the credential CredReadW answered, freed once, here.
        unsafe { CredFree(found.handle as *const core::ffi::c_void) };
    }

    fn cred_delete(&self, target: &str, kind: u32, flags: u32) -> Result<(), u32> {
        let name = wide(target);
        // SAFETY: `name` is NUL-terminated and outlives the call.
        unsafe { CredDeleteW(PCWSTR(name.as_ptr()), CRED_TYPE(kind), Some(flags)) }
            .map_err(|error| last_error(&error))
    }
}

/// `_ours(target)`.
fn ours<'t>(prefix: &str, target: &'t str) -> Result<&'t str, CredError> {
    if !target.starts_with(prefix) {
        return Err(NOT_OURS);
    }
    Ok(target)
}

/// `WindowsCredentials.read`: None where there is none (ERROR_NOT_FOUND); else the blob read, freed and decoded.
fn read_through(
    calls: &dyn Calls,
    prefix: &str,
    target: &str,
) -> Result<Option<String>, CredError> {
    let target = ours(prefix, target)?;
    let found = match calls.cred_read(target, GENERIC, 0) {
        Ok(found) => found,
        Err(NOT_FOUND) => return Ok(None),
        Err(_) => return Err(CredError("the secret could not be read")),
    };
    let blob = found.blob.clone();
    calls.cred_free(found);
    String::from_utf8(blob)
        .map(Some)
        .map_err(|_| CredError("the secret could not be read"))
}

/// `WindowsCredentials.write`: a generic credential, persisted on this machine, under this edition's user name.
fn write_through(
    calls: &dyn Calls,
    prefix: &str,
    target: &str,
    secret: &str,
) -> Result<(), CredError> {
    let credential = Credential {
        flags: 0,
        kind: GENERIC,
        target: ours(prefix, target)?,
        blob: secret.as_bytes(),
        persist: PERSIST_LOCAL_MACHINE,
        user: USER,
    };
    calls
        .cred_write(&credential, 0)
        .map_err(|_| CredError("the secret could not be written"))
}

/// `WindowsCredentials.delete`: whether there was one (ERROR_NOT_FOUND: there was none).
fn delete_through(calls: &dyn Calls, prefix: &str, target: &str) -> Result<bool, CredError> {
    match calls.cred_delete(ours(prefix, target)?, GENERIC, 0) {
        Ok(()) => Ok(true),
        Err(NOT_FOUND) => Ok(false),
        Err(_) => Err(CredError("the secret could not be deleted")),
    }
}

/// What a secret refused by the Rust lane's guard answers (`realworld::NO_REAL_SECRETS`).
const REFUSED: CredError = CredError(crate::realworld::SECRETS_REFUSED);

impl Windows {
    /// The Rust lane's secrets guard, before anything else (even the prefix's look): where `CAR_NO_REAL_SECRETS` is
    /// set, nothing of this PC's Credential Manager is read, written or deleted; recorded, and refused.
    fn guarded(op: &str, target: &str) -> Result<(), CredError> {
        if crate::realworld::secret_refused(op, target) {
            return Err(REFUSED);
        }
        Ok(())
    }
}

impl Backend for Windows {
    fn read(&self, target: &str) -> Result<Option<String>, CredError> {
        Windows::guarded("read", target)?;
        read_through(&System, self.prefix, target)
    }

    fn write(&self, target: &str, secret: &str) -> Result<(), CredError> {
        Windows::guarded("write", target)?;
        write_through(&System, self.prefix, target, secret)
    }

    fn delete(&self, target: &str) -> Result<bool, CredError> {
        Windows::guarded("delete", target)?;
        delete_through(&System, self.prefix, target)
    }
}

/// **Test seam** (seat proxy5b4; the product never makes one): [`Windows`]' rules over advapi32's calls as a harness
/// hands them - the reference's `WindowsCredentials(library)` over a test's stand-in for advapi32.
pub struct Through {
    pub prefix: &'static str,
    pub calls: std::sync::Arc<dyn Calls>,
}

impl Backend for Through {
    fn read(&self, target: &str) -> Result<Option<String>, CredError> {
        read_through(self.calls.as_ref(), self.prefix, target)
    }

    fn write(&self, target: &str, secret: &str) -> Result<(), CredError> {
        write_through(self.calls.as_ref(), self.prefix, target, secret)
    }

    fn delete(&self, target: &str) -> Result<bool, CredError> {
        delete_through(self.calls.as_ref(), self.prefix, target)
    }
}

/// A Credential Manager of the caller's own, in memory: what every test and probe stores through.
#[derive(Default)]
pub struct Memory {
    pub secrets: Mutex<BTreeMap<String, String>>,
}

impl Backend for Memory {
    fn read(&self, target: &str) -> Result<Option<String>, CredError> {
        Ok(self
            .secrets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(target)
            .cloned())
    }

    fn write(&self, target: &str, secret: &str) -> Result<(), CredError> {
        self.secrets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(target.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, target: &str) -> Result<bool, CredError> {
        Ok(self
            .secrets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(target)
            .is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stand_in_keeps_what_it_was_given() {
        let memory = Memory::default();
        assert_eq!(memory.read("t"), Ok(None));
        memory.write("t", "s").expect("write");
        assert_eq!(memory.read("t"), Ok(Some("s".into())));
        assert_eq!(memory.delete("t"), Ok(true));
        assert_eq!(memory.delete("t"), Ok(false));
    }

    /// A stand-in for advapi32 (the reference test's `Advapi32`): what it was handed, and how often it freed.
    /// (kind, persist, user name, blob) of a credential the stand-in was handed.
    type Kept = (u32, u32, String, Vec<u8>);

    #[derive(Default)]
    struct Stand {
        written: Mutex<BTreeMap<String, Kept>>,
        freed: Mutex<usize>,
    }

    impl Calls for Stand {
        fn cred_write(&self, credential: &Credential<'_>, _flags: u32) -> Result<(), u32> {
            self.written.lock().expect("written").insert(
                credential.target.to_owned(),
                (
                    credential.kind,
                    credential.persist,
                    credential.user.to_owned(),
                    credential.blob.to_vec(),
                ),
            );
            Ok(())
        }
        fn cred_read(&self, target: &str, _kind: u32, _flags: u32) -> Result<Found, u32> {
            match self.written.lock().expect("written").get(target) {
                Some((_, _, _, blob)) => Ok(Found {
                    blob: blob.clone(),
                    handle: 7,
                }),
                None => Err(NOT_FOUND),
            }
        }
        fn cred_free(&self, found: Found) {
            assert_eq!(found.handle, 7);
            *self.freed.lock().expect("freed") += 1;
        }
        fn cred_delete(&self, target: &str, _kind: u32, _flags: u32) -> Result<(), u32> {
            match self.written.lock().expect("written").remove(target) {
                Some(_) => Ok(()),
                None => Err(NOT_FOUND),
            }
        }
    }

    /// The rules the real backend runs, over a stand-in (seat proxy5b4's seam): a generic credential persisted on this
    /// machine under this edition's user name, read and freed once, deleted, and none found read as none.
    #[test]
    fn the_rules_over_a_stand_in_write_a_generic_credential_read_it_and_free_it() {
        let stand = std::sync::Arc::new(Stand::default());
        let backend = Through {
            prefix: "Test/prefix/",
            calls: stand.clone(),
        };
        backend
            .write("Test/prefix/t", "s3cr\u{eb}t")
            .expect("write");
        assert_eq!(
            stand.written.lock().expect("written").get("Test/prefix/t"),
            Some(&(
                GENERIC,
                PERSIST_LOCAL_MACHINE,
                USER.to_owned(),
                "s3cr\u{eb}t".as_bytes().to_vec()
            ))
        );
        assert_eq!(
            backend.read("Test/prefix/t"),
            Ok(Some("s3cr\u{eb}t".into()))
        );
        assert_eq!(*stand.freed.lock().expect("freed"), 1);
        assert_eq!(backend.delete("Test/prefix/t"), Ok(true));
        assert_eq!(backend.read("Test/prefix/t"), Ok(None));
        assert_eq!(backend.delete("Test/prefix/t"), Ok(false));
        assert_eq!(backend.read("Other/x"), Err(NOT_OURS));
    }

    /// The real backend refuses a target outside its prefix before any call is made - the only part of it a test may
    /// reach (it makes no Windows call on this path).
    #[test]
    fn the_real_backend_refuses_a_target_outside_its_prefix_without_calling_windows() {
        let real = Windows {
            prefix: "Test/prefix/",
        };
        assert_eq!(real.read("Other/x"), Err(NOT_OURS));
        assert_eq!(real.write("Other/x", "s"), Err(NOT_OURS));
        assert_eq!(real.delete(""), Err(NOT_OURS));
    }
}
