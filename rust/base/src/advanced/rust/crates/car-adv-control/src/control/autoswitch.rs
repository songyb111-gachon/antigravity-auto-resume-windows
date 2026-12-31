//! `control/autoswitch.py` (seat S7.3a2): the Dashboard's saved accounts (account_auto_switch, v0.6.22) - the bridge's
//! six commands, the Dashboard's alone: the card read in every state, Add an account, Save the account in use, Read
//! usage, Switch to this account, and delete one or all.
//!
//! What reaches Codex or Windows (the add's `codex login`, a saved account's usage read on a scratch home, the account
//! read on the real home, the switch itself, the busy rule and the engines listing) is the surfaces' World's
//! (`surfaces::World`): the bare world reaches nothing real, the entry points hand the live one (S7.3d). The add, the
//! read and the switch run on a thread of this process's own (the World's `spawn`); what each is doing is kept per
//! installation home, as the module's `_ADDING`, `_READING` and `_SWITCHING`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use car_config::Paths;
use car_machine::json::{Map, Str, Value};
use car_machine::pyval;

use super::context::Context;
use super::kit::{field, int, is, object, text};
use super::resets::{Result, refusal, standing, state};
use crate::codex::authfile::{self, Fault};
use crate::profiles::{self, DAMAGED, KEEP_SECONDS, LOCK_SECONDS, NEEDS_SIGN_IN, Profiles, READY};
use crate::state::Error;
use crate::vocabulary::{ArmingState, OptionKey, Refusal};

pub mod choice;
mod commands;
use choice::{best, seen};
pub use commands::*;

pub const CAPABILITY: &str = "account_auto_switch";
/// The capabilities whose cards show the saved accounts: either on or watched lets a person add, save and read them.
pub const STANDING: [&str; 2] = [CAPABILITY, "account_switch"];
pub const WAITING: &str = "waiting";
pub const ADDED: &str = "added";
pub const NOT_ADDED: &str = "not_added";
pub const READING: &str = "reading";
pub const READ: &str = "read";
pub const HELD: &str = "held";
pub const UNKNOWN: &str = "unknown";
pub const READ_EVERY: i64 = 600;
pub const SWITCHING: &str = "switching";

/// `_READING[home]`: Read usage's state, how many it read of how many, and the ones whose read broke.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    pub state: Option<String>,
    pub done: i64,
    pub of: Option<i64>,
    pub failed: Vec<String>,
}

#[derive(Default)]
struct Held {
    adding: BTreeMap<PathBuf, String>,
    reading: BTreeMap<PathBuf, Reading>,
    // The switch's word, the address as its row showed it when it began, and (seat fullemail2) the saved account's id,
    // so the answer says it as the rows say it now - whole where Show full email addresses was turned on since.
    switching: BTreeMap<PathBuf, (String, Value, Value)>,
}

static HOLD: LazyLock<Mutex<Held>> = LazyLock::new(|| Mutex::new(Held::default()));

fn hold() -> std::sync::MutexGuard<'static, Held> {
    HOLD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// **Test seam** (seat proxy5c2; the product installs none): what Read usage's job ends with where a harness's test
/// replaced the reference's `read_all` - asked where the job is made, on the request's thread; None runs car-adv's own
/// [`read_all`] on the job's thread as ever. `Some(state)` is the state the job then keeps (`None` within: no word).
pub type ReadAllOf = Box<dyn Fn(&Paths) -> Option<Option<String>> + Send + Sync>;

static READ_ALL_OF: std::sync::OnceLock<ReadAllOf> = std::sync::OnceLock::new();

/// Install the test seam [`ReadAllOf`], once (advserve).
pub fn install_read_all(hook: ReadAllOf) {
    let _ = READ_ALL_OF.set(hook);
}

/// **Test seam** (seat proxy5c2): `_READING.get(home)` as it stands - the reference's module memory a test reads.
pub fn reading_of(home: &Path) -> Option<Reading> {
    hold().reading.get(home).cloned()
}

/// **Test seam** (seat proxy5c2): `_READING.pop(home, None)`.
pub fn forget_reading(home: &Path) -> Option<Reading> {
    hold().reading.remove(home)
}

fn home_of(runtime: &dyn Context) -> PathBuf {
    PathBuf::from(&runtime.paths().home)
}

/// `_saved(runtime)`: the saved accounts of this installation.
pub fn saved(paths: &Paths) -> Profiles {
    crate::codex::live_profiles::live_profiles(Path::new(&paths.home))
}

