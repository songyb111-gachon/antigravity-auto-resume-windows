//! The kernel objects this product opens, and what Windows has wrapped it in.
//!
//! `process_context` is the one that matters: a watcher started from inside a job object that kills on close dies
//! when whatever opened it closes, which is how Codex ends the MCP servers its plugins start. The rest are the
//! handles and the integrity check every named object here is opened through.

use std::collections::HashMap;

use windows::Win32::Foundation::{HANDLE, WAIT_TIMEOUT, WIN32_ERROR};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    ACL, GetAce, GetSidSubAuthority, GetSidSubAuthorityCount, LABEL_SECURITY_INFORMATION,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
};
use windows::Win32::Storage::Packaging::Appx::{
    GetCurrentPackageFamilyName, GetCurrentPackageFullName, GetPackageFamilyName,
    GetPackagePathByFullName, GetPackagesByPackageFamily, GetStagedPackageOrigin, PackageOrigin,
    PackageOrigin_Store,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    IsProcessInJob, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    QueryInformationJobObject,
};
use windows::Win32::System::Threading::{PROCESS_NAME_WIN32, QueryFullProcessImageNameW};
use windows::core::{PCWSTR, PWSTR};

use car_machine::domain::errors::AdapterError;

use crate::account;
use crate::win::{self, Handle};

pub use crate::spawn::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW as NO_WINDOW};

// The job-object limit bits `process_context` reports, and the error that says "no package".
pub const JOB_BREAKAWAY_OK: u32 = 0x0800;
pub const JOB_SILENT_BREAKAWAY_OK: u32 = 0x1000;
pub const JOB_KILL_ON_CLOSE: u32 = 0x2000;
pub const APPMODEL_ERROR_NO_PACKAGE: u32 = 15700;

pub const HOST_MAX_STEPS: usize = 32;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
/// 100-ns intervals between 1601-01-01 (FILETIME) and 1970-01-01 (the epoch).
const EPOCH_AS_FILETIME: i64 = 116_444_736_000_000_000;
pub const ERROR_ALREADY_EXISTS: u32 = 183;
pub const SECURITY_MANDATORY_MEDIUM_RID: u32 = 0x2000;
const SYSTEM_MANDATORY_LABEL_ACE_TYPE: u8 = 0x11;
/// Owners an existing object may have and still be this account's own: the computer's administrators and Windows.
pub const TRUSTED_OWNERS: [&str; 2] = ["S-1-5-32-544", "S-1-5-18"];

/// An identity of a live process: its id, its image (lower case) and when it was created (a FILETIME).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub path: String,
    pub created: u64,
}

/// `process_identity`: the process must be alive (not signalled).
pub fn process_identity(pid: u32) -> Result<ProcessIdentity, AdapterError> {
    // The Rust lane's process guard (`realworld::NO_REAL_PROCESSES`): the stand-in list alone, this PC's never read.
    if let Some(list) = crate::realworld::stand_in_processes() {
        return list
            .into_iter()
            .find(|each| each.pid == pid)
            .and_then(|each| {
                Some(ProcessIdentity {
                    pid,
                    path: each.path?.to_lowercase(),
                    created: each.created?,
                })
            })
            .ok_or(AdapterError("process_identity_unavailable"));
    }
    let handle =
        win::open_process(0x101000, pid).ok_or(AdapterError("process_identity_unavailable"))?;
    if win::wait(handle.raw(), 0) != WAIT_TIMEOUT {
        return Err(AdapterError("process_exited"));
    }
    let path = image_of(handle.raw(), 32768).ok_or(AdapterError("process_path_unavailable"))?;
    let created =
        win::process_created(handle.raw()).ok_or(AdapterError("process_time_unavailable"))?;
    Ok(ProcessIdentity {
        pid,
        path: path.to_lowercase(),
        created,
    })
}

pub(crate) fn image_of(handle: HANDLE, length: usize) -> Option<String> {
    let mut buffer = vec![0u16; length];
    let mut size = buffer.len() as u32;
    // SAFETY: the buffer is ours and as long as `size` says.
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
    }
    .ok()?;
    let text = String::from_utf16_lossy(&buffer[..size as usize]);
    (!text.is_empty()).then_some(text)
}

