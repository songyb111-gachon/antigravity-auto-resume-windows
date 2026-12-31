//! `courier/keep.py` (seat S7.3b): what the courier keeps, and where - with no network: push_notices' secrets in Windows
//! Credential Manager (through `crate::credentials`), and Telegram's one-time pairing in the `remote` table.
//!
//! Secrets: the ntfy topic's address, the webhook's address and its optional bearer token, the Telegram bot's token and
//! the paired chat, and the e-mail channel's settings as one JSON blob. None is kept anywhere else and none is ever
//! answered to the Dashboard. One beside them is no secret: the paired chat's name as Telegram gave it.
//!
//! The pairing: the Dashboard shows a code of six digits and keeps only its SHA-256 digest and when it expires
//! ([`PAIR_SECONDS`]); a courier run with `--pair` keeps the chat whose message is that code (`channels::pair`).

use car_machine::json::Value;

use crate::credentials::{SecretError, Secrets};
use crate::state::sql::{self, Row, float, string};
use crate::state::{AdvancedState, Error, Result};

pub const CAPABILITY: &str = "push_notices";
pub const CHAT_NAME: &str = "telegram_chat_name";
/// Characters of a chat's name the card shows.
pub const MAX_CHAT_NAME: usize = 64;
pub const SECRETS: [&str; 7] = [
    "ntfy_url",
    "webhook_url",
    "webhook_token",
    "telegram_token",
    "telegram_chat",
    CHAT_NAME,
    "smtp",
];
pub const PAIR_SECONDS: f64 = 120.0;
pub const BAD_CODES: i64 = 5;

/// `CHANNEL_SECRETS[channel]`: what each channel keeps.
pub fn channel_secrets(channel: &str) -> &'static [&'static str] {
    match channel {
        "ntfy" => &["ntfy_url"],
        "webhook" => &["webhook_url", "webhook_token"],
        "telegram" => &["telegram_token", "telegram_chat", CHAT_NAME],
        "email" => &["smtp"],
        _ => &[],
    }
}

/// `NEEDED[channel]`: what it must have kept to send; None for a channel that is not one (Python's KeyError).
pub fn needed(channel: &str) -> Option<&'static [&'static str]> {
    match channel {
        "ntfy" => Some(&["ntfy_url"]),
        "webhook" => Some(&["webhook_url"]),
        "telegram" => Some(&["telegram_token", "telegram_chat"]),
        "email" => Some(&["smtp"]),
        _ => None,
    }
}

/// `CODE.match(text)`: `[0-9]{6}\Z`.
pub fn is_code(text: &str) -> bool {
    text.len() == 6 && text.bytes().all(|b| b.is_ascii_digit())
}

/// `NotSaved`: the channel's address or secret is not in Credential Manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotSaved;

/// `read(secrets, name)`: the secret, where it is a non-empty text.
pub fn read(secrets: &Secrets<'_>, name: &str) -> std::result::Result<Option<String>, SecretError> {
    Ok(secrets
        .read(CAPABILITY, &string(name))?
        .filter(|found| !found.is_empty()))
}

/// `saved(secrets, channel)`: whether everything `channel` needs to send is kept; False where it cannot be read.
pub fn saved(secrets: &Secrets<'_>, channel: &str) -> bool {
    let Some(names) = needed(channel) else {
        return false;
    };
    names
        .iter()
        .all(|name| matches!(read(secrets, name), Ok(Some(_))))
}

