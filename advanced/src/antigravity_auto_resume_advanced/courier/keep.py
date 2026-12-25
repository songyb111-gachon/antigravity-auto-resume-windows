# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""What the courier keeps, and where - with no network: push_notices' secrets in Windows Credential Manager, and
Telegram's one-time pairing in the `remote` table. The Dashboard's service reads and writes these (control/courier.py)
without loading any code that sends.

Secrets (credentials.py: AntigravityAutoResume/advanced/push_notices/<name>, SECRETS): the ntfy topic's address, the
webhook's address and its optional bearer token, the Telegram bot's token and the paired chat, and the e-mail
channel's settings as one JSON blob of at most 2,560 bytes. None of them is kept anywhere else - not advanced.sqlite,
settings, a log, the journal, diagnostics or a golden - and none is ever answered to the Dashboard: it is told only
which are saved. One beside them is no secret and is answered (v0.6.22, the reachability audit's M6): the paired chat's
name - its title, or its @username - as Telegram gave it with the code, or later with a message from that chat
(`keep_chat_name`), so the cards can say which chat is paired. Never a word a message said.

The pairing: the Dashboard shows a code of six digits and keeps only its SHA-256 digest and when it expires
(PAIR_SECONDS) - `begin_pairing`; a courier run with `--pair` keeps the chat whose message is that code
(channels.pair).
"""
from __future__ import annotations

import hashlib
import re

CAPABILITY = "push_notices"
CHAT_NAME = "telegram_chat_name"
MAX_CHAT_NAME = 64                  # characters of a chat's name the card shows
SECRETS = ("ntfy_url", "webhook_url", "webhook_token", "telegram_token", "telegram_chat", CHAT_NAME, "smtp")
# What each channel keeps, and what it must have kept to send (the webhook's token is optional).
CHANNEL_SECRETS = {"ntfy": ("ntfy_url",), "webhook": ("webhook_url", "webhook_token"),
                   "telegram": ("telegram_token", "telegram_chat", CHAT_NAME), "email": ("smtp",)}
NEEDED = {"ntfy": ("ntfy_url",), "webhook": ("webhook_url",), "telegram": ("telegram_token", "telegram_chat"),
          "email": ("smtp",)}
PAIR_SECONDS = 120
BAD_CODES = 5
CODE = re.compile(r"[0-9]{6}\Z")


class NotSaved(Exception):
    """The channel's address or secret is not in Credential Manager."""


def secrets_of(registry):
    """push_notices' secrets, kept in Windows Credential Manager (credentials.py)."""
    from ..credentials import Secrets
    return Secrets(registry)


def read(secrets, name):
    found = secrets.read(CAPABILITY, name)
    return found if isinstance(found, str) and found else None


def saved(secrets, channel) -> bool:
    """Whether everything `channel` needs to send is kept. False where Credential Manager cannot be read."""
    try:
        return all(read(secrets, name) is not None for name in NEEDED[channel])
    except Exception:
        return False


def chat_label(chat):
    """A Telegram chat object's name for the card: its title (a group's, a channel's) or its @username, as Telegram
    gave it - control characters taken out, at most MAX_CHAT_NAME characters - or None where it has neither."""
    if not isinstance(chat, dict):
        return None
    title, user = chat.get("title"), chat.get("username")
    found = title if isinstance(title, str) and title.strip() else "@" + user if isinstance(user, str) and user else None
    if found is None:
        return None
    found = "".join(c for c in found if c.isprintable()).strip()[:MAX_CHAT_NAME]
    return found or None


def chat_name(secrets):
    """The paired chat's name as kept (CHAT_NAME), or None."""
    return read(secrets, CHAT_NAME)


def keep_chat_name(secrets, chat) -> bool:
    """`chat`'s name kept, where it has one and it is not the one kept already - written only when it changed. Whether
    it was written; never fatal."""
    label = chat_label(chat)
    try:
        if label is None or chat_name(secrets) == label:
            return False
        secrets.write(CAPABILITY, CHAT_NAME, label)
        return True
    except Exception:
        return False


class Before:
    """What a channel's entries held before a change, to put back where it cannot be finished."""

    def __init__(self, main, own):
        self.main = main
        self.own = own

    def put_back(self, secrets) -> None:
        """The entries as they were - the main one out first and in last: where one of its own cannot be put back
        the channel reads as not saved, never mixed."""
        try:
            secrets.delete(CAPABILITY, self.main[0])
        except Exception:
            return
        for name, value in [*self.own, self.main]:
            try:
                if value is not None:
                    secrets.write(CAPABILITY, name, value)
                else:
                    secrets.delete(CAPABILITY, name)
            except Exception:
                if name != CHAT_NAME:
                    return


def _secret_kept(secrets, name, value) -> None:
    if value is not None:
        secrets.write(CAPABILITY, name, value)


def _taken_out(secrets, main, own) -> Before:
    """A channel's main entry and its own entries taken out, the main one first; pre-writes existing entries so an
    unwritable Credential Manager fails before anything is removed."""
    def kept(name):
        try:
            return read(secrets, name)
        except Exception:
            return None
    before = Before((main, kept(main)), [(name, kept(name)) for name in own])
    for name, value in [*before.own, before.main]:
        if name != CHAT_NAME:
            _secret_kept(secrets, name, value)
    try:
        for name, _ in [before.main, *before.own]:
            secrets.delete(CAPABILITY, name)
    except Exception:
        before.put_back(secrets)
        raise
    return before


def change(secrets, main, own) -> Before:
    """Change `main` = (name, value) with `own` = [(name, value_or_None), ...] atomically: main out first, in last."""
    before = _taken_out(secrets, main[0], [name for name, _ in own])
    for name, value in [*own, main]:
        if value is not None:
            try:
                secrets.write(CAPABILITY, name, value)
            except Exception:
                before.put_back(secrets)
                raise
    return before


def _alone(state, make):
    """Run `make()` under the state's single-writer lock so two saves never interleave Credential Manager writes."""
    with state._transaction():
        return make()


def change_webhook(state, secrets, url, token) -> None:
    """Save the webhook address and optional bearer token together, or neither."""
    _alone(state, lambda: change(secrets, ("webhook_url", url), [("webhook_token", token)]))


def _row_back(connection, row, only="1", also=()) -> None:
    values = [row.get(name) for name in ("paired_at", "bad_codes", "update_offset", "code_digest", "code_expires_at")]
    if only == "1":
        connection.execute(
            "INSERT OR REPLACE INTO remote (channel, paired_at, bad_codes, update_offset, code_digest, "
            "code_expires_at) VALUES ('telegram', ?, ?, ?, ?, ?)", tuple(values))
        return
    connection.execute(
        "UPDATE remote SET paired_at = ?, bad_codes = ?, update_offset = ?, code_digest = ?, code_expires_at = ? "
        "WHERE channel = 'telegram' AND %s" % only, tuple(values) + tuple(also))


def change_bot(state, secrets, token) -> None:
    """Replace the Telegram bot token together with its chat, chat name, offset and any pairing under way."""
    before = None
    row = None
    with state._transaction() as connection:
        found = connection.execute("SELECT * FROM remote WHERE channel = 'telegram'").fetchone()
        row = dict(found) if found is not None else None
        connection.execute("DELETE FROM remote WHERE channel = 'telegram'")
        before = _taken_out(secrets, "telegram_token", ("telegram_chat", CHAT_NAME))
    try:
        _alone(state, lambda: secrets.write(CAPABILITY, "telegram_token", token))
    except Exception:
        if row is not None:
            try:
                with state._transaction() as connection:
                    _row_back(connection, row)
            except Exception:
                pass
        if before is not None:
            before.put_back(secrets)
        raise


def unreadable():
    """What a secret that Credential Manager will not give raises (credentials.SecretError)."""
    from ..credentials import SecretError
    return SecretError


def forget(state, secrets, channel) -> None:
    """Delete a channel's secrets serialized against concurrent saves, falling back if the state is unavailable."""
    def out():
        for name in CHANNEL_SECRETS[channel]:
            secrets.delete(CAPABILITY, name)
    try:
        _alone(state, out)
    except Exception as exc:
        from ..credentials import SecretError
        if isinstance(exc, SecretError):
            raise
        out()


def digest(code) -> str:
    return hashlib.sha256(str(code).encode("ascii")).hexdigest()


def begin_pairing(state, code, now) -> None:
    """Keep the digest of the one-time `code` and when it expires (`remote`, channel telegram)."""
    if not isinstance(code, str) or not CODE.match(code):
        raise ValueError("code")
    with state._transaction() as connection:
        connection.execute("INSERT INTO remote (channel, paired_at, bad_codes, update_offset, code_digest, "
                           "code_expires_at) VALUES ('telegram', NULL, 0, NULL, ?, ?) ON CONFLICT(channel) DO UPDATE "
                           "SET paired_at = NULL, bad_codes = 0, code_digest = excluded.code_digest, "
                           "code_expires_at = excluded.code_expires_at", (digest(code), float(now + PAIR_SECONDS)))


def undo_pairing(state, code, before=None) -> None:
    """Revert a pairing whose courier could not start, keeping any newer update_offset or replacement code."""
    code_digest = digest(code)
    with state._transaction() as connection:
        if before is not None:
            now_row = connection.execute("SELECT update_offset FROM remote WHERE channel = 'telegram'").fetchone()
            restored = dict(before)
            if now_row is not None:
                restored["update_offset"] = now_row["update_offset"]
            _row_back(connection, restored, "code_digest = ?", (code_digest,))
        else:
            connection.execute("UPDATE remote SET code_digest = NULL, code_expires_at = NULL "
                               "WHERE channel = 'telegram' AND code_digest = ?", (code_digest,))


def reset_pairing(state) -> bool:
    """A different bot has its own update sequence; discard the previous bot's unfinished pairing and offset."""
    try:
        with state._transaction() as connection:
            connection.execute("DELETE FROM remote WHERE channel = 'telegram'")
    except Exception:
        return False
    return True


def pairing_now(state, now) -> bool:
    """Whether a one-time pairing code is live at `now`."""
    try:
        row = pairing(state) or {}
    except Exception:
        return False
    expires = row.get("code_expires_at")
    return bool(row.get("code_digest") and isinstance(expires, (int, float)) and expires > now)


def pairing(state):
    """The `remote` row of telegram as a dict, or None."""
    with state._read() as connection:
        if connection is None:
            return None
        row = connection.execute("SELECT * FROM remote WHERE channel = 'telegram'").fetchone()
    return dict(row) if row is not None else None
