//! Telegram's one-time pairing (`channels.pair`): the replies are read until one holds the six digits, and what a reply
//! changes is held to the code and the bot the state and the keeping hold when it comes back.

use super::*;

/// The pairing of the code `digest` ended; whether it was still the one under way. Another code, a forgotten bot or
/// another one leaves the row to whoever wrote it.
fn end_pairing(
    runtime: &dyn Runtime,
    digest: &Value,
    offset: i64,
    bad: i64,
) -> Result<bool, crate::state::Error> {
    runtime.state().writing(|connection| {
        let ended = sql::exec(
            connection,
            "UPDATE remote SET code_digest = NULL, code_expires_at = NULL, paired_at = NULL, update_offset = ?, \
             bad_codes = ? WHERE channel = 'telegram' AND code_digest = ?",
            &[int(offset), int(bad), digest.clone()],
        )?;
        Ok(ended != 0)
    })
}

/// What one reply to a pairing came to.
enum Read {
    /// The code has not come: the pairing goes on, from this place in the messages.
    On(i64),
    /// The chat that sent the code is kept.
    Paired,
    /// The last of [`BAD_CODES`] other codes came.
    TooMany,
    /// The code this reply was waited for is no longer the one under way, or its bot is not the one kept.
    NotOurs,
}

/// One reply's messages held to the code `digest`, in one transaction with what they change - the chat, the place in
/// the messages, the codes counted - so that a reply waited for a code, a bot or a pairing since replaced changes
/// nothing. `read_at` is when it arrived, None where it held no message; `live`, whether that was in the code's time.
fn read_codes(
    runtime: &dyn Runtime,
    secrets: &Secrets<'_>,
    token: &str,
    digest: &Value,
    updates: &[Map],
    read_at: Option<f64>,
    live: bool,
) -> Result<Read, Raised> {
    let mut chat_kept: Option<keep::Before> = None;
    let mut refused = false;
    let done = runtime.state().writing(|connection| {
        let row = keep::pairing_in(connection)?.unwrap_or_default();
        if !sql::py_eq(sql::get(&row, "code_digest"), digest)
            || keep::read(secrets, "telegram_token").ok().flatten().as_deref() != Some(token)
        {
            return Ok(Read::NotOurs);
        }
        let mut offset = or_zero(sql::get(&row, "update_offset"));
        let mut bad = or_zero(sql::get(&row, "bad_codes"));
        let mut read = None;
        for update in updates {
            if let Some(number) = update.get("update_id").and_then(crate::state::py::small)
                && number >= offset
            {
                offset = number + 1;
            }
            let message = match update.get("message") {
                Some(Value::Object(message)) => message.clone(),
                _ => Map::new(),
            };
            let text = match message.get("text") {
                Some(Value::Str(text)) => car_machine::pytext::strip(
                    &as_text(&Value::Str(text.clone())).unwrap_or_default(),
                )
                .to_owned(),
                _ => String::new(),
            };
            let chat = match message.get("chat") {
                Some(Value::Object(chat)) => chat.get("id").cloned(),
                _ => None,
            };
            let Some(chat @ Value::Int(_)) = chat else {
                continue;
            };
            if !live || !keep::is_code(&text) {
                continue;
            }
            if sql::py_eq(&Value::from(keep::digest(&text)), digest) {
                // the name kept is the old chat's: it goes with it, and the new one's is written where it has one
                let id = car_machine::pytext::py_str(&chat);
                let own = [(keep::CHAT_NAME, None)];
                match keep::change(secrets, ("telegram_chat", &id), &own) {
                    Ok(before) => {
                        chat_kept = Some(before);
                        let named = message.get("chat").unwrap_or(&car_machine::json::NULL);
                        keep::keep_chat_name(secrets, named);
                    }
                    Err(_) => {
                        refused = true;
                        return Err(crate::state::Error::state("the chat could not be kept"));
                    }
                }
                read = Some(Read::Paired);
                break;
            }
            bad += 1;
            if bad >= BAD_CODES {
                bad = BAD_CODES;
                read = Some(Read::TooMany);
                break;
            }
        }
        match read {
            None => {
                sql::exec(
                    connection,
                    "UPDATE remote SET update_offset = ?, bad_codes = ? WHERE channel = 'telegram'",
                    &[int(offset), int(bad)],
                )?;
                Ok(Read::On(offset))
            }
            Some(read) => {
                let (paired_at, bad) = match (&read, read_at) {
                    (Read::Paired, Some(at)) => (float(at), 0),
                    _ => (Value::Null, bad),
                };
                sql::exec(
                    connection,
                    "UPDATE remote SET code_digest = NULL, code_expires_at = NULL, paired_at = ?, update_offset = ?, \
                     bad_codes = ? WHERE channel = 'telegram'",
                    &[paired_at, int(offset), int(bad)],
                )?;
                Ok(read)
            }
        }
    });
    match done {
        Ok(read) => Ok(read),
        Err(_) if refused => Err(Raised::Send(Failure::raised("SecretError"))),
        Err(error) => {
            if let Some(before) = chat_kept {
                before.put_back(secrets);
            }
            Err(error.into())
        }
    }
}