fn wall() -> f64 {
    crate::state::session::wall_clock()
}

fn fault(error: Fault) -> Error {
    Error::python(super::resets::class_of(&error.class), error.message)
}

fn profile_error(error: profiles::ProfileError) -> Error {
    Error::python(super::resets::class_of(error.class), error.message)
}

/// Seat acctmask (#74): whether Show full email addresses is on (account_auto_switch's option, registry SWITCH: 1 on);
/// off where the state cannot be read.
pub fn full_email(runtime: &dyn Context) -> bool {
    state(runtime, "options")
        .and_then(|state| state.options(&text(CAPABILITY)))
        .ok()
        .and_then(|options| options.get(OptionKey::FullEmail.as_str()).cloned())
        .is_some_and(|value| pyval::eq(&value, &int(1)))
}

/// Seat acctmask (#74): the account card's address as the Dashboard shows it beside the saved accounts - the whole
/// address where Show full email addresses is on, else its mask among the saved accounts' addresses
/// (`accounts::masks`), so the card and its account's row read the same. Display only.
pub fn shown_address(runtime: &dyn Context, email: &Value) -> Value {
    use crate::state::seam::accounts;
    if full_email(runtime) {
        return accounts::address(email).map_or(Value::Null, Value::Str);
    }
    let mut emails = saved(runtime.paths()).emails();
    emails.push(email.clone());
    accounts::masks(&emails)
        .pop()
        .flatten()
        .map_or(Value::Null, Value::Str)
}

/// `_kept_standing(runtime)`.
pub fn kept_standing(runtime: &dyn Context) -> bool {
    STANDING
        .iter()
        .any(|capability| standing(runtime, capability))
}

/// `_codex_home(runtime)`.
fn codex_home(runtime: &dyn Context) -> Result<PathBuf> {
    super::resets::codex_home(runtime).map(PathBuf::from)
}

/// `authfile.usable(home)`, UNREADABLE where it raised.
fn usable(home: Result<PathBuf>) -> &'static str {
    usable_by(home, authfile::usable)
}

/// [`usable`] with the reader given (D15, seat d15f: the smallest seam a test reaches the panic through, plan 1.6):
/// `try: usable = authfile.usable(codex_home) except Exception: usable = authfile.UNREADABLE` - a panic is that raise.
fn usable_by(
    home: Result<PathBuf>,
    read: impl FnOnce(&Path) -> std::result::Result<&'static str, Fault>,
) -> &'static str {
    match home {
        Ok(home) => car_machine::caught::catch(|| read(&home))
            .ok()
            .and_then(std::result::Result::ok)
            .unwrap_or(authfile::UNREADABLE),
        Err(_) => authfile::UNREADABLE,
    }
}

/// `_sweep(store)`: what a kill left in the saved accounts folder swept, only while nothing holds them.
fn sweep(store: &Profiles) {
    quietly(|| {
        let _ = store.locked(0.0, || {
            authfile::sweep(&store.directory, None, wall(), authfile::SCRATCH_STALE);
            Ok(())
        });
    });
}

/// D15 (seat d15f): `_sweep`'s `try: ... except Exception: pass`, the body given (plan 1.6's seam).
fn quietly(body: impl FnOnce()) {
    let _ = car_machine::caught::catch(body);
}

/// D15 (seat d15f): `try: read() except Exception: None` - the card's `switched_at` and the watcher's usage reading,
/// the read given (plan 1.6's seam).
fn or_none(read: impl FnOnce() -> Value) -> Value {
    car_machine::caught::catch(read).unwrap_or(Value::Null)
}