/// What Windows has wrapped this process in: a job object and its limits, and a package. Each field is None where
/// Windows would not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessContext {
    pub in_job: Option<bool>,
    pub kill_on_close: Option<bool>,
    pub breakaway_ok: Option<bool>,
    pub silent_breakaway_ok: Option<bool>,
    pub packaged: Option<bool>,
}

/// `process_context`: content-free by construction (booleans). Only the immediate job is read.
pub fn process_context() -> ProcessContext {
    let mut facts = ProcessContext::default();
    let mut inside = windows::core::BOOL(0);
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    let mut length = 0u32;
    // In order: is this process in a job; inside one, the job's limits (9 is JobObjectExtendedLimitInformation; a NULL
    // job is the caller's own); and the package's name length only.
    // SAFETY: the pseudo handle of this process; a BOOL, the limits structure (as large as the size passed) and a
    // length of this frame.
    let (in_job, asked, answer) = unsafe {
        let in_job = IsProcessInJob(win::CURRENT_PROCESS, None, &mut inside).is_ok();
        let asked = in_job
            && inside.as_bool()
            && QueryInformationJobObject(
                None,
                JobObjectExtendedLimitInformation,
                &mut limits as *mut _ as *mut _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                None,
            )
            .is_ok();
        (in_job, asked, GetCurrentPackageFullName(&mut length, None))
    };
    if in_job {
        facts.in_job = Some(inside.as_bool());
    }
    match facts.in_job {
        Some(false) => {
            facts.kill_on_close = Some(false);
            facts.breakaway_ok = Some(false);
            facts.silent_breakaway_ok = Some(false);
        }
        Some(true) if asked => {
            let flags = limits.BasicLimitInformation.LimitFlags.0;
            facts.kill_on_close = Some(flags & JOB_KILL_ON_CLOSE != 0);
            facts.breakaway_ok = Some(flags & JOB_BREAKAWAY_OK != 0);
            facts.silent_breakaway_ok = Some(flags & JOB_SILENT_BREAKAWAY_OK != 0);
        }
        _ => {}
    }
    facts.packaged = Some(answer.0 != APPMODEL_ERROR_NO_PACKAGE);
    facts
}

// ------------------------------------------------------------------------------ inside another app (v0.6.17)

/// `(parent id, creation FILETIME - 0 where it could not be opened - and package family name or None)`.
pub type HostRow = (u32, u64, Option<String>);

/// The package family name of `start`, or of its nearest live ancestor that has one, or None
/// (`src/gui/HostApp.cs` `Decide`, line for line). Pure.
pub fn decide_host(start: u32, table: &HashMap<u32, HostRow>) -> Option<String> {
    nearest(start, |pid| table.get(&pid))
}
fn nearest<'a>(start: u32, mut lookup: impl FnMut(u32) -> Option<&'a HostRow>) -> Option<String> {
    let mut row = lookup(start)?;
    if row.2.is_some() {
        return row.2.clone();
    }
    let mut seen = vec![start];
    for _ in 0..HOST_MAX_STEPS {
        let parent = lookup(row.0)?;
        if parent.1 == 0 || seen.contains(&row.0) || parent.1 > row.1 {
            return None;
        }
        seen.push(row.0);
        if parent.2.is_some() {
            return parent.2.clone();
        }
        row = parent;
    }
    None
}

/// The app's name for a person: the family name without its publisher id ("OpenAI.Codex").
pub fn app_name(family: Option<&str>) -> String {
    let Some(family) = family.filter(|f| !f.is_empty()) else {
        return String::new();
    };
    match family.rfind('_') {
        Some(cut) if cut > 0 => family[..cut].to_string(),
        _ => family.to_string(),
    }
}

/// `ERROR_INSUFFICIENT_BUFFER`: what the package calls answer when asked for the size first.
pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