/// `_updates(reply)` / `telegram.readable`: the updates of a getUpdates reply, or None for one that cannot be read as
/// one; `Err` is the RecursionError of a reply nested too deep.
pub fn readable(reply: &[u8]) -> Result<Option<Vec<Map>>, ()> {
    let Some(Value::Object(found)) = &crate::courier::feed::loads_bytes(reply)? else {
        return Ok(None);
    };
    if !matches!(found.get("ok"), Some(Value::Bool(true))) {
        return Ok(None);
    }
    match found.get("result") {
        Some(Value::Array(result)) => Ok(Some(
            result
                .iter()
                .filter_map(|entry| match entry {
                    Value::Object(entry) => Some(entry.clone()),
                    _ => None,
                })
                .collect(),
        )),
        _ => Ok(None),
    }
}

fn trip_remote(runtime: &dyn Runtime) {
    if runtime.registry().get(REMOTE).is_none() {
        return;
    }
    if let Ok(states) = runtime.states()
        && states.state_of(REMOTE) != ArmingState::Off
    {
        let _ = runtime.trip(REMOTE, OffReason::BadCodes);
    }
}

/// `row[key] or 0` of a whole number the state kept.
fn or_zero(value: &Value) -> i64 {
    crate::state::py::small(value).unwrap_or(0)
}

/// `pair(runtime, secrets, opener=, clock=, sleep=)`: the bot's messages read until the one-time code arrives, it
/// expires, PAIR_SECONDS pass or BAD_CODES other codes came; the courier's exit code.
pub fn pair(
    runtime: &dyn Runtime,
    secrets: &Secrets<'_>,
    opener: &dyn Opener,
    clock: &dyn Fn() -> f64,
    sleep: &dyn Fn(f64),
) -> Result<i32, Raised> {
    loop {
        // each code is read for with the bot it was made for: a code or a bot replaced under way starts this again
        if let Some(code) = pair_one(runtime, secrets, opener, clock, sleep)? {
            return Ok(code);
        }
    }
}

/// [`pair`] for the code and the bot kept now; None where another one took its place before this one ended.
fn pair_one(
    runtime: &dyn Runtime,
    secrets: &Secrets<'_>,
    opener: &dyn Opener,
    clock: &dyn Fn() -> f64,
    sleep: &dyn Fn(f64),
) -> Result<Option<i32>, Raised> {
    let token = match keep::read(secrets, "telegram_token") {
        Ok(token) => token.unwrap_or_default(),
        Err(_) => return Ok(Some(EXIT_REFUSED)),
    };
    if !address::fits(&token, Shape::TelegramToken) {
        return Ok(Some(EXIT_REFUSED));
    }
    let row = keep::pairing(runtime.state())?;
    let start = clock();
    let Some(row) = row else {
        return Ok(Some(EXIT_REFUSED));
    };
    let digest = sql::get(&row, "code_digest").clone();
    let expires = match sql::get(&row, "code_expires_at") {
        Value::Float(at) if !matches!(digest, Value::Null) && *at > start => *at,
        _ => return Ok(Some(EXIT_REFUSED)),
    };
    let deadline = expires.min(start + PAIR_SECONDS);
    // the code's time is real time too: a clock set back does not give it more
    let began = std::time::Instant::now();
    let over = || began.elapsed().as_secs_f64() >= deadline - start;
    let mut offset = or_zero(sql::get(&row, "update_offset"));
    let ended = |offset: i64, code: i32| -> Result<Option<i32>, Raised> {
        let bad =
            keep::pairing(runtime.state())?.map_or(0, |row| or_zero(sql::get(&row, "bad_codes")));
        Ok(end_pairing(runtime, &digest, offset, bad)?.then_some(code))
    };
    let off = || {
        let states = runtime.states();
        states.is_ok_and(|states| states.state_of(CAPABILITY) == ArmingState::Off)
    };
    let was_off = off();
    while clock() < deadline && !over() {
        let wait = (deadline - clock()).clamp(1.0, PAIR_POLL) as i64;
        let url = format!(
            "{TELEGRAM_API}{token}/getUpdates?timeout={wait}&offset={}",
            offset
        );
        let reply = match http::get(&url, (wait + http::TIMEOUT) as f64, opener, http::MAX_REPLY) {
            Ok(reply) => reply,
            Err(Failure::Failed { word, status }) => {
                if outbox::REFUSING.contains(&word) && status != Some(CONFLICT) {
                    return ended(offset, EXIT_REFUSED);
                }
                // a bot that does not answer is not waited for once its code or itself was replaced
                let row = keep::pairing(runtime.state())?.unwrap_or_default();
                if !sql::py_eq(sql::get(&row, "code_digest"), &digest) {
                    return Ok(None);
                }
                sleep(2.0);
                continue;
            }
            Err(other) => return Err(Raised::Send(other)),
        };
        let updates = readable(&reply)
            .map_err(|()| Raised::Send(Failure::raised("RecursionError")))?
            .unwrap_or_default();
        if !was_off && off() {
            return ended(offset, EXIT_REFUSED);
        }
        let read_at = (!updates.is_empty()).then(clock);
        // it counts until it expires, and not after - however late the reply that brings it
        let live = read_at.is_some_and(|at| at < deadline) && !over();
        match read_codes(runtime, secrets, &token, &digest, &updates, read_at, live)? {
            Read::On(at) => offset = at,
            Read::Paired => return Ok(Some(EXIT_DONE)),
            Read::TooMany => {
                trip_remote(runtime);
                return Ok(Some(EXIT_NOT_PAIRED));
            }
            Read::NotOurs => return Ok(None),
        }
    }
    ended(offset, EXIT_NOT_PAIRED)
}
