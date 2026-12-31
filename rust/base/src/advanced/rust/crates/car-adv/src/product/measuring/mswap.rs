//! MSWAP's hand: `account_swap` to the other saved account and back, and the raise it carries out.

use super::*;

/// What an account read raised, kept to be carried out of `swap::switch_reading` as it was raised (an AdapterError with
/// its code): the switch passes it on as a [`Fault`] of the same class.
#[derive(Default)]
pub(super) struct Carried(RefCell<Option<Raised>>);

impl Carried {
    pub(super) fn read(&self, read: Res<Value>) -> Result<Value, Fault> {
        read.map_err(|error| {
            let fault = raised_fault(&error);
            *self.0.borrow_mut() = Some(error);
            fault
        })
    }

    pub(super) fn out(&self, fault: Fault) -> Raised {
        match self.0.borrow_mut().take() {
            Some(error) if error.class() == fault.class => error,
            _ => fault_raised(fault),
        }
    }
}

/// `_account_swap(backend, paths, home)`: MSWAP's hand - codex/swap.switch to the other saved account and back, with
/// the product's own restart, only where no turn runs and nothing is queued.
pub(super) fn account_swap(used: &Used, paths: &Paths, home: &Path) -> Res<Value> {
    use crate::codex::{authfile, swap};
    let word = authfile::usable(home).map_err(fault_raised)?;
    let mut found = Map::new();
    found.insert(key("store_word"), text(word));
    if word != authfile::USABLE {
        return Ok(Value::Object(found));
    }
    let sessions = MeasureSessions {
        used: used.clone(),
        measurement: Measurement::Mswap,
    };
    let read_real = || -> Res<Value> {
        Ok(crate::codex::account::parse(&read_on(
            &sessions,
            home,
            swap::ACCOUNT_READ,
        )?))
    };
    let usage_read = || -> Res<bool> {
        let reply = read_on(&sessions, home, swap::USAGE_READ)?;
        let usage = swap::usage_of(&reply).map_err(fault_raised)?;
        Ok(!matches!(usage.get("available"), None | Some(Value::Null)))
    };
    let store = crate::codex::live_profiles::live_profiles(Path::new(&paths.home));
    let first = read_real()?;
    let email = email_lower(&first)?;
    let given = first.clone();
    let first_id =
        swap::save_current(&store, home, &move || given.clone()).map_err(fault_raised)?;
    let others: Vec<String> = store
        .ids()
        .into_iter()
        .filter(|each| first_id.as_deref() != Some(each.as_str()))
        .collect();
    found.insert(
        key("profiles_given"),
        Value::Bool(first_id.is_some() && !others.is_empty()),
    );
    let (Some(first_id), Some(target)) = (first_id, others.first().cloned()) else {
        return Ok(Value::Object(found));
    };
    let live = swap::Live::new();
    let world = live.world();
    found.insert(
        key("app_was_running"),
        car_codex::pairing::inventory(live.system.as_ref())
            .ok()
            .and_then(|rows| car_codex::pairing::app_running(live.system.as_ref(), &rows).ok())
            .map_or(Value::Null, Value::Bool),
    );
    if !busy_on(home).map_err(fault_raised)?.is_empty() {
        return Ok(Value::Object(found));
    }
    let rows = (world.inventory)();
    let other = swap::other_engines(rows.as_deref(), true, &(world.own)(), world.system)
        .map_err(fault_raised)?;
    found.insert(key("other_engine_alive_open"), Value::Bool(other));
    let _ = std::fs::remove_file(Path::new(&paths.home).join(MSWAP_LOOK_FILE));
    // The read's raise leaves `swap::switch_reading` as it leaves the reference's (its `finally` ends the intent) and
    // the hand answers None (`_hand`).
    let carried = Carried::default();
    let reader = || carried.read(read_real());
    let mut restart =
        |between: &mut dyn FnMut() -> Result<(), Fault>| -> Result<Option<(Value, Value)>, Fault> {
            let mut read = || read_real();
            let hands = probe_hands(paths, home, &mut read);
            let mut adapter = || {
                let _ = between();
            };
            let (outcome, how) = crate::codex::restart::restart(&hands, Some(&mut adapter))?;
            Ok(Some((text(outcome), how.map_or(Value::Null, text))))
        };
    let outcome = swap::switch_reading(
        &world,
        &store,
        home,
        &text(&target),
        &mut restart as &mut swap::Restart,
        &reader,
        None,
    )
    .map_err(|fault| carried.out(fault))?;
    found.insert(
        key("other_engine_alive"),
        Value::Bool(outcome == swap::ENGINE_ALIVE),
    );
    let swapped = outcome == swap::SWITCHED || outcome == swap::NOT_SIGNED_IN;
    found.insert(key("swapped"), Value::Bool(swapped));
    found.insert(
        key("signed_in_as_target"),
        if swapped {
            Value::Bool(outcome == swap::SWITCHED)
        } else {
            Value::Null
        },
    );
    if outcome != swap::SWITCHED {
        return Ok(Value::Object(found));
    }
    found.insert(key("target_usage_read"), Value::Bool(usage_read()?));
    found.insert(
        key("looked"),
        Value::Bool(wait_for_look(Path::new(&paths.home))),
    );
    let back = swap::switch_reading(
        &world,
        &store,
        home,
        &text(&first_id),
        &mut restart as &mut swap::Restart,
        &reader,
        None,
    )
    .map_err(|fault| carried.out(fault))?;
    found.insert(
        key("other_engine_alive"),
        Value::Bool(back == swap::ENGINE_ALIVE),
    );
    let swapped_back = back == swap::SWITCHED || back == swap::NOT_SIGNED_IN;
    found.insert(key("swapped_back"), Value::Bool(swapped_back));
    let mut as_first = false;
    if swapped_back {
        as_first =
            back == swap::SWITCHED && car_machine::pyval::eq(&email_lower(&read_real()?)?, &email);
        found.insert(key("signed_in_as_first"), Value::Bool(as_first));
    }
    found.insert(
        key("first_usage_read"),
        if as_first {
            Value::Bool(usage_read()?)
        } else {
            Value::Null
        },
    );
    Ok(Value::Object(found))
}