/// `chat_label(chat)`: a Telegram chat object's name for the card - its title or its @username, control characters
/// taken out, at most MAX_CHAT_NAME characters - or None.
pub fn chat_label(chat: &Value) -> Option<String> {
    let Value::Object(chat) = chat else {
        return None;
    };
    let text = |key: &str| match chat.get(key) {
        Some(Value::Str(found)) => Some(found.clone()),
        _ => None,
    };
    let title = text("title").filter(|title| {
        let points: String = title
            .code_points()
            .map(|point| char::from_u32(point).unwrap_or('\u{FFFD}'))
            .collect();
        !car_machine::pytext::strip(&points).is_empty()
    });
    let found = match title {
        Some(title) => title,
        None => {
            let user = text("username").filter(|user| !user.is_empty())?;
            let mut made = car_machine::json::Str::new("@").as_bytes().to_vec();
            made.extend_from_slice(user.as_bytes());
            car_machine::json::Str::from_surrogatepass(made)?
        }
    };
    let kept: String = found
        .code_points()
        .filter(|point| car_codex::labels::is_printable(*point))
        .filter_map(char::from_u32)
        .collect();
    let cut: String = car_machine::pytext::strip(&kept)
        .chars()
        .take(MAX_CHAT_NAME)
        .collect();
    if cut.is_empty() { None } else { Some(cut) }
}

/// `chat_name(secrets)`: the paired chat's name as kept, or None.
pub fn chat_name(secrets: &Secrets<'_>) -> std::result::Result<Option<String>, SecretError> {
    read(secrets, CHAT_NAME)
}

/// `keep_chat_name(secrets, chat)`: `chat`'s name kept where it has one and it is not the one kept already; whether
/// it was written. Never fatal.
pub fn keep_chat_name(secrets: &Secrets<'_>, chat: &Value) -> bool {
    let Some(label) = chat_label(chat) else {
        return false;
    };
    match chat_name(secrets) {
        Ok(Some(kept)) if kept == label => false,
        Ok(_) => secrets
            .write(CAPABILITY, &string(CHAT_NAME), &Value::from(label))
            .is_ok(),
        Err(_) => false,
    }
}

