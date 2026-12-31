//! A lock proves the conversation and home, never the client. A terminal
//! engine can connect to tools hosted by the desktop. Require the app main
//! to be the client of a listening writer on the same loopback connection.
//! A package alias also carries the family and can own the databases alone
//! during a restart. For that proof require a verified app ancestor, which a
//! renamed writer still has. A missing parent could be an exited shell, and
//! Windows refuses an ordinary process the path of its service manager, so
//! no other origin can be verified.
//! Reject IDE builds even if renamed. Both endpoints must pass
//! the pipe server's account, session and integrity checks. Recheck the lock
//! and both lifetimes after collecting evidence. No hint authorizes a send:
//! the backend still probes that file and repeats pairing at the launch guard.
use super::*;

fn pid(row: &Value) -> Option<u32> {
    let Value::Int(n) = field(row, "pid") else {
        return None;
    };
    u32::try_from(n.as_i64()?).ok().filter(|n| *n != 0)
}

fn packaged(row: &Value) -> bool {
    let Value::Str(name) = field(row, "family") else {
        return false;
    };
    name.as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case(&codex_app_family()))
}

fn database_proof(system: &dyn System, lock: &str, user: &Value) -> bool {
    let Some(home) = std::path::Path::new(lock)
        .parent()
        .and_then(|dir| dir.parent())
        .and_then(|dir| dir.to_str())
    else {
        return false;
    };
    database_holders(system, Some(home))
        .is_ok_and(|holders| matches!(holders.as_slice(),[only] if pyval::eq(only,user)))
}

/// The user is the raw unique Restart Manager result, before any intersection
/// with the named inventory. Absence from that inventory is allowed.
pub(super) fn writer(
    system: &dyn System,
    rows: &[Value],
    app: &Value,
    user: &Value,
    locks: &[String],
) -> Option<String> {
    let main = pid(app)?;
    let id = pid(user)?;
    if main == id
        || i64::from(id) == system.own_pid()
        || own_holder(user).ok()?
        || !system.trusted_process(id)
        || !system.trusted_process(main)
    {
        return None;
    }
    let current = || live_main(system, rows, || Ok(vec![user.clone()])).ok();
    if !same_process(app, &current()?) {
        return None;
    }
    let process = field(user, "pid");
    let live = system.process_identity(process).ok()?;
    if pid(&live) != Some(id) || !pyval::eq(field(&live, "created"), field(user, "created")) {
        return None;
    }
    let path = path_text(&live)?;
    let mut listed = rows.iter().filter(|each| pid(each) == Some(id));
    let row = listed.next();
    if let Some(row) = row
        && (listed.next().is_some()
            || !pyval::eq(field(row, "created"), field(user, "created"))
            || lower(&path_text(row)?) != lower(&path)
            || pyval::eq(field(row, "parent"), &Value::from(system.own_pid())))
    {
        return None;
    }
    let conventional = std::path::Path::new(&path).with_file_name("codex.exe");
    let conventional = conventional.to_str()?;
    if extension_engine(system, conventional)
        || agent_host_version(system, conventional).is_some()
        || manifest::named_main(system, &path)
        || !system.private_image(&path)
        || !official_engine(system, &path).0
    {
        return None;
    }
    let package_origin = row.is_some_and(|row| {
        packaged(row) && under_app(system, rows, row, field(app, "pid")).unwrap_or(false)
    });
    if !(package_origin && database_proof(system, locks.first()?, user)
        || system.connected(main, id))
    {
        return None;
    }
    let users = system.resource_users(locks).ok()?;
    if !matches!(users.as_slice(),[still] if pyval::eq(still,user))
        || !same_process(&live, &system.process_identity(process).ok()?)
        || !same_process(app, &current()?)
    {
        return None;
    }
    Some(path)
}

/// Only discovery needs to find a first image without a thread ID. Ask about
/// one bounded batch of canonical lock names, never their contents. Multiple
/// writers cannot select a build. Every actual recovery proves its own lock.
pub(crate) fn discover(
    system: &dyn System,
    rows: &[Value],
    home: &str,
    thread: Option<&str>,
) -> Option<String> {
    let remembered = |thread: &str| {
        // The previous writer is a hint only. Reprove this exact lock, its
        // live main and writer without enumerating unrelated conversations.
        crate::transport::canonical_uuid(thread).ok()?;
        let path = std::path::Path::new(home)
            .join("thread-writer-locks")
            .join(format!("{thread}.lock"));
        if !path.symlink_metadata().ok()?.is_file() {
            return None;
        }
        let lock = path.to_str()?.to_owned();
        let main = live_main(system, rows, || {
            system.resource_users(std::slice::from_ref(&lock))
        })
        .ok()?;
        super::conversation_writer(system, rows, &main, &lock)
            .ok()?
            .0
    };
    if let Some(image) = thread.and_then(remembered) {
        return Some(image);
    }
    let mains = app_mains(system, rows).ok()?;
    let app = match mains.len() {
        0 => return None,
        1 => Some(live_main(system, rows, || Ok(Vec::new())).ok()?),
        _ => None,
    };
    let folder = std::path::Path::new(home).join("thread-writer-locks");
    let mut locks = Vec::new();
    for (index, entry) in std::fs::read_dir(&folder).ok()?.enumerate() {
        if index == 256 {
            return None;
        }
        let entry = entry.ok()?;
        let name = entry.file_name();
        if let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".lock"))
            && crate::transport::canonical_uuid(id).is_ok()
            && entry.file_type().ok()?.is_file()
        {
            locks.push(entry.path().to_str()?.to_owned());
        }
    }
    if locks.is_empty() {
        return None;
    }
    let users = system.resource_users(&locks).ok()?;
    let [user] = users.as_slice() else {
        return None;
    };
    // No unscoped pairing was possible with several roots. Only one
    // verified writer across the whole batch can suggest a build here.
    let Some(app) = app else {
        let main = live_main(system, rows, || Ok(users.clone())).ok()?;
        return desktop::checked_writer(system, rows, &main, &locks, users)
            .ok()?
            .0;
    };
    // Ordinary discovery has already judged the desktop engines. A failed
    // child must not get a second probe as an outside candidate.
    if let Some(row) = rows.iter().find(|row| pid(row) == pid(user))
        && engine_row(system, row)
        && under_app(system, rows, row, field(&app, "pid")).ok()?
    {
        return None;
    }
    writer(system, rows, &app, user, &locks)
}