/// A wide string up to its first NUL (`ctypes`' `.value` of a buffer or an `LPWSTR`).
fn wide_value(buffer: &[u16]) -> String {
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// `package_roots(family)` (v0.6.26 final, live acceptance R2b): the folder of every package of the family `family`
/// installed for this account, as Windows' package manager names it (GetPackagesByPackageFamily, then
/// GetPackagePathByFullName for each full name), whether or not any process of the package runs. Nothing is opened,
/// read or started - the two calls ask the account's package repository - and nothing is answered where the family
/// has no package, or the list changed between the calls. Never an error on Windows (the reference raises
/// AdapterError only off Windows; a Windows without the two calls, before 8, is not one this product runs on).
pub fn package_roots(family: &str) -> Vec<String> {
    family_packages(family, false)
        .unwrap_or_default()
        .into_iter()
        .map(|each| each.root)
        .collect()
}

/// `GetStagedPackageOrigin`'s answer for a package the Store installed (`PackageOrigin_Store`): not a developer-mode
/// registration (`DeveloperSigned`/`DeveloperUnsigned`), not a sideloaded one (`LineOfBusiness`), not unsigned.
pub const ORIGIN_STORE: i32 = PackageOrigin_Store.0;

/// Seat nufix (REVIEW-nu NUR-N1): one package of a family as Windows' package manager knows it - its full name
/// (`Name_Version_Arch_ResourceId_PublisherId`), its folder, and how it came to be installed (`GetStagedPackageOrigin`;
/// -1 where Windows did not say).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageRecord {
    pub full_name: String,
    pub root: String,
    pub origin: i32,
}

impl PackageRecord {
    /// The package identity's name: the full name up to its first `_`.
    pub fn name(&self) -> &str {
        self.full_name.split('_').next().unwrap_or("")
    }

    /// Installed from the Store: `PackageOrigin_Store` - the installer's `SignatureKind -eq 'Store' -and -not
    /// IsDevelopmentMode` (src/setup/rust/install.ps1).
    pub fn from_store(&self) -> bool {
        self.origin == ORIGIN_STORE
    }
}

/// Seat nufix (NUR-N1): [`package_roots`] with each package's full name and origin - the same two calls, and
/// `GetStagedPackageOrigin` for each full name. Nothing is opened, read or started. None where Windows could not say.
pub fn package_records(family: &str) -> Option<Vec<PackageRecord>> {
    family_packages(family, true)
}

fn family_packages(family: &str, origins: bool) -> Option<Vec<PackageRecord>> {
    let name: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
    let (mut count, mut length) = (0u32, 0u32);
    let mut found = Vec::new();
    // SAFETY: the size query passes no buffers and two counts of this frame; then `names` holds `count` pointers and
    // `buffer` `length` units, the sizes the first call asked for (the call writes no more than the counts it is given
    // and answers ERROR_INSUFFICIENT_BUFFER where they grew); each `names` entry points into `buffer`, a NUL-terminated
    // full name the second call wrote, alive for the whole block; each `path` holds the `size` units its size query
    // asked for.
    unsafe {
        let first =
            GetPackagesByPackageFamily(pcwstr(&name), &raw mut count, None, &raw mut length, None);
        if first.0 != ERROR_INSUFFICIENT_BUFFER || count == 0 || length == 0 {
            return (first.0 == 0).then_some(found);
        }
        let mut names: Vec<PWSTR> = vec![PWSTR::null(); count as usize];
        let mut buffer: Vec<u16> = vec![0; length as usize];
        let second = GetPackagesByPackageFamily(
            pcwstr(&name),
            &raw mut count,
            Some(names.as_mut_ptr()),
            &raw mut length,
            Some(PWSTR(buffer.as_mut_ptr())),
        );
        if second.0 != 0 {
            return None;
        }
        for each in names.iter().take(count as usize) {
            if each.is_null() {
                continue;
            }
            let mut size: u32 = 0;
            let asked = GetPackagePathByFullName(PCWSTR(each.0), &raw mut size, None);
            if asked.0 != ERROR_INSUFFICIENT_BUFFER || size == 0 {
                continue;
            }
            let mut path: Vec<u16> = vec![0; size as usize];
            let answered = GetPackagePathByFullName(
                PCWSTR(each.0),
                &raw mut size,
                Some(PWSTR(path.as_mut_ptr())),
            );
            let value = wide_value(&path);
            if answered.0 == 0 && !value.is_empty() {
                let mut origin = PackageOrigin(-1);
                // `each` is the NUL-terminated full name above; `origin` is this frame's.
                if origins && GetStagedPackageOrigin(PCWSTR(each.0), &raw mut origin).0 != 0 {
                    origin = PackageOrigin(-1);
                }
                let full_name = PCWSTR(each.0).to_string().unwrap_or_default();
                found.push(PackageRecord {
                    full_name,
                    root: value,
                    origin: origin.0,
                });
            }
        }
    }
    // Packages it counted and not one folder it would name: nothing is known of where they are.
    (!found.is_empty()).then_some(found)
}

