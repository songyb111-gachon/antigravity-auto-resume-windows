//! Who Windows lets open the state folder (`win/acl.py`, Diagnostics).
//!
//! One documented Win32 question, asked only when Diagnostics is shown: the folder's access list
//! (`GetNamedSecurityInfoW`, the DACL only), read and never written. Each entry that lets someone in is compared
//! with the few that are expected there - this account, Windows itself (SYSTEM), the computer's administrators and
//! CREATOR OWNER - and an app's own sandbox (S-1-15-...), which runs as this account and is no other person. Anyone
//! else means other accounts on this PC can open the folder where the settings, the pending tasks and the logs are
//! kept. Codex's Windows sandbox group, `CodexSandboxUsers`, is told apart while every entry for it only reads.
//!
//! Only the verdict leaves this module: no security identifier, no account name and no path is kept or returned.
//! Nothing here fails: what cannot be read is UNKNOWN.

use crate::win::Local;
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
    GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
    DACL_SECURITY_INFORMATION, GetAce, GetAclInformation, GetSecurityDescriptorDacl,
    LABEL_SECURITY_INFORMATION, LookupAccountSidW, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID, SID_NAME_USE,
};
use windows::Win32::System::WindowsProgramming::GetComputerNameW;
use windows::core::{PCWSTR, PWSTR};

use crate::kernel::{sid_text, user_sid};
use crate::paths::{from_wide, wide_file};
use car_machine::vocab_gen::domain_vocabulary::StateAccess;

/// Windows itself, the administrators, and CREATOR OWNER - the three expected beside this account.
pub const EXPECTED: [&str; 3] = ["S-1-5-18", "S-1-5-32-544", "S-1-3-0"];
/// The prefix of an app sandbox's package and capability identifiers, which are not accounts.
pub const SANDBOX: &str = "S-1-15-";
pub const CODEX_SANDBOX_GROUP: &str = include!("../../car-brand/src/product.in").sandbox_group;
/// The folder's contents listed, its files read and run, their attributes and its security read, and the generic
/// read and execute rights that map onto those. Any other bit is more than reading.
pub const READ_ONLY: u32 = 0x0012_00A9 | 0x8000_0000 | 0x2000_0000;
/// Every right, for an entry handed in as an identifier alone.
pub const EVERYTHING: u32 = 0xFFFF_FFFF;
pub const SID_TYPE_ALIAS: i32 = 4;

/// (name, domain, SID_NAME_USE) Windows gives for an account.
pub type Account = (String, String, i32);

/// (identifier as text, access mask).
pub type Entry = (String, u32);

/// What one entry of an access list says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Allows,
    Refuses,
    /// A mandatory level, of a system access list.
    Level,
}

/// One entry of an access list, in its order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ace {
    pub kind: Kind,
    /// It holds only where a condition does.
    pub conditional: bool,
    /// It says nothing of the folder itself, only of what is made in it.
    pub inherit_only: bool,
    pub sid: String,
    pub mask: u32,
}

/// The entries of `list` - or None where one cannot be read or is of a kind this does not read.
fn entries_of(list: *const ACL) -> Option<Vec<Ace>> {
    let mut size = ACL_SIZE_INFORMATION::default();
    let mut found = Vec::new();
    // SAFETY: `list` is a live ACL (the caller's descriptor holds it); the size structure is this frame's, sized as
    // passed; each index is below the ACL's own count; every ACE begins with a header, each kind read here has the
    // access-allowed ACE's shape, and its SID starts at SidStart.
    unsafe {
        GetAclInformation(
            list,
            &mut size as *mut _ as *mut _,
            std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
        .ok()?;
        if size.AceCount > 1024 {
            return None; // no list a person made; what is past there would go unsaid
        }
        for index in 0..size.AceCount {
            let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
            GetAce(list, index, &mut ace).ok()?;
            let header = *(ace as *const ACE_HEADER);
            let (kind, conditional) = match header.AceType {
                0 => (Kind::Allows, false),
                1 => (Kind::Refuses, false),
                9 => (Kind::Allows, true),
                10 => (Kind::Refuses, true),
                0x11 => (Kind::Level, false),
                _ => return None,
            };
            let entry = &*(ace as *const ACCESS_ALLOWED_ACE);
            let sid = PSID(
                (ace as *mut u8).add(std::mem::offset_of!(ACCESS_ALLOWED_ACE, SidStart)) as *mut _,
            );
            found.push(Ace {
                kind,
                conditional,
                inherit_only: header.AceFlags & 0x8 != 0,
                sid: sid_text(sid)?,
                mask: entry.Mask,
            });
        }
    }
    Some(found)
}

/// (identifier, mask) for each entry of a DACL that lets someone in - or None when one cannot be read. A missing
/// DACL (NULL) lets everyone in everything: Everyone's, every right.
fn dacl_entries(dacl: *const ACL) -> Option<Vec<Entry>> {
    if dacl.is_null() {
        return Some(vec![("S-1-1-0".to_string(), EVERYTHING)]);
    }
    let entries = entries_of(dacl)?;
    if entries.iter().any(|each| each.conditional) {
        return None; // a kind this does not judge: unknown, never "only you"
    }
    let lets_in = |each: &Ace| each.kind == Kind::Allows && each.mask != 0; // a refusal lets no one in
    let entries = entries.into_iter().filter(lets_in);
    Some(entries.map(|each| (each.sid, each.mask)).collect())
}

/// Who owns a file or folder, what its access list says in its order - None where that is not to be judged: too long, or
/// of a kind not known here -, and its mandatory level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Security {
    pub owner: String,
    pub level: u32,
    pub entries: Option<Vec<Ace>>,
}

