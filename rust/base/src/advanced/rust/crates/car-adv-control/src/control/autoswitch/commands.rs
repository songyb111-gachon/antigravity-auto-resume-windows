//! The card's commands that change the accounts: add, save, delete and switch, with their journal line.

use super::*;

/// `add(runtime, start=, run=)`: advanced-accounts-add, Add an account.
pub fn add(runtime: &dyn Context) -> Result<Value> {
    if !kept_standing(runtime) {
        return Ok(refusal(Refusal::NotOn));
    }
    let home = home_of(runtime);
    {
        let mut held = hold();
        if held.adding.get(&home).is_some_and(|word| word == WAITING) {
            return Ok(refusal(Refusal::SwitchRunning));
        }
        held.adding.insert(home.clone(), WAITING.to_owned());
    }
    let paths = runtime.paths().clone();
    let world = crate::surfaces::world();
    let adding = home.clone();
    let job = Box::new(move || {
        // D15: `try: added = run(...) is not None except Exception: added = False`.
        let added = matches!(
            car_machine::caught::catch(|| (world.accounts_add)(&paths, &saved(&paths))),
            Ok(Ok(Some(_)))
        );
        hold()
            .adding
            .insert(adding, (if added { ADDED } else { NOT_ADDED }).to_owned());
    });
    // D15 (seat d15f): `try: start(target) except Exception:` - a start that panicked did not start.
    if !car_machine::caught::catch(|| (crate::surfaces::world().spawn)(job)).unwrap_or(false) {
        hold().adding.insert(home, NOT_ADDED.to_owned());
        return Ok(refusal(Refusal::StateUnavailable));
    }
    Ok(object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("add_state", text(WAITING)),
    ]))
}

/// `save(runtime, store=, codex_home=, read_real=)`: advanced-accounts-save, Save the account in use.
pub fn save(runtime: &dyn Context) -> Result<Value> {
    if !kept_standing(runtime) {
        return Ok(refusal(Refusal::NotOn));
    }
    let store = saved(runtime.paths());
    let home = codex_home(runtime)?;
    let world = crate::surfaces::world();
    let paths = runtime.paths().clone();
    let read_real = move || (world.account_read)(&paths);
    let kept = crate::codex::swap::save_current(&store, &home, &read_real).map_err(fault)?;
    Ok(object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("saved", Value::Bool(kept.is_some())),
    ]))
}

/// `delete(runtime, argument, store=, codex_home=)`: advanced-accounts-delete, {"id": ...} or {"all": true}, in every
/// state.
pub fn delete(runtime: &dyn Context, argument: &Value) -> Result<Value> {
    let store = saved(runtime.paths());
    let all = matches!(field(argument, "all"), Value::Bool(true));
    // D15 (seat d15f): `try: codex_home = _codex_home(runtime) except Exception: codex_home = None`.
    let codex = if all {
        car_machine::caught::catch(|| codex_home(runtime).ok())
            .ok()
            .flatten()
    } else {
        None
    };
    let profile_id = field(argument, "id");
    let outcome = store.locked(LOCK_SECONDS, || {
        if all {
            let deleted = match store.delete_all(codex.as_deref()) {
                Ok(count) => count,
                Err(error) if error.class == "PutBackWaits" => return Err(error),
                Err(_) => return Ok(remaining(&store.ids())),
            };
            return Ok(object(vec![
                ("done", Value::Bool(true)),
                ("refusal", Value::Null),
                ("deleted", int(deleted)),
            ]));
        }
        let known = match &profile_id {
            Value::Str(id) => store.ids().iter().any(|one| id.as_str() == Some(one)),
            _ => false,
        };
        if !known {
            return Ok(refusal(Refusal::OptionInvalid));
        }
        if !store.delete(&profile_id) {
            return Ok(remaining(&store.ids()));
        }
        Ok(object(vec![
            ("done", Value::Bool(true)),
            ("refusal", Value::Null),
            ("deleted", int(1)),
        ]))
    });
    match outcome {
        Ok(found) => Ok(found),
        Err(error) if error.class == "Locked" => Ok(refusal(Refusal::AccountsHeld)),
        Err(error) => Err(profile_error(error)),
    }
}

/// `_journal(runtime, word)`: one line of a person's switch, under the automatic switch - or under account_switch.
fn journal(runtime: &dyn Context, word: &str) {
    for capability in STANDING {
        if runtime.registry().get(capability).is_none() {
            continue;
        }
        // D15: each capability's `try: ... except Exception: pass`.
        let counted = car_machine::caught::catch(|| {
            state(runtime, "counted").is_ok_and(|state| {
                matches!(
                    state.counted(&text(capability), &text(word), &Value::Null),
                    Ok(true)
                )
            })
        });
        if matches!(counted, Ok(true)) {
            return;
        }
    }
}