/// `[A-Za-z0-9.\-]{1,64}_[a-z0-9]{13}\Z`.
fn is_family(text: &str) -> bool {
    let Some(cut) = text.len().checked_sub(14) else {
        return false;
    };
    if !text.is_char_boundary(cut) {
        return false;
    }
    let (name, tail) = text.split_at(cut);
    let Some(id) = tail.strip_prefix('_') else {
        return false;
    };
    (1..=64).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && id.len() == 13
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// The possible results of walking a process ancestry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HostState {
    Inside,
    Outside,
    Unknown,
}

impl HostState {
    pub const ALL: [HostState; 3] = [HostState::Inside, HostState::Outside, HostState::Unknown];

    pub const fn as_str(self) -> &'static str {
        match self {
            HostState::Inside => "inside",
            HostState::Outside => "outside",
            HostState::Unknown => "unknown",
        }
    }

    pub fn parse(word: &str) -> Option<HostState> {
        HostState::ALL
            .into_iter()
            .find(|state| state.as_str() == word)
    }
}

/// Host identity and the result of the lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostVerdict {
    pub state: HostState,
    pub family: Option<String>,
    pub app: Option<String>,
}

impl HostVerdict {
    fn of(state: HostState, family: Option<String>, app: Option<String>) -> HostVerdict {
        HostVerdict { state, family, app }
    }
}

fn unknown_host() -> HostVerdict {
    HostVerdict::of(HostState::Unknown, None, None)
}

/// The verdict for the process `start` over `table`: INSIDE with the app's family name and name, OUTSIDE, or UNKNOWN
/// where `start` itself is not in the table or could not be opened - or, given `started_by` (the epoch second the
/// process says it started), was created after it. Pure.
pub fn host_verdict(
    start: u32,
    table: &HashMap<u32, HostRow>,
    started_by: Option<f64>,
) -> HostVerdict {
    let Some(row) = table.get(&start) else {
        return unknown_host();
    };
    if row.1 == 0 {
        return unknown_host();
    }
    if started_by
        .is_some_and(|started| (row.1 as i64 - EPOCH_AS_FILETIME) as f64 / 1e7 > started + 2.0)
    {
        return unknown_host();
    }
    let Some(family) = decide_host(start, table) else {
        return HostVerdict::of(HostState::Outside, None, None);
    };
    let family = is_family(&family).then_some(family);
    let app = app_name(family.as_deref());
    HostVerdict::of(HostState::Inside, family, (!app.is_empty()).then_some(app))
}