/// [`Security`] of the file or folder at `path`, or None where it cannot be read. A refusal under a condition is left out:
/// whether it holds is not known here.
pub(crate) fn security(path: &std::path::Path) -> Option<Security> {
    let name = wide_file(path);
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let (mut owner, mut dacl, mut sacl) =
        (PSID::default(), std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: out pointers of this frame; the descriptor the call allocates is owned (freed when the block ends) and
    // holds the owner and both lists, read before it goes.
    unsafe {
        let status = GetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut dacl),
            Some(&mut sacl),
            &mut descriptor,
        );
        if status.0 != 0 {
            return None;
        }
        let _descriptor = Local::new(descriptor.0);
        let entries = if dacl.is_null() {
            let everyone = |(sid, mask)| Ace {
                kind: Kind::Allows,
                conditional: false,
                inherit_only: false,
                sid,
                mask,
            };
            Some(dacl_entries(dacl)?.into_iter().map(everyone).collect())
        } else {
            entries_of(dacl).map(|mut entries| {
                entries.retain(|each| !(each.conditional && each.kind == Kind::Refuses));
                entries
            })
        };
        let labels = if sacl.is_null() {
            Vec::new()
        } else {
            entries_of(sacl)?
        };
        let level = labels
            .iter()
            .find(|each| each.kind == Kind::Level && !each.inherit_only);
        let level = level.and_then(|each| each.sid.rsplit('-').next()?.parse().ok());
        Some(Security {
            owner: sid_text(owner)?,
            level: level.unwrap_or(crate::kernel::SECURITY_MANDATORY_MEDIUM_RID),
            entries,
        })
    }
}

/// (identifier, access mask) for each entry of the folder's access list that lets someone in - or None when the list
/// cannot be read. An empty list is a folder nobody may open.
pub fn allowed_entries(path: &std::path::Path) -> Option<Vec<Entry>> {
    let name = wide_file(path);
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    // SAFETY: out pointers of this frame; the descriptor the call allocates is owned (freed when the block ends) and
    // holds the DACL read before it goes.
    unsafe {
        let status = GetNamedSecurityInfoW(
            PCWSTR(name.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut dacl),
            None,
            &mut descriptor,
        );
        if status.0 != 0 {
            return None;
        }
        let _descriptor = Local::new(descriptor.0);
        dacl_entries(dacl)
    }
}

/// `allowed_entries` for a security descriptor written as SDDL rather than read from a folder: the same reading of
/// the same structures, over a descriptor that exists only in this process - how the tests hold it without changing
/// any folder's access list.
pub fn described_entries(sddl: &str) -> Option<Vec<Entry>> {
    let text = crate::paths::wide(sddl);
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let mut present = windows::core::BOOL(0);
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut defaulted = windows::core::BOOL(0);
    // SAFETY: `text` is NUL-terminated; the descriptor the call makes is owned (freed when the block ends) and holds
    // the DACL read before it goes; out values of this frame.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(text.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
        .ok()?;
        let _descriptor = Local::new(descriptor.0);
        if GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted).is_err() {
            return None;
        }
        dacl_entries(if present.as_bool() {
            dacl
        } else {
            std::ptr::null()
        })
    }
}

/// The identifiers `allowed_entries` names, as text, or None.
pub fn allowed_sids(path: &std::path::Path) -> Option<Vec<String>> {
    allowed_entries(path).map(|entries| entries.into_iter().map(|(sid, _)| sid).collect())
}

/// Whether an account Windows names (`name`, `domain`, SID_NAME_USE `kind`) is Codex's sandbox group on this
/// computer: a local group (an alias) of this computer - its domain is the computer's name - called
/// CodexSandboxUsers, in any case. Pure.
pub fn is_sandbox_group(name: &str, domain: &str, kind: i32, computer: &str) -> bool {
    name.to_lowercase() == CODEX_SANDBOX_GROUP
        && kind == SID_TYPE_ALIAS
        && !computer.is_empty()
        && domain.to_lowercase() == computer.to_lowercase()
}