/// `switch(runtime, argument, ...)`: advanced-accounts-switch, Switch to this account.
pub fn switch(runtime: &dyn Context, argument: &Value) -> Result<Value> {
    let profile_id = field(argument, "id");
    let Value::Str(profile_text) = &profile_id else {
        return Ok(refusal(Refusal::OptionInvalid));
    };
    let profile_text = profile_text.as_str().unwrap_or_default().to_owned();
    if runtime.registry().get(CAPABILITY).is_none() {
        return Ok(refusal(Refusal::SwitchUnmeasured));
    }
    let store = saved(runtime.paths());
    let rows = store
        .view_shown(full_email(runtime))
        .map_err(profile_error)?;
    let Some(row) = rows
        .iter()
        .find(|row| row.get("id").is_some_and(|id| pyval::eq(id, &profile_id)))
    else {
        return Ok(refusal(Refusal::OptionInvalid));
    };
    if pyval::eq(&profile_id, &in_use(&rows)) {
        return Ok(refusal(Refusal::AccountInUse));
    }
    let row_state = row.get("state").cloned().unwrap_or(Value::Null);
    if is(&row_state, NEEDS_SIGN_IN) || is(&row_state, DAMAGED) {
        return Ok(refusal(Refusal::AccountNotReady));
    }
    let codex = codex_home(runtime)?;
    if usable(Ok(codex.clone())) != authfile::USABLE {
        return Ok(refusal(Refusal::SignInNotFile));
    }
    let world = crate::surfaces::world();
    if (world.accounts_busy)(runtime.paths()) {
        return Ok(refusal(Refusal::RestartBusy));
    }
    if (world.other_engine)() {
        return Ok(refusal(Refusal::OtherEngine));
    }
    let home = home_of(runtime);
    let mask = row.get("mask").cloned().unwrap_or(Value::Null);
    {
        let mut held = hold();
        let switching = held
            .switching
            .get(&home)
            .is_some_and(|(word, _, _)| word == SWITCHING);
        let reading = held
            .reading
            .get(&home)
            .is_some_and(|reading| reading.state.as_deref() == Some(READING));
        if switching || reading || !matches!(store.intent().map_err(profile_error)?, Value::Null) {
            return Ok(refusal(Refusal::AccountsHeld));
        }
        match store.locked(0.0, || Ok(())) {
            Ok(()) => {}
            Err(error) if error.class == "Locked" => return Ok(refusal(Refusal::AccountsHeld)),
            Err(error) => return Err(profile_error(error)),
        }
        held.switching.insert(
            home.clone(),
            (SWITCHING.to_owned(), mask.clone(), profile_id.clone()),
        );
    }
    let shared = runtime.owner();
    let paths = runtime.paths().clone();
    let switching_home = home.clone();
    let kept_mask = mask.clone();
    let kept_id = profile_id.clone();
    let job = Box::new(move || {
        let at = wall().trunc() as i64;
        // D15: `try: outcome, _closed = code.put_in(...) except Exception: outcome = "failed"`.
        let outcome = car_machine::caught::catch(|| {
            (world.accounts_put_in)(&paths, &codex, &profile_text, at)
        })
        .ok()
        .and_then(std::result::Result::ok)
        .unwrap_or(crate::codex::swap::FAILED);
        let word = if outcome == crate::codex::swap::SWITCHED {
            choice::MANUAL_SWITCHED
        } else if choice::MANUAL_NOTHING.contains(&outcome) {
            choice::MANUAL_NOT_DONE
        } else {
            choice::MANUAL_NOT_FINISHED
        };
        if let Some(shared) = shared.upgrade() {
            shared.enter(&mut |runtime| {
                // D15: the stamp's `try: ... except Exception: pass`.
                let _ = car_machine::caught::catch(|| {
                    if outcome == crate::codex::swap::SWITCHED
                        && runtime.states(true, &[]).state_of(CAPABILITY) == ArmingState::Armed
                        && let Ok(state) = state(runtime, "stamp")
                    {
                        let _ = state.stamp(
                            &text(CAPABILITY),
                            &text(OptionKey::AutoSwitchedAt.as_str()),
                            &int(at.max(1)),
                        );
                    }
                });
                journal(runtime, word);
            });
        }
        hold()
            .switching
            .insert(switching_home, (outcome.to_owned(), kept_mask, kept_id));
    });
    // D15 (seat d15f): `try: start(target) except Exception:` - a start that panicked did not start.
    if !car_machine::caught::catch(|| (crate::surfaces::world().spawn)(job)).unwrap_or(false) {
        hold().switching.remove(&home);
        return Ok(refusal(Refusal::StateUnavailable));
    }
    Ok(object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("switch_state", text(SWITCHING)),
        ("switch_mask", mask),
    ]))
}

fn remaining(ids: &[String]) -> Value {
    object(vec![
        ("done", Value::Bool(false)),
        ("refusal", text(Refusal::AccountsHeld.as_str())),
        ("remaining", int(ids.len() as i64)),
        ("ids", Value::Array(ids.iter().map(|id| text(id)).collect())),
    ])
}