/// (process id, parent id, program file name) of every process, from one Toolhelp snapshot; empty where none can be
/// made.
pub(crate) fn toolhelp() -> Vec<(u32, u32, String)> {
    let mut found = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: the snapshot is owned (closed when the block ends); `entry` is this frame's with its size set.
    unsafe {
        let Some(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
            .ok()
            .and_then(Handle::new)
        else {
            return found;
        };
        let mut more = Process32FirstW(snapshot.raw(), &mut entry).is_ok();
        while more {
            found.push((
                entry.th32ProcessID,
                entry.th32ParentProcessID,
                crate::paths::from_wide(&entry.szExeFile),
            ));
            more = Process32NextW(snapshot.raw(), &mut entry).is_ok();
        }
    }
    found
}

fn open_limited(pid: u32) -> Option<Handle> {
    win::open_process(PROCESS_QUERY_LIMITED_INFORMATION, pid)
}

/// The full path of the program file process `pid` runs, or None where it cannot be opened for limited query.
pub fn process_image(pid: u32) -> Option<String> {
    if let Some(list) = crate::realworld::stand_in_processes() {
        return list.into_iter().find(|each| each.pid == pid)?.path;
    }
    image_of(open_limited(pid)?.raw(), 32768)
}

/// The program file of every process this account may look at, each a full path in lower case - or None where the
/// list cannot be made.
pub fn running_images() -> Option<Vec<String>> {
    if let Some(list) = crate::realworld::stand_in_processes() {
        return Some(
            list.into_iter()
                .filter_map(|each| each.path.map(|path| path.to_lowercase()))
                .collect(),
        );
    }
    let processes = toolhelp();
    if processes.is_empty() {
        return None;
    }
    let mut found = Vec::new();
    for (pid, _, _) in processes {
        if pid == 0 {
            continue;
        }
        let Some(handle) = open_limited(pid) else {
            continue;
        };
        if let Some(image) = image_of(handle.raw(), 32768) {
            found.push(image.to_lowercase());
        }
    }
    Some(found)
}

/// `{"pid", "parent", "path", "created", "family"}` of one process of `processes_named`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedProcess {
    pub pid: u32,
    pub parent: u32,
    pub path: Option<String>,
    pub created: Option<u64>,
    pub family: Option<String>,
}

/// (image path, creation FILETIME, package family name) of the process `handle` opens for limited query.
fn facts(handle: &Handle) -> (Option<String>, Option<u64>, Option<String>) {
    let path = image_of(handle.raw(), 32768);
    let created = win::process_created(handle.raw()).filter(|created| *created != 0);
    (path, created, package_family(handle.raw(), false))
}

/// The package family name of the process `handle` opens (of this process where `own`), or None.
fn package_family(handle: HANDLE, own: bool) -> Option<String> {
    let mut buffer = vec![0u16; 256];
    let mut length = 256u32;
    // SAFETY: the buffer and its length are this frame's.
    let answer = unsafe {
        if own {
            GetCurrentPackageFamilyName(&mut length, Some(PWSTR(buffer.as_mut_ptr())))
        } else {
            GetPackageFamilyName(handle, &mut length, Some(PWSTR(buffer.as_mut_ptr())))
        }
    };
    (answer == WIN32_ERROR(0))
        .then(|| crate::paths::from_wide(&buffer))
        .filter(|name| !name.is_empty())
}

/// Every process whose program file is called one of `names` (compared without case), plus every one of this account's
/// whose package family is one of `families`.
pub fn processes_named(
    names: &[&str],
    families: &[&str],
) -> Result<Vec<NamedProcess>, AdapterError> {
    let wanted: Vec<String> = names.iter().map(|name| name.to_lowercase()).collect();
    let kinds: Vec<String> = families
        .iter()
        .map(|family| family.to_lowercase())
        .collect();
    // The Rust lane's process guard (`realworld::NO_REAL_PROCESSES`): the stand-in list alone, by the same rule.
    if let Some(list) = crate::realworld::stand_in_processes() {
        return Ok(list
            .into_iter()
            .filter(|each| each.pid != 0)
            .filter_map(|each| {
                let (named, ours) = (wanted.contains(&each.name.to_lowercase()), each.ours);
                let each = NamedProcess {
                    pid: each.pid,
                    parent: each.parent,
                    path: each.path,
                    created: each.created,
                    family: each.family,
                };
                account::listed(each, named, &kinds, || ours)
            })
            .collect());
    }
    let entries = toolhelp();
    if entries.is_empty() {
        return Err(AdapterError("process_inventory_unavailable"));
    }
    let mut found = Vec::new();
    for (pid, parent, exe) in entries {
        let named = wanted.contains(&exe.to_lowercase());
        if pid == 0 || (!named && kinds.is_empty()) {
            continue;
        }
        let handle = open_limited(pid);
        let (path, created, family) = handle.as_ref().map(facts).unwrap_or_default();
        // The real-engine guard: where it is on, the Codex app's processes and engines are not listed (`realengine`).
        let hidden = (cfg!(test) || crate::realengine::switched())
            && (path
                .as_deref()
                .is_some_and(crate::realengine::is_real_engine)
                || family
                    .as_deref()
                    .is_some_and(crate::realengine::is_real_family));
        let each = NamedProcess {
            pid,
            parent,
            path,
            created,
            family,
        };
        // Asked of the few that are kept alone, not of every process of the PC.
        let ours = || handle.is_some_and(|handle| account::runs_as_us(handle.raw()));
        found.extend(account::listed(each, named, &kinds, ours).filter(|_| !hidden));
    }
    Ok(found)
}