/// `view(runtime, store=, codex_home=, usage=, now=)`: advanced-accounts, in every state.
pub fn view(
    runtime: &dyn Context,
    store: Option<&Profiles>,
    usage: Option<Value>,
    now: Option<f64>,
) -> Result<Value> {
    let made;
    let store = match store {
        Some(store) => store,
        None => {
            made = saved(runtime.paths());
            &made
        }
    };
    let standing = kept_standing(runtime);
    let word = if standing {
        // D15 (seat d15f): `try: word = authfile.usable(... _codex_home(runtime)) except Exception: word = UNREADABLE`.
        text(
            car_machine::caught::catch(|| usable(codex_home(runtime)))
                .unwrap_or(authfile::UNREADABLE),
        )
    } else {
        Value::Null
    };
    sweep(store);
    let switched = or_none(|| {
        state(runtime, "stamped")
            .and_then(|state| {
                state.stamped(&text(CAPABILITY), &text(OptionKey::AutoSwitchedAt.as_str()))
            })
            .unwrap_or(Value::Null)
    });
    let home = home_of(runtime);
    let (add_state, reading, switching) = {
        let mut held = hold();
        let add_state = held.adding.get(&home).cloned();
        if add_state
            .as_deref()
            .is_some_and(|word| word == ADDED || word == NOT_ADDED)
        {
            held.adding.remove(&home);
        }
        let reading = held.reading.get(&home).cloned().unwrap_or_default();
        let switching = held.switching.get(&home).cloned();
        if switching
            .as_ref()
            .is_some_and(|(word, _, _)| word != SWITCHING)
        {
            held.switching.remove(&home);
        }
        (add_state, reading, switching)
    };
    let offered = runtime.registry().get(CAPABILITY).is_some();
    let (switch_state, switch_mask, switch_id) = match switching {
        Some((word, mask, id)) => (text(&word), mask, id),
        None => (Value::Null, Value::Null, Value::Null),
    };
    let mut answer = object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("store", word),
        (
            "add_state",
            add_state.map_or(Value::Null, |word| text(&word)),
        ),
        ("switched_at", switched),
        ("offered", Value::Bool(offered)),
        ("standing", Value::Bool(standing)),
        ("switch_state", switch_state),
        ("switch_mask", switch_mask),
    ])
    .into_object()
    .unwrap_or_default();
    let now = now.unwrap_or_else(wall);
    for (key, value) in meters(runtime, store, &reading, now, usage)? {
        answer.insert(key, value);
    }
    // Seat fullemail2 (#74): the switch's account as its row reads now (masked among the others, or whole where Show
    // full email addresses is on), never the form it had when the switch began; the kept one where its row is gone.
    if let Some(Value::Array(rows)) = answer.get("profiles")
        && let Some(mask) = rows.iter().find_map(|row| match row {
            Value::Object(row)
                if !matches!(switch_id, Value::Null)
                    && row.get("id").is_some_and(|id| pyval::eq(id, &switch_id)) =>
            {
                Some(row.get("mask").cloned().unwrap_or(Value::Null))
            }
            _ => None,
        })
    {
        answer.insert(Str::new("switch_mask"), mask);
    }
    Ok(Value::Object(answer))
}

/// `_watcher_usage(runtime)`: the watcher's own last usage reading of the account signed in, or None.
fn watcher_usage(runtime: &dyn Context) -> Value {
    or_none(
        || match super::resets::core(runtime).map(|store| store.watcher_status()) {
            Ok(Ok(Some(status))) => status.get("usage").cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        },
    )
}

/// `swap.meters(windows)` of a value as the reference iterates it (`windows or ()`).
fn windows_of(windows: &Value) -> Result<Map> {
    let listed: Vec<Value> = match windows {
        Value::Array(items) => items.clone(),
        Value::Object(_) | Value::Str(_) => Vec::new(),
        other if !pyval::truthy(other) => Vec::new(),
        _ => return Err(Error::type_error("object is not iterable")),
    };
    crate::codex::swap::meters(&listed).map_err(fault)
}

/// `int(value)` of a number (a bool among them: `int(True)` is 1).
fn whole(value: &Value) -> Result<Value> {
    match value {
        Value::Int(_) => Ok(value.clone()),
        Value::Bool(flag) => Ok(int(i64::from(*flag))),
        Value::Float(number) if number.is_finite() => {
            let truncated = number.trunc();
            if truncated.abs() < 9.0e15 {
                Ok(int(truncated as i64))
            } else {
                Ok(Value::Float(truncated))
            }
        }
        Value::Float(_) => Err(Error::python(
            "ValueError",
            "cannot convert float to integer",
        )),
        _ => Err(Error::type_error("int() argument must be a number")),
    }
}

/// `_in_use(rows)`: the row last found signed in (the greatest int `seen_at`, the first of equals), or None.
pub fn in_use(rows: &[Map]) -> Value {
    let mut picked: Option<(&Value, Value)> = None;
    for row in rows {
        let seen_at = field(&Value::Object(row.clone()), "seen_at");
        if !matches!(seen_at, Value::Int(_)) {
            continue;
        }
        let greater = match &picked {
            None => true,
            Some((best, _)) => !pyval::less_or_equal(&seen_at, best).unwrap_or(true),
        };
        if greater {
            let id = row.get("id").cloned().unwrap_or(Value::Null);
            picked = Some((row.get("seen_at").unwrap_or(&car_machine::json::NULL), id));
        }
    }
    picked.map_or(Value::Null, |(_, id)| id)
}

