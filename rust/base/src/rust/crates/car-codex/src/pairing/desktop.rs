//! The desktop may run app-server and exec-server from the same file or from different builds.
//! A database holder can name a server but cannot identify a conversation's writer.
//! Keep the live main even when several engines could serve the home.

use std::cmp::Ordering;

use super::{
    Born, Error, Map, Result, Str, System, Value, app_main, born, database_holders, engine_row,
    field, held, index, lower, path_text, pyval, under_app,
};

/// A helper in the main's own image may itself be launched by an engine. Exclude
/// it only on a continuous, time-ordered chain to another candidate main.
pub(super) fn roots<'a>(
    system: &dyn System,
    rows: &[Value],
    mains: Vec<&'a Value>,
) -> Result<Vec<&'a Value>> {
    if mains.len() < 2 {
        return Ok(mains);
    }
    let mut roots = Vec::new();
    'candidate: for &row in &mains {
        for &other in &mains {
            if !std::ptr::eq(row, other)
                && !pyval::eq(field(row, "pid"), field(other, "pid"))
                && rows
                    .iter()
                    .filter(|r| pyval::eq(field(r, "pid"), field(other, "pid")))
                    .count()
                    == 1
                && under_app(system, rows, row, index(other, "pid")?)?
            {
                continue 'candidate;
            }
        }
        roots.push(row);
    }
    Ok(roots)
}

fn descendants<'a>(system: &dyn System, rows: &'a [Value], main: &Value) -> Result<Vec<&'a Value>> {
    let pid = index(main, "pid")?;
    let mut engines = Vec::new();
    for row in rows {
        if engine_row(system, row) && under_app(system, rows, row, pid)? {
            engines.push(row);
        }
    }
    Ok(engines)
}

fn checked_identity(system: &dyn System, row: &Value) -> Result<Value> {
    let pid = index(row, "pid")?;
    let live = system.process_identity(pid)?;
    let same_path = match index(&live, "path")? {
        Value::Str(text) => text
            .code_points()
            .eq(lower(&path_text(row).unwrap_or_default())),
        _ => false,
    };
    if !same_path || !pyval::eq(pid, index(&live, "pid")?) {
        return Err(Error::Adapter("process_identity_changed"));
    }
    Ok(live)
}

fn checked_pair(
    system: &dyn System,
    main: &Value,
    engine: &Value,
    holder: Option<&Value>,
) -> Result<Value> {
    let app = checked_identity(system, main)?;
    let server = checked_identity(system, engine)?;
    let server_created = index(&server, "created")?;
    if let Some(holder) = holder
        && !pyval::eq(field(holder, "created"), server_created)
    {
        return Err(Error::Adapter("process_identity_changed"));
    }
    if pyval::order(server_created, index(&app, "created")?).map_err(Error::Python)?
        == Some(Ordering::Less)
    {
        return Err(Error::Adapter("process_parent_identity_invalid"));
    }
    let Ok(mut paired) = app.into_object() else {
        return Err(Error::Adapter("process_identity_changed"));
    };
    paired.insert(Str::from("server"), server);
    Ok(Value::Object(paired))
}

/// The lineage query accepts a caller-supplied root PID even outside the inventory. Before
/// using a live pair, both endpoints must instead have a unique row and the same start time.
/// A PID can be reused even for the same executable during the inventory's three seconds.
fn confirm_snapshot(rows: &[Value], pair: &Value) -> Result<()> {
    confirm_row(rows, pair)?;
    match index(pair, "server")? {
        Value::Null => Ok(()),
        server => confirm_row(rows, server),
    }
}

fn confirm_row(rows: &[Value], live: &Value) -> Result<()> {
    let pid = index(live, "pid")?;
    let mut matches = rows.iter().filter(|row| pyval::eq(field(row, "pid"), pid));
    let (Some(row), None) = (matches.next(), matches.next()) else {
        return Err(Error::Adapter("desktop_server_missing_or_ambiguous"));
    };
    match born(row) {
        Born::At(at) if pyval::eq(at, index(live, "created")?) => {}
        Born::Untimed => {} // Older inventory rows with no creation-time field.
        _ => return Err(Error::Adapter("process_identity_changed")),
    }
    Ok(())
}

/// Server names are diagnostic. Recovery compares just the same live main across looks.
pub(crate) fn same_process(a: &Value, b: &Value) -> bool {
    ["pid", "created", "path"]
        .iter()
        .all(|key| pyval::eq(field(a, key), field(b, key)))
}

/// A home or a database does not choose between two roots. Only the raw
/// exclusive lock owner can do so, along a unique, time-ordered lineage.
fn writer_main<'a>(
    system: &dyn System,
    rows: &'a [Value],
    mains: &[&'a Value],
    users: &[Value],
) -> Result<&'a Value> {
    let ambiguous = || Error::Adapter("desktop_main_missing_or_ambiguous");
    let [user] = users else {
        return Err(ambiguous());
    };
    confirm_row(rows, user)?;
    let row = rows
        .iter()
        .find(|row| pyval::eq(field(row, "pid"), field(user, "pid")))
        .ok_or_else(ambiguous)?;
    if !matches!(born(row), Born::At(_)) {
        return Err(ambiguous());
    }
    let mut found = None;
    for &main in mains {
        if under_app(system, rows, row, index(main, "pid")?)? {
            if found.is_some() || !matches!(born(main), Born::At(_)) {
                return Err(ambiguous());
            }
            found = Some(main);
        }
    }
    found.ok_or_else(ambiguous)
}