/// (creation FILETIME, package family name or None) of one process: (0, None) where it cannot be opened.
fn opened(pid: u32, own: bool) -> (u64, Option<String>) {
    let Some(handle) = open_limited(pid) else {
        return (0, None);
    };
    let created = win::process_created(handle.raw()).unwrap_or(0);
    (created, package_family(handle.raw(), own))
}

/// `start` and its ancestors as the walk sees them, as `HostApp.LiveTable` gathers them.
pub fn host_table(start: u32) -> HashMap<u32, HostRow> {
    let parents: HashMap<u32, u32> = toolhelp()
        .into_iter()
        .map(|(pid, parent, _)| (pid, parent))
        .collect();
    let own = std::process::id();
    let mut table = HashMap::new();
    let mut pid = start;
    for _step in 0..HOST_MAX_STEPS + 2 {
        if table.contains_key(&pid) || !parents.contains_key(&pid) {
            break;
        }
        let (created, family) = opened(pid, pid == own);
        table.insert(pid, (parents[&pid], created, family));
        if created == 0 {
            break;
        }
        pid = parents[&pid];
    }
    table
}

/// Whether the process `pid` - this one when None - runs inside another app's private view, and which. Never
/// fails: UNKNOWN where Windows would not say.
pub fn host_app(pid: Option<u32>, started_by: Option<f64>) -> HostVerdict {
    let start = pid.unwrap_or_else(std::process::id);
    host_verdict(start, &host_table(start), started_by)
}

// ----------------------------------------------------------------------------------------------- integrity

/// The mandatory integrity level of a kernel object, as the label SID's last RID. An object with no explicit label is
/// Medium.
pub fn integrity_rid(handle: HANDLE) -> Result<u32, AdapterError> {
    let mut sacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: out pointers of this frame; the descriptor GetSecurityInfo allocates is owned (freed when the block
    // ends) and holds the ACL, so every ACE read below is inside it: an index below the ACL's own count, an ACE header
    // first in every ACE, and a mandatory-label ACE's SID after its header (4 bytes) and mask (4 bytes).
    unsafe {
        let status = GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            LABEL_SECURITY_INFORMATION,
            None,
            None,
            None,
            Some(&mut sacl),
            Some(&mut descriptor),
        );
        if status.0 != 0 {
            return Err(AdapterError("object_label_unreadable"));
        }
        let _descriptor = win::Local::new(descriptor.0);
        let mut rid = SECURITY_MANDATORY_MEDIUM_RID;
        if !sacl.is_null() {
            for index in 0..(*sacl).AceCount {
                let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
                if GetAce(sacl, u32::from(index), &mut ace).is_err() || ace.is_null() {
                    continue;
                }
                if *(ace as *const u8) != SYSTEM_MANDATORY_LABEL_ACE_TYPE {
                    continue;
                }
                let sid = PSID((ace as *mut u8).add(8) as *mut _);
                let last = *GetSidSubAuthorityCount(sid) as u32 - 1;
                rid = *GetSidSubAuthority(sid, last);
                break;
            }
        }
        Ok(rid)
    }
}

pub(crate) fn sid_text(sid: PSID) -> Option<String> {
    let mut text = PWSTR::null();
    // SAFETY: a valid SID; the string the call allocates is owned (freed when the block ends) and NUL-terminated.
    unsafe {
        ConvertSidToStringSidW(sid, &mut text).ok()?;
        let _text = win::Local::new(text.0.cast());
        text.to_string().ok()
    }
}

/// The owner of a kernel object, as SID text; None where Windows would not say.
pub fn owner_sid(handle: HANDLE) -> Option<String> {
    let mut owner = PSID::default();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: out pointers of this frame; the descriptor is owned (freed when the block ends) and holds the owner SID,
    // read before it goes.
    unsafe {
        let status = GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut descriptor),
        );
        if status.0 != 0 {
            return None;
        }
        let _descriptor = win::Local::new(descriptor.0);
        if owner.0.is_null() {
            None
        } else {
            sid_text(owner)
        }
    }
}

