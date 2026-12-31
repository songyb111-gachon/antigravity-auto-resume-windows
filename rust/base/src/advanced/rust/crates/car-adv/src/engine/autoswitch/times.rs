//! What account_auto_switch counts and remembers: how many switches were made in the last DAY seconds (`_recent`,
//! `_today`, `_attempted` of `engine/autoswitch.py`), which set of waits a switch was tried for, and whether one is still
//! wanted.
//!
//! The times are the reference's own file. A time ahead of the clock was a switch all the same (bug hunt ADVE-10): the
//! clock is wrong now, or it was then, and which of the two is not known. So it counts, and stays as it is written, until
//! it has been ahead for a day; a clock that is put right again finds it as it was made.

use car_machine::json::Value;
use car_machine::pyval;
use car_policy::plug::View;

use super::{CAPABILITY, DAY, Fault, PER_DAY, get, replaced, state_fault, text, waiting};
use crate::profiles::{self, Profiles};
use crate::state::scoped::Scoped;
use crate::vocabulary::OptionKey;

/// The mark of when a switch time was first found ahead of the clock.
const AHEAD: &str = "ahead:since";

/// The switch times kept, oldest first; None where there is no such file; Err(true) where it cannot be read.
fn file(store: &Profiles) -> Result<Option<Vec<i64>>, bool> {
    let attempts = match replaced("store.attempts", &[]) {
        Some(found) => found,
        None => store.attempts().map_err(Fault::from),
    };
    match &attempts {
        Ok(Value::Array(times)) => Ok(Some(
            times
                .iter()
                .filter(|value| matches!(value, Value::Int(_)))
                .map(|value| crate::state::py::small(value).unwrap_or(i64::MAX))
                .collect(),
        )),
        Ok(_) => Ok(None),
        Err(fault) => Err(fault.is_os()),
    }
}

/// The switch times kept, or None where they were kept and cannot be read (M4: not "none made").
fn kept(store: &Profiles, scoped: &Scoped<'_>, now: f64) -> Result<Option<Vec<i64>>, Fault> {
    match file(store) {
        Ok(Some(times)) => return Ok(Some(times)),
        Err(true) => return Ok(None),
        Ok(None) | Err(false) => {}
    }
    // Before v0.6.23 the count was the UTC day's, in two stamps: kept as switches made now.
    let day = Value::from((now / DAY).floor() as i64 + 1);
    let legacy = scoped
        .stamped(&text(OptionKey::AutoSwitchCount.as_str()))
        .map_err(state_fault)?;
    let legacy = if pyval::truthy(&legacy) {
        legacy
    } else {
        Value::from(0)
    };
    let same_day = pyval::eq(
        &scoped
            .stamped(&text(OptionKey::AutoSwitchDay.as_str()))
            .map_err(state_fault)?,
        &day,
    );
    let legacy = if same_day { legacy } else { Value::from(0) };
    let legacy = crate::state::py::int_of(&legacy)
        .ok()
        .and_then(|value| crate::state::py::small(&value))
        .ok_or_else(|| Fault::new("ValueError", "int()"))?;
    let made = vec![now.trunc() as i64; legacy.clamp(0, PER_DAY as i64) as usize];
    if !made.is_empty() {
        keep(store, &made);
    }
    Ok(Some(made))
}

fn keep(store: &Profiles, times: &[i64]) -> bool {
    let kept: Vec<Value> = times.iter().map(|at| Value::from(*at)).collect();
    match replaced("store.note_attempts", &[Value::Array(kept)]) {
        Some(result) => result.is_ok(),
        None => store.note_attempts(times).is_ok(),
    }
}

/// `_today(now)`: how many switches in the last DAY seconds, and whether the times kept could not be read - PER_DAY then.
pub fn today(store: &Profiles, scoped: &Scoped<'_>, now: f64) -> Result<(usize, bool), Fault> {
    let Some(times) = kept(store, scoped, now)? else {
        keep(store, &[now.trunc() as i64; PER_DAY]);
        return Ok((PER_DAY, true));
    };
    let (ahead, past): (Vec<i64>, Vec<i64>) = times.into_iter().partition(|at| *at as f64 > now);
    let made = past.iter().filter(|at| (now - **at as f64) < DAY).count();
    let whole = now.trunc() as i64;
    let mark = |value| {
        scoped
            .state
            .set_mark(CAPABILITY, AHEAD, value)
            .map_err(state_fault)
    };
    let since = scoped.state.mark(CAPABILITY, AHEAD).map_err(state_fault)?;
    if ahead.is_empty() {
        if since.is_some() {
            mark(None)?;
        }
        return Ok((made, false));
    }
    match since.filter(|since| *since <= whole) {
        None => mark(Some(whole))?,
        Some(since) if (whole - since) as f64 >= DAY => {
            keep(store, &past);
            mark(None)?;
            return Ok((made, false));
        }
        Some(_) => {}
    }
    Ok((made + ahead.len(), false))
}

/// What the file held before a switch was counted: None for no file.
pub struct Before(Option<Vec<i64>>);

/// `_attempted(now)`: one more switch counted toward the ceiling - before the app is closed, so a watcher that ends in
/// the middle has counted it. The last PER_DAY are kept whatever their age: a clock a day ahead for a moment must not
/// forget today's. None where nothing could be counted.
pub fn begin(store: &Profiles, scoped: &Scoped<'_>, now: f64) -> Option<Before> {
    let before = file(store).ok()?;
    let mut times = kept(store, scoped, now).ok()??;
    if times.iter().filter(|at| now - (**at as f64) < DAY).count() >= PER_DAY {
        return None;
    }
    times.push(now.trunc() as i64);
    let skip = times.len().saturating_sub(PER_DAY);
    keep(store, &times[skip..]).then_some(Before(before))
}

/// The switch counted by [`begin`] was not made: the times are as they were.
pub fn take_back(store: &Profiles, before: Before) {
    match before.0 {
        Some(times) => {
            keep(store, &times);
        }
        None if replaced("store.note_attempts", &[Value::Array(Vec::new())]).is_some() => {}
        None => {
            let _ = std::fs::remove_file(store.directory.join(profiles::TIMES));
        }
    }
}

/// The number a set of waiting recoveries is remembered by: the same for the same ids in any order, never 0.
pub fn set_number(episode: &[Value]) -> i64 {
    let mut ids: Vec<String> = episode.iter().map(car_machine::pytext::py_str).collect();
    ids.sort();
    let digest = car_machine::hash::sha256(ids.join("\n").as_bytes());
    let head = i64::from_le_bytes(digest[..8].try_into().expect("eight bytes"));
    (head & (i64::MAX >> 1)) + 1
}

/// Whether a switch is still wanted: this switch on, recovery neither paused nor only observed, and a recovery still
/// waiting for a usage limit. What cannot be read is no reason to close the app.
pub fn still_wanted(scoped: &Scoped<'_>, view: &dyn View, now: f64) -> bool {
    let running = view.settings().is_ok_and(|settings| {
        matches!(get(&settings, "enabled"), Some(Value::Bool(true)))
            && !get(&settings, "observe_only").is_some_and(pyval::truthy)
    });
    running
        && scoped.handle().is_on()
        && matches!(scoped.handle().turned_off(), Ok(false))
        && waiting(view, now).is_ok_and(|rows| !rows.is_empty())
}