pub(crate) fn live_main(
    system: &dyn System,
    rows: &[Value],
    users: impl FnOnce() -> Result<Vec<Value>>,
) -> Result<Value> {
    let mains = super::app_mains(system, rows)?;
    let main = match mains.as_slice() {
        [] => return Err(Error::Adapter("desktop_main_missing_or_ambiguous")),
        [main] => *main,
        _ => writer_main(system, rows, &mains, &users()?)?,
    };
    let live = checked_identity(system, main)?;
    confirm_row(rows, &live)?;
    Ok(live)
}

/// Ask Windows for the whole lock owner set before looking at any engine name.
/// Compare its start time to the inventory and live process. A writer outside
/// the tree must supply separate evidence and survive a second lock read.
pub fn conversation_writer(
    system: &dyn System,
    rows: &[Value],
    app: &Value,
    lock: &str,
) -> Result<(Option<String>, Vec<Value>)> {
    let locks = [lock.to_owned()];
    let mut owners = None;
    let live = live_main(system, rows, || {
        let users = system.resource_users(&locks)?;
        if let [only] = users.as_slice() {
            owners = Some(vec![only.clone()]);
        }
        Ok(users)
    })?;
    if !same_process(&live, app) {
        return Err(Error::Adapter("process_identity_changed"));
    }
    let users = match owners {
        Some(users) => users,
        None => system.resource_users(&locks)?,
    };
    checked_writer(system, rows, &live, &locks, users)
}

pub(super) fn checked_writer(
    system: &dyn System,
    rows: &[Value],
    main: &Value,
    locks: &[String],
    users: Vec<Value>,
) -> Result<(Option<String>, Vec<Value>)> {
    if let [user] = users.as_slice() {
        let pid = field(user, "pid");
        if let Some(row) = rows.iter().find(|row| pyval::eq(field(row, "pid"), pid))
            && engine_row(system, row)
            && under_app(system, rows, row, index(main, "pid")?)?
        {
            if !same_process(main, &checked_identity(system, main)?) {
                return Err(Error::Adapter("process_identity_changed"));
            }
            let before = checked_identity(system, row)?;
            confirm_row(rows, &before)?;
            let expected = super::object(vec![
                ("pid", field(&before, "pid").clone()),
                ("created", field(&before, "created").clone()),
            ]);
            if pyval::eq(&expected, user) && system.resource_users(locks)? == users {
                let pair = checked_pair(system, main, row, Some(user))?;
                if same_process(main, &pair) && same_process(&before, index(&pair, "server")?) {
                    return Ok((path_text(row), users));
                }
            }
        } else if let Some(path) = super::outside::writer(system, rows, main, user, locks) {
            return Ok((Some(path), users));
        }
    }
    Ok((None, users))
}

/// For discovery and rediscovery only. Narrow different builds to one only on positive proof.
/// With no proof leave the original ambiguity intact. The selected file must still pass all
/// normal engine checks and bind_desktop must independently bind the live server before use.
pub(crate) fn paths_for_home(
    system: &dyn System,
    rows: &[Value],
    home: Option<&str>,
) -> Result<Vec<String>> {
    let main = app_main(system, rows)?;
    let engines = descendants(system, rows, main)?;
    let mut paths: Vec<_> = engines.iter().filter_map(|row| path_text(row)).collect();
    paths.sort();
    paths.dedup();
    if home.is_some() && paths.len() > 1 {
        let mut seen = std::collections::BTreeSet::new();
        paths.retain(|path| seen.insert(lower(path)));
        if paths.len() > 1
            && let Ok(holders) = database_holders(system, home)
            && let [(engine, holder)] = held(&engines, &holders).as_slice()
            && let Ok(pair) = checked_pair(system, main, engine, Some(holder))
            && confirm_snapshot(rows, &pair).is_ok()
            && let Some(path) = path_text(engine)
        {
            return Ok(vec![path]);
        }
    }
    Ok(paths)
}

/// A null server means the app is known but the databases cannot name one process.
/// server_holds records positive evidence for the home, never proof of a loaded thread.
pub fn desktop_pair(
    system: &dyn System,
    rows: &[Value],
    codex_exe: &str,
    codex_home: Option<&str>,
    require_holder: bool,
    seen: Option<&mut Map>,
) -> Result<Value> {
    match_desktop(
        system,
        rows,
        codex_exe,
        require_holder,
        seen,
        false,
        || match codex_home {
            Some(home) => database_holders(system, Some(home)),
            None => Ok(Vec::new()),
        },
    )
}