/// `meters(runtime, store, reading, now, usage=)`: the card's rows with their meters, the next candidate and Read
/// usage's state.
pub fn meters(
    runtime: &dyn Context,
    store: &Profiles,
    reading: &Reading,
    now: f64,
    usage: Option<Value>,
) -> Result<Map> {
    let rows = store
        .view_shown(full_email(runtime))
        .map_err(profile_error)?;
    let in_use = in_use(&rows);
    let live = usage.unwrap_or_else(|| watcher_usage(runtime));
    let mut shown = Vec::new();
    let mut candidates = Vec::new();
    let mut read_at: Vec<Value> = Vec::new();
    for row in &rows {
        let get = |name: &str| row.get(name).cloned().unwrap_or(Value::Null);
        let id = get("id");
        let kept = get("usage");
        let mine = pyval::eq(&id, &in_use) && !matches!(in_use, Value::Null);
        let failed = matches!(&id, Value::Str(text) if reading.failed.iter().any(|one| text.as_str() == Some(one)));
        let mut entry = object(vec![
            ("id", id.clone()),
            ("mask", get("mask")),
            ("plan", get("plan")),
            ("state", get("state")),
            ("in_use", Value::Bool(mine)),
            ("five_hour", Value::Null),
            ("weekly", Value::Null),
            ("read_at", Value::Null),
            (
                "unread",
                Value::Bool(pyval::truthy(&get("unread")) || failed),
            ),
        ])
        .into_object()
        .unwrap_or_default();
        if mine {
            entry.insert(Str::new("unread"), Value::Bool(false));
            let at = field(&live, "read_at");
            // `isinstance(read_at, (int, float))` holds for a bool too
            if matches!(live, Value::Object(_))
                && matches!(at, Value::Int(_) | Value::Float(_) | Value::Bool(_))
            {
                for (key, value) in windows_of(&field(&live, "windows"))? {
                    entry.insert(key, value);
                }
                entry.insert(Str::new("read_at"), whole(&at)?);
            }
        } else if !matches!(kept, Value::Null) {
            entry.insert(Str::new("five_hour"), field(&kept, "five_hour"));
            entry.insert(Str::new("weekly"), field(&kept, "weekly"));
            entry.insert(Str::new("read_at"), field(&kept, "read_at"));
            read_at.push(field(&kept, "read_at"));
            if is(&get("state"), READY) {
                let found = object(vec![
                    ("present", Value::Bool(true)),
                    ("own", Value::Bool(true)),
                    ("available", field(&kept, "available")),
                    ("most_used", field(&kept, "most_used")),
                ]);
                candidates.push((id.clone(), found, get("used_at")));
            }
        }
        shown.push(Value::Object(entry));
    }
    let picked = best(&candidates).map_err(fault)?;
    let mask_of = |picked: &Value| {
        rows.iter()
            .rev()
            .find(|row| row.get("id").is_some_and(|id| pyval::eq(id, picked)))
            .and_then(|row| row.get("mask").cloned())
            .unwrap_or(Value::Null)
    };
    let last = store.read_now_at().map_err(profile_error)?;
    let following = match &last {
        Value::Int(at) => at.as_i64().and_then(|at| {
            let since = now - at as f64;
            (0.0 <= since && since < READ_EVERY as f64).then(|| int(at + READ_EVERY))
        }),
        _ => None,
    }
    .unwrap_or(Value::Null);
    let mut most: Option<Value> = None;
    for at in &read_at {
        let greater = match &most {
            None => true,
            Some(best) => !pyval::less_or_equal(at, best)
                .map_err(|_| Error::type_error("'>' not supported"))?,
        };
        if greater {
            most = Some(at.clone());
        }
    }
    let picked_truthy = picked.as_ref().is_some_and(pyval::truthy);
    let state_word = if picked_truthy {
        text("found")
    } else if !read_at.is_empty() {
        text("none_has_room")
    } else {
        Value::Null
    };
    let mut found = Map::new();
    found.insert(Str::new("profiles"), Value::Array(shown));
    found.insert(Str::new("read_at"), most.unwrap_or(Value::Null));
    found.insert(
        Str::new("candidate"),
        match &picked {
            Some(picked) if picked_truthy => mask_of(picked),
            _ => Value::Null,
        },
    );
    found.insert(Str::new("candidate_id"), picked.unwrap_or(Value::Null));
    found.insert(Str::new("candidate_state"), state_word);
    found.insert(
        Str::new("read_state"),
        reading.state.as_deref().map_or(Value::Null, text),
    );
    found.insert(
        Str::new("read_done"),
        if reading.state.is_some() {
            int(reading.done)
        } else {
            Value::Null
        },
    );
    found.insert(Str::new("read_of"), reading.of.map_or(Value::Null, int));
    found.insert(Str::new("read_next_at"), following);
    Ok(found)
}