/// (name, domain, kind) Windows gives for an identifier on this machine, or None (`_account`; public for the
/// platform probe's diff of it, seat covinst).
pub fn account(sid_text: &str) -> Option<Account> {
    let text = crate::paths::wide(sid_text);
    let mut sid = PSID::default();
    let mut name = vec![0u16; 256];
    let mut domain = vec![0u16; 256];
    let (mut name_size, mut domain_size) = (256u32, 256u32);
    let mut kind = SID_NAME_USE::default();
    // SAFETY: `text` is NUL-terminated; the SID the call allocates is owned (freed when the block ends); the name
    // buffers are this frame's, sized as passed.
    let looked = unsafe {
        ConvertStringSidToSidW(PCWSTR(text.as_ptr()), &mut sid).ok()?;
        let _sid = Local::new(sid.0);
        LookupAccountSidW(
            PCWSTR::null(),
            sid,
            Some(PWSTR(name.as_mut_ptr())),
            &mut name_size,
            Some(PWSTR(domain.as_mut_ptr())),
            &mut domain_size,
            &mut kind,
        )
    };
    looked.ok()?;
    Some((from_wide(&name), from_wide(&domain), kind.0))
}

/// This computer's NetBIOS name, which LookupAccountSidW gives as a local account's domain.
fn computer() -> Option<String> {
    let mut buffer = vec![0u16; 256];
    let mut size = 256u32;
    // SAFETY: a buffer of our own.
    unsafe { GetComputerNameW(Some(PWSTR(buffer.as_mut_ptr())), &mut size) }.ok()?;
    Some(from_wide(&buffer))
}

/// The identifiers among `entries` that name Codex's sandbox group on this computer. Only a machine's own
/// identifiers (S-1-5-21-...) are looked up; `lookup` and `computer_name` stand in for Windows' answers.
pub fn sandbox_sids_with(
    entries: &[Entry],
    lookup: &dyn Fn(&str) -> Option<Account>,
    computer_name: Option<&str>,
) -> std::collections::BTreeSet<String> {
    let computer_name = computer_name
        .map(str::to_string)
        .or_else(computer)
        .unwrap_or_default();
    let mut found = std::collections::BTreeSet::new();
    let unique: std::collections::BTreeSet<&str> =
        entries.iter().map(|(sid, _)| sid.as_str()).collect();
    for sid in unique {
        if !sid.starts_with("S-1-5-21-") {
            continue;
        }
        if let Some((name, domain, kind)) = lookup(sid)
            && is_sandbox_group(&name, &domain, kind, &computer_name)
        {
            found.insert(sid.to_string());
        }
    }
    found
}

/// `sandbox_sids` over Windows' own answers.
pub fn sandbox_sids(entries: &[Entry]) -> std::collections::BTreeSet<String> {
    sandbox_sids_with(entries, &account, None)
}

/// OWNER_ONLY, CODEX_SANDBOX, SHARED or UNKNOWN for what an access list lets in and this account's identifier.
/// Pure: the rule, apart from the asking.
pub fn verdict(
    allowed: Option<&[Entry]>,
    own: Option<&str>,
    sandbox: &std::collections::BTreeSet<String>,
) -> StateAccess {
    let (Some(allowed), Some(own)) = (allowed, own.filter(|own| !own.is_empty())) else {
        return StateAccess::Unknown;
    };
    let others: Vec<&Entry> = allowed
        .iter()
        .filter(|(sid, _)| {
            sid != own && !EXPECTED.contains(&sid.as_str()) && !sid.starts_with(SANDBOX)
        })
        .collect();
    if others.is_empty() {
        return StateAccess::OwnerOnly;
    }
    if others
        .iter()
        .all(|(sid, mask)| sandbox.contains(sid) && mask & !READ_ONLY == 0)
    {
        return StateAccess::CodexSandbox;
    }
    StateAccess::Shared
}

/// Who may open the folder at `path`: OWNER_ONLY, CODEX_SANDBOX, SHARED or UNKNOWN. Never fails.
pub fn state_access(path: &std::path::Path) -> StateAccess {
    let entries = allowed_entries(path);
    let sandbox = entries.as_deref().map(sandbox_sids).unwrap_or_default();
    verdict(entries.as_deref(), user_sid().as_deref(), &sandbox)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An access list of `count` entries, each Everyone's right to read: as Windows lays one out in memory.
    fn list(count: u32) -> Vec<u32> {
        let mut words = vec![2, 0];
        for _ in 0..count {
            words.extend([20 << 16, 0x0012_0089, 0x0101, 0x0100_0000, 0]);
        }
        let size = words.len() as u32 * 4;
        words[0] |= size << 16;
        words[1] = count;
        words
    }

    #[test]
    fn a_list_too_long_to_read_whole_is_unknown() {
        let read = |count| {
            let words = list(count);
            entries_of(words.as_ptr() as *const ACL).map(|entries| entries.len())
        };
        assert_eq!(read(3), Some(3));
        assert_eq!(read(1024), Some(1024));
        assert_eq!(read(1025), None);
    }
}