fn match_desktop(
    system: &dyn System,
    rows: &[Value],
    codex_exe: &str,
    require_holder: bool,
    seen: Option<&mut Map>,
    layout: bool,
    read: impl FnOnce() -> Result<Vec<Value>>,
) -> Result<Value> {
    let ambiguous = || Error::Adapter("desktop_server_missing_or_ambiguous");
    let main = app_main(system, rows)?;
    let engines = descendants(system, rows, main)?;
    let wanted = lower(codex_exe);
    let ours = |row: &&Value| lower(&path_text(row).unwrap_or_default()) == wanted;
    let configured: Vec<_> = engines.iter().copied().filter(ours).collect();
    if configured.is_empty() {
        return Err(ambiguous());
    }
    let holders = read()?;
    // Test all desktop builds together. A holder on a different path is a conflict, never
    // permission to rebind an explicit path.
    let mut owners = held(&engines, &holders);
    // Count processes once even if both databases list them. A sole engine's
    // count is already expressed by server_holds.
    let mut seen = seen;
    if engines.len() > 1
        && layout
        && let Some(facts) = &mut seen
    {
        let n = engines.iter().filter(|row| {
            owners.iter().any(|(owner, user)| {
                std::ptr::eq(**row, *owner) && matches!(born(owner), Born::At(at) if pyval::eq(at,field(user,"created")))
            })
        }).count();
        facts.insert("database_holders".into(), Value::from(n as i64));
    }
    if !require_holder && configured.len() == 1 {
        // A per-file inventory can report the same process for BOTH state and queue.
        // Only identical evidence for the same row coalesces. Retain the reference's
        // strict uniqueness requirement for multiple candidates and require_holder.
        owners.dedup_by(|(a, x), (b, y)| {
            std::ptr::eq(*a, *b) && pyval::eq(field(x, "created"), field(y, "created"))
        });
    }
    let (engine, holder) = match owners.as_slice() {
        [(engine, holder)] if ours(engine) => (*engine, Some(*holder)),
        [] if !require_holder && configured.len() == 1 => {
            // One engine of ours and nobody seen holding the databases: paired as v0.6.26 pairs it, in the package or out of
            // it, with server_holds=false. Refusing it would end every recovery of an app that runs its engine from its own
            // package (#58) the day Codex keeps its databases elsewhere or Windows names no holder. If it is the exec-server
            // a restart left, nothing is sent: Backend::loaded asks that this process hold the conversation's own lock.
            for row in rows.iter().filter(|row| engine_row(system, row)) {
                let pid = field(row, "pid");
                pyval::hashable(pid).map_err(Error::Python)?;
                if holders
                    .iter()
                    .any(|each| pyval::eq(field(each, "pid"), pid))
                {
                    return Err(ambiguous());
                }
            }
            (configured[0], None)
        }
        _ if configured.len() > 1 || owners.len() > 1 => {
            let proven = owners.iter().any(|(row, holder)| {
                ours(row)
                    && checked_pair(system, main, row, Some(holder))
                        .is_ok_and(|pair| confirm_snapshot(rows, &pair).is_ok())
            });
            if !proven && (require_holder || !owners.is_empty()) {
                return Err(ambiguous());
            }
            if !proven
                && !configured.iter().any(|row| {
                    checked_pair(system, main, row, None)
                        .is_ok_and(|pair| confirm_snapshot(rows, &pair).is_ok())
                })
            {
                return Err(ambiguous());
            }
            let Ok(mut app) = checked_identity(system, main)?.into_object() else {
                return Err(ambiguous());
            };
            app.insert("server".into(), Value::Null);
            if let Some(seen) = seen {
                seen.insert("server_holds".into(), Value::Bool(proven));
            }
            return Ok(Value::Object(app));
        }
        _ => return Err(ambiguous()),
    };
    let paired = checked_pair(system, main, engine, holder)?;
    if let Some(seen) = seen {
        seen.insert(Str::from("server_holds"), Value::Bool(holder.is_some()));
    }
    Ok(paired)
}

/// Bind a backend to this home only. Never publish server_holds for a stale or ambiguous
/// process. The caller still checks the identity of the thread's exclusive writer.
pub fn bind_desktop(
    system: &dyn System,
    rows: &[Value],
    codex_exe: &str,
    home: &str,
    require_holder: bool,
    seen: &mut Map,
) -> Result<Value> {
    bind_inventory(system, rows, codex_exe, require_holder, seen, || {
        database_holders(system, Some(home))
    })
}

/// Bind with the database lookup supplied by the caller, after finding the app.
pub fn bind_inventory(
    system: &dyn System,
    rows: &[Value],
    codex_exe: &str,
    require_holder: bool,
    seen: &mut Map,
    read: impl FnOnce() -> Result<Vec<Value>>,
) -> Result<Value> {
    let mut facts = Map::new();
    let pair = match_desktop(
        system,
        rows,
        codex_exe,
        require_holder,
        Some(&mut facts),
        true,
        read,
    )?;
    confirm_snapshot(rows, &pair)?;
    *seen = facts;
    Ok(pair)
}