/// `read(runtime, ...)`: advanced-accounts-read, Read usage.
pub fn read(runtime: &dyn Context, now: Option<f64>) -> Result<Value> {
    if !kept_standing(runtime) {
        return Ok(refusal(Refusal::NotOn));
    }
    let store = saved(runtime.paths());
    let home = home_of(runtime);
    let now = now.unwrap_or_else(wall).trunc() as i64;
    {
        let mut held = hold();
        if held
            .reading
            .get(&home)
            .is_some_and(|reading| reading.state.as_deref() == Some(READING))
        {
            return Ok(object(vec![
                ("done", Value::Bool(true)),
                ("refusal", Value::Null),
                ("started", Value::Bool(false)),
                ("read_state", text(READING)),
            ]));
        }
        let last = store.read_now_at().map_err(profile_error)?;
        if let Value::Int(at) = &last
            && let Some(at) = at.as_i64()
            && 0 <= now - at
            && now - at < READ_EVERY
        {
            return Ok(object(vec![
                ("done", Value::Bool(true)),
                ("refusal", Value::Null),
                ("started", Value::Bool(false)),
                ("read_next_at", int(at + READ_EVERY)),
            ]));
        }
        match store.note_read_now(now as f64) {
            Ok(()) => {}
            Err(error) if error.class == "OSError" => {
                return Ok(refusal(Refusal::StateUnavailable));
            }
            Err(error) => return Err(profile_error(error)),
        }
        held.reading.insert(
            home.clone(),
            Reading {
                state: Some(READING.to_owned()),
                ..Reading::default()
            },
        );
    }
    let paths = runtime.paths().clone();
    let world = crate::surfaces::world();
    let reading_home = home.clone();
    let handed = READ_ALL_OF.get().and_then(|hook| hook(&paths));
    let job = Box::new(move || {
        let ended = match handed {
            Some(ended) => ended,
            None => {
                let store = saved(&paths);
                let read_real = || (world.account_read)(&paths);
                let run = |store: &Profiles, profile_id: &str, now: i64| {
                    (world.accounts_read_one)(&paths, store, profile_id, now)
                };
                // D15: `try: ended = read_all(...) except Exception: ended = UNKNOWN` - a panic is that raise.
                let ended = car_machine::caught::catch(|| {
                    read_all(&store, &reading_home, &run, &read_real, &wall)
                });
                Some(
                    ended
                        .ok()
                        .and_then(std::result::Result::ok)
                        .unwrap_or(UNKNOWN)
                        .to_owned(),
                )
            }
        };
        if let Some(reading) = hold().reading.get_mut(&reading_home) {
            reading.state = ended;
        }
    });
    // D15 (seat d15f): `try: start(target) except Exception:` - a start that panicked did not start.
    if !car_machine::caught::catch(|| (crate::surfaces::world().spawn)(job)).unwrap_or(false) {
        if let Some(reading) = hold().reading.get_mut(&home) {
            reading.state = Some(UNKNOWN.to_owned());
        }
        return Ok(refusal(Refusal::StateUnavailable));
    }
    Ok(object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("started", Value::Bool(true)),
        ("read_state", text(READING)),
        ("read_next_at", int(now + READ_EVERY)),
    ]))
}

/// A saved account's usage read on a scratch home (`swap.read_profile`'s shape): its found, `present` None where it
/// could not be read.
pub type ReadOne<'a> = dyn Fn(&Profiles, &str, i64) -> std::result::Result<Map, Fault> + 'a;

/// One saved account's turn under the lock.
enum Step {
    Held,
    Found(bool),
    Raised(Fault),
}