/// This account's SID text, from this process's own token (TokenUser); None where it is unreadable.
pub fn user_sid() -> Option<String> {
    // TokenUser (1): TOKEN_USER, whose first field is the address of the SID that follows it in the same buffer.
    let user = win::token_information(win::CURRENT_PROCESS_TOKEN, 1, 1..=4096)?;
    sid_text(win::sid_at(&user))
}

/// Whether a named object whose owner is `owner` was made by this account `user` (or by someone with more rights).
/// An owner or user that could not be read is not trusted. Pure.
pub fn trusted_owner(owner: Option<&str>, user: Option<&str>) -> bool {
    match (owner, user) {
        (Some(owner), Some(user)) if !owner.is_empty() && !user.is_empty() => {
            owner == user || TRUSTED_OWNERS.contains(&owner)
        }
        _ => false,
    }
}

/// What [`refuse_if_squatted`] refused, and the handle where it is still open.
#[derive(Debug)]
pub struct Squatted {
    pub error: AdapterError,
    /// The object's handle where its label could not be read (`object_label_unreadable`): still open, as the
    /// reference leaves it, for the caller to close or keep. None when it was squatted: then it is closed.
    pub open: Option<Handle>,
}

/// Refuse a named object that a lower-integrity process created before we did (or that another account made): the
/// only opening is getting there first, and it is detectable - the object then carries the creator's label or owner.
/// The handle is closed when it is refused, and given back when it is not; where its label cannot be read the
/// handle comes back with the error, still open (`_refuse_if_squatted` raises before its `CloseHandle`).
pub fn refuse_if_squatted(handle: Handle, existed: bool) -> Result<Handle, Squatted> {
    if existed {
        let rid = match integrity_rid(handle.raw()) {
            Ok(rid) => rid,
            Err(error) => {
                return Err(Squatted {
                    error,
                    open: Some(handle),
                });
            }
        };
        if rid < SECURITY_MANDATORY_MEDIUM_RID
            || !trusted_owner(owner_sid(handle.raw()).as_deref(), user_sid().as_deref())
        {
            drop(handle);
            return Err(Squatted {
                error: AdapterError("named_object_squatted"),
                open: None,
            });
        }
    }
    Ok(handle)
}

/// A static check for a name given as `PCWSTR`, kept so callers need not build one themselves.
pub fn pcwstr(buffer: &[u16]) -> PCWSTR {
    PCWSTR(buffer.as_ptr())
}

#[cfg(test)]
#[path = "host_order.rs"]
mod host_order;
#[cfg(test)]
mod nufix_package_record_tests {
    use super::*;

    /// Seat nufix (REVIEW-nu NUR-N1): a package record's identity name and origin, over synthetic records only (no
    /// package of this PC is asked).
    #[test]
    fn a_record_names_its_identity_and_says_whether_the_store_installed_it() {
        let record = |full_name: &str, origin: i32| PackageRecord {
            full_name: full_name.to_owned(),
            root: "X:\\WindowsApps\\folder".to_owned(),
            origin,
        };
        let app = record("OpenAI.Codex_26.1200.1.0_x64__2p2nqsd0c76g0", ORIGIN_STORE);
        assert_eq!(app.name(), "OpenAI.Codex");
        assert!(app.from_store());
        assert_eq!(ORIGIN_STORE, 3);
        // Developer mode (signed or unsigned), sideloaded, unsigned, inbox, unknown, or Windows not saying: never.
        for origin in [-1, 0, 1, 2, 4, 5, 6, 7] {
            assert!(
                !record("OpenAI.Codex_1_x64__2p2nqsd0c76g0", origin).from_store(),
                "{origin}"
            );
        }
        assert_eq!(record("", ORIGIN_STORE).name(), "");
        assert_eq!(record("NoUnderscore", ORIGIN_STORE).name(), "NoUnderscore");
        assert_eq!(
            record("Other.App_1_x64__x", ORIGIN_STORE).name(),
            "Other.App"
        );
    }
}