/// What a channel's entries held before a change, to put back where it cannot be finished.
pub struct Before {
    main: (&'static str, Option<String>),
    own: Vec<(&'static str, Option<String>)>,
}

impl Before {
    /// The entries as they were - the main one out first and in last, as in every change: where one of its own cannot
    /// be put back the channel reads as not saved, and never sends to an address without the token it was saved with.
    pub fn put_back(&self, secrets: &Secrets<'_>) {
        if secrets.delete(CAPABILITY, &string(self.main.0)).is_err() {
            return;
        }
        for (name, value) in self.own.iter().chain([&self.main]) {
            let done = match value {
                Some(_) => written(secrets, name, value),
                None => secrets.delete(CAPABILITY, &string(name)).map(|_| ()),
            };
            if done.is_err() && *name != CHAT_NAME {
                return;
            }
        }
    }
}

/// `value` written as `name`; nothing where there is none.
fn written(
    secrets: &Secrets<'_>,
    name: &str,
    value: &Option<String>,
) -> std::result::Result<(), SecretError> {
    match value {
        Some(value) => secrets.write(CAPABILITY, &string(name), &Value::from(value.as_str())),
        None => Ok(()),
    }
}

/// A channel's main entry and the entries that belong to it alone taken out, the main one first; answers what they
/// held. What is kept is written over itself before: a Credential Manager that takes no writes is met while everything
/// is still there, not when there is nothing left to put back.
fn taken_out(
    secrets: &Secrets<'_>,
    main: &'static str,
    own: impl Iterator<Item = &'static str>,
) -> std::result::Result<Before, SecretError> {
    // an entry that cannot be read is not put back; the change itself says whether it can be written
    let kept = |name| (name, read(secrets, name).unwrap_or(None));
    let before = Before {
        main: kept(main),
        own: own.map(kept).collect(),
    };
    for (name, value) in before.own.iter().chain([&before.main]) {
        // a chat's name is shown and nothing else: no change waits for it
        if *name != CHAT_NAME {
            written(secrets, name, value)?;
        }
    }
    let out = [&before.main].into_iter().chain(&before.own);
    match out
        .map(|(name, _)| secrets.delete(CAPABILITY, &string(name)))
        .collect::<std::result::Result<Vec<_>, _>>()
    {
        Ok(_) => Ok(before),
        Err(error) => {
            before.put_back(secrets);
            Err(error)
        }
    }
}

/// A channel's main entry (its address, its bot's token, its chat) changed together with the entries that belong to it
/// alone (`own`: the address's bearer token, the bot's chat, the chat's name; None takes one out). The main entry is
/// out before anything else changes and in after everything else has, so wherever this stops the channel is not saved,
/// or saved whole; and what was kept before is put back. Answers what that was, for a caller whose own next step may
/// fail. Two of these at once are held apart by the state's one writer ([`change_webhook`], [`change_bot`]).
pub fn change(
    secrets: &Secrets<'_>,
    main: (&'static str, &str),
    own: &[(&'static str, Option<&str>)],
) -> std::result::Result<Before, SecretError> {
    let before = taken_out(secrets, main.0, own.iter().map(|(name, _)| *name))?;
    let entries = own.iter().copied().chain([(main.0, Some(main.1))]);
    for (name, value) in entries {
        if let Some(value) = value
            && let Err(error) = secrets.write(CAPABILITY, &string(name), &Value::from(value))
        {
            before.put_back(secrets);
            return Err(error);
        }
    }
    Ok(before)
}

/// Why a channel could not be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unchanged {
    Secret,
    State,
}

/// `make` run while no other process changes what is kept: Credential Manager has no lock, the advanced state one
/// writer at a time.
fn alone<T>(
    state: &AdvancedState,
    make: impl FnOnce() -> std::result::Result<T, SecretError>,
) -> std::result::Result<T, Unchanged> {
    let mut made = None;
    let _ = state.writing(|_| {
        made = Some(make());
        Ok(())
    });
    match made {
        Some(made) => made.map_err(|_| Unchanged::Secret),
        None => Err(Unchanged::State),
    }
}

/// The webhook's address and its token (None where it has none) kept, both or neither.
pub fn change_webhook(
    state: &AdvancedState,
    secrets: &Secrets<'_>,
    url: &str,
    token: Option<&str>,
) -> std::result::Result<(), Unchanged> {
    let own = [("webhook_token", token)];
    alone(state, || change(secrets, ("webhook_url", url), &own)).map(|_| ())
}

/// Another bot's `token` kept: the chat and its name were the old bot's, and so were the place in its messages
/// (`update_offset`) and a pairing under way - all of them go with it, or none does. The old bot is out, and its place
/// and pairing gone with it for good, before the new one is in: a Dashboard that ends between the two leaves no bot,
/// never one beside another's place.
pub fn change_bot(
    state: &AdvancedState,
    secrets: &Secrets<'_>,
    token: &str,
) -> std::result::Result<(), Unchanged> {
    let mut row = None;
    let mut out = None;
    let reset = state.writing(|connection| {
        row = pairing_in(connection)?;
        sql::exec(
            connection,
            "UPDATE remote SET paired_at = NULL, bad_codes = 0, update_offset = NULL, code_digest = NULL, \
             code_expires_at = NULL WHERE channel = 'telegram'",
            &[],
        )?;
        let own = ["telegram_chat", CHAT_NAME];
        let taken = taken_out(secrets, "telegram_token", own.into_iter());
        let done = taken.is_ok();
        out = Some(taken);
        match done {
            true => Ok(()),
            false => Err(Error::state("the bot could not be taken out")),
        }
    });
    let before = match (reset, out) {
        (_, Some(Err(_))) => return Err(Unchanged::Secret),
        (Ok(()), Some(Ok(before))) => before,
        (_, out) => {
            if let Some(Ok(before)) = out {
                before.put_back(secrets);
            }
            return Err(Unchanged::State);
        }
    };
    let name = string("telegram_token");
    let written = alone(state, || {
        secrets.write(CAPABILITY, &name, &Value::from(token))
    });
    if written.is_err() {
        // the place first: the bot is not in again before it
        if let Some(row) = &row {
            let _ = state.writing(|connection| row_back(connection, row, "1", &[]));
        }
        before.put_back(secrets);
    }
    written
}

/// A channel's entries taken out of Credential Manager, in the turn of whoever else changes them - and where the state
/// takes no writes all the same.
pub fn forget(
    state: &AdvancedState,
    secrets: &Secrets<'_>,
    channel: &str,
) -> std::result::Result<(), SecretError> {
    let out = || {
        channel_secrets(channel).iter().try_for_each(|name| {
            secrets.delete(CAPABILITY, &string(name))?;
            Ok(())
        })
    };
    match alone(state, out) {
        Ok(()) => Ok(()),
        Err(_) => out(),
    }
}

/// `digest(code)`: the SHA-256 of the code's ASCII, in hex.
pub fn digest(code: &str) -> String {
    car_machine::hash::hex(&car_machine::hash::sha256(code.as_bytes()))
}

/// `begin_pairing(state, code, now)`: the digest of the one-time `code` kept, and when it expires.
pub fn begin_pairing(state: &AdvancedState, code: &Value, now: f64) -> Result<()> {
    let code = match code {
        Value::Str(text) => text.as_str().filter(|text| is_code(text)),
        _ => None,
    };
    let Some(code) = code else {
        return Err(Error::python("ValueError", "code"));
    };
    let made = digest(code);
    state.writing(|connection| {
        sql::exec(
            connection,
            "INSERT INTO remote (channel, paired_at, bad_codes, update_offset, code_digest, code_expires_at) \
             VALUES ('telegram', NULL, 0, NULL, ?, ?) ON CONFLICT(channel) DO UPDATE SET paired_at = NULL, \
             bad_codes = 0, code_digest = excluded.code_digest, code_expires_at = excluded.code_expires_at",
            &[string(&made), float(now + PAIR_SECONDS)],
        )?;
        Ok(())
    })
}

/// `pairing(state)`: the `remote` row of telegram, or None.
pub fn pairing(state: &AdvancedState) -> Result<Option<Row>> {
    state.read(|connection| match connection {
        None => Ok(None),
        Some(connection) => pairing_in(connection),
    })
}

/// Whether a one-time code is under way at `now`.
pub fn pairing_now(state: &AdvancedState, now: f64) -> bool {
    let row = pairing(state).ok().flatten().unwrap_or_default();
    car_machine::pyval::truthy(sql::get(&row, "code_digest"))
        && crate::state::py::as_f64(sql::get(&row, "code_expires_at")).unwrap_or(0.0) > now
}

/// [`pairing`] inside a transaction that goes on to change it.
pub(crate) fn pairing_in(connection: &rusqlite::Connection) -> Result<Option<Row>> {
    sql::one(
        connection,
        "SELECT * FROM remote WHERE channel = 'telegram'",
        &[],
    )
}

/// The telegram row as `row` had it, the place in the messages too, where `only` (SQL, with `also` for its places) holds.
fn row_back(
    connection: &rusqlite::Connection,
    row: &Row,
    only: &str,
    also: &[Value],
) -> Result<()> {
    let names = [
        "paired_at",
        "bad_codes",
        "update_offset",
        "code_digest",
        "code_expires_at",
    ];
    let mut values: Vec<Value> = names.map(|name| sql::get(row, name).clone()).to_vec();
    values.extend_from_slice(also);
    sql::exec(
        connection,
        &format!(
            "UPDATE remote SET paired_at = ?, bad_codes = ?, update_offset = ?, code_digest = ?, code_expires_at = ? \
             WHERE channel = 'telegram' AND {only}"
        ),
        &values,
    )?;
    Ok(())
}

/// The pairing of `code` taken back - no courier listens for it - and what stood before it put back; nothing where
/// another code took its place meanwhile.
pub fn undo_pairing(state: &AdvancedState, code: &str, before: Option<&Row>) -> Result<()> {
    let digest = string(&digest(code));
    state.writing(|connection| match before {
        Some(row) => {
            // but not the place in the messages: that only ever goes on
            let mut row = row.clone();
            let now = pairing_in(connection)?.unwrap_or_default();
            row.insert(
                "update_offset".into(),
                sql::get(&now, "update_offset").clone(),
            );
            row_back(connection, &row, "code_digest = ?", &[digest])
        }
        None => sql::exec(
            connection,
            "UPDATE remote SET code_digest = NULL, code_expires_at = NULL \
             WHERE channel = 'telegram' AND code_digest = ?",
            &[digest],
        )
        .map(|_| ()),
    })
}