/// `read_all(paths, store, home, run=, read_real=, clock=)`: Read usage's thread - READ, HELD or UNKNOWN; an `Err` is a
/// raise (the caller's UNKNOWN).
pub fn read_all(
    store: &Profiles,
    home: &Path,
    run: &ReadOne<'_>,
    read_real: &dyn Fn() -> Value,
    clock: &dyn Fn() -> f64,
) -> std::result::Result<&'static str, Fault> {
    // D15: `try: current = identity(read_real()) except Exception: current = None`.
    let current = match car_machine::caught::catch(|| crate::codex::account::identity(&read_real()))
    {
        Ok(Ok(Some(current))) => current,
        _ => return Ok(UNKNOWN),
    };
    let profile = |error: profiles::ProfileError| Fault::new(error.class, &error.message);
    let switched = store.last_switch_at().map_err(profile)?;
    let mut targets = Vec::new();
    for profile_id in store.ids() {
        let found = match store.get(&text(&profile_id)) {
            Ok(found) => found,
            Err(error) if !matches!(error.class, "RecursionError" | "TypeError") => continue,
            Err(error) => return Err(profile(error)),
        };
        let email = match found.get("email") {
            Some(Value::Str(email)) if !email.is_empty() => {
                Str::from_code_points(car_policy::classify::text::lower(email))
                    .map_or(Value::Null, Value::Str)
            }
            Some(other) if pyval::truthy(other) => {
                return Err(Fault::new(
                    "AttributeError",
                    "object has no attribute 'lower'",
                ));
            }
            _ => text(""),
        };
        if pyval::eq(&email, &current) && matches!(email, Value::Str(_)) {
            seen(store, &text(&profile_id), clock());
        } else if store.state(&found, None) != NEEDS_SIGN_IN {
            targets.push(profile_id);
        }
    }
    if let Some(reading) = hold().reading.get_mut(home) {
        reading.of = Some(targets.len() as i64);
    }
    for (done, profile_id) in targets.iter().enumerate() {
        let mut broke = true;
        let outcome = store.locked(KEEP_SECONDS, || {
            if !matches!(store.intent()?, Value::Null)
                || !pyval::eq(&store.last_switch_at()?, &switched)
            {
                return Ok(Step::Held);
            }
            Ok(match run(store, profile_id, clock().trunc() as i64) {
                Ok(found) => Step::Found(matches!(found.get("present"), None | Some(Value::Null))),
                Err(raised) => Step::Raised(raised),
            })
        });
        match outcome {
            Ok(Step::Held) => return Ok(HELD),
            Ok(Step::Found(unread)) => broke = unread,
            Ok(Step::Raised(raised)) => return Err(raised),
            Err(error) if error.class == "Locked" => {}
            Err(error) => return Err(profile(error)),
        }
        if let Some(reading) = hold().reading.get_mut(home) {
            reading.done = done as i64 + 1;
            if broke {
                reading.failed.push(profile_id.clone());
            }
        }
    }
    Ok(READ)
}

#[cfg(test)]
mod d15f {
    //! Seat d15f: the request-thread excepts no seam of the card's reaches (the saved accounts' lock and sweep, the
    //! state's stamp, core's store, the sign-in file's reader), each through the body its site hands over.
    use super::*;

    #[test]
    fn a_sign_in_reader_that_panics_is_unreadable() {
        // autoswitch.py:392-395 (Switch to this account) and 109-112 (the card).
        let home = Ok(PathBuf::from("scratch"));
        let word = usable_by(home, |_| panic!("the sign-in file's reader failed"));
        assert_eq!(word, authfile::UNREADABLE);
        assert_eq!(
            usable_by(Ok(PathBuf::from("scratch")), |_| Ok(authfile::USABLE)),
            authfile::USABLE
        );
    }

    #[test]
    fn a_sweep_that_panics_changes_nothing() {
        // autoswitch.py:92-96 `except Exception: pass`.
        let mut after = false;
        quietly(|| panic!("the sweep failed"));
        quietly(|| after = true);
        assert!(after);
    }

    #[test]
    fn a_stamp_or_usage_read_that_panics_is_none() {
        // autoswitch.py:114-117 (`switched = None`) and 141-145 (`return None`).
        assert_eq!(or_none(|| panic!("the read failed")), Value::Null);
        assert_eq!(or_none(|| int(5)), int(5));
    }
}
