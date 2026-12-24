# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Remote control over Telegram (telegram_remote, telegram_continue - v0.6.22, plans/v0619-design/D-remote.md): the
resident courier's long poll of the bot push_notices keeps (channels.py), obeying the one chat its pairing kept.

`run` asks Telegram for the bot's new messages (getUpdates, held open up to POLL seconds, the offset kept in the
`remote` table) for as long as telegram_remote stands on, and waits while a pairing is under way - the pairing reads the
same bot (channels.pair) and Telegram answers only one reader at a time. A message from any chat but the paired one is
ignored without an answer, and so is one older than FRESH seconds: a /pause sent while this PC was off is not obeyed
hours later. A message may also seem up to AHEAD seconds newer than this PC's clock, which is behind Telegram's.
The paired chat's text is read as one of COMMANDS and nothing else:

    /status            what the watcher is doing: running or not, recovery on or paused, how many wait
    /list              the waiting recoveries as `task N`, their public state and next check (control/remote.py)
    /cancel task N     one of them cancelled - against the list last answered, or "list again"
    /pause             recovery paused
    /continue task N   one held for the person let go on - telegram_continue only (core's release_hold)
    /recovery-on       the pause lifted - telegram_continue only

A command addressed to a bot by name (`/pause@name`, as Telegram writes them in a group) is obeyed only when the name is
this bot's own, asked of Telegram once (getMe); for another bot - or while this one's name cannot be read - it is passed
over without an answer. Anything else is answered with the list of commands it may send. No command sends to Antigravity, chats, changes a setting,
turns a feature on or off, sends now or gives attempts back (a test holds COMMANDS to the design's table); no text of a
message reaches a conversation. Answers are in the person's language, closed words, numbers and `task N` alone, sent to
the paired chat by sendMessage - the bot's token only ever in the request's path, never in a log or the journal.

The offset is kept before a message is acted on: a command is carried out at most once, and one lost to a crash is one the
person sends again. A read asks for at most UPDATES messages. What strangers send can still make a reply longer than
http.MAX_REPLY (a long message that quotes another long one, its characters escaped six bytes each), and a reply cut
there cannot be parsed: then the poller waits AFTER_FAILURE and asks for one message alone, and where that one is still
too long to read, it is passed over by its update_id - so nothing anyone sends can make the poll spin or hold the
paired chat's commands behind it. Recovery paused changes nothing
here: asking how things stand is what a paused PC is asked; it is the one way this feature sends while paused, and only
in answer to the paired chat.

`opener` is the seam a test fills; no test reaches Telegram.
"""
from __future__ import annotations

import json
import re
import time

from . import http
from .address import TELEGRAM_CHAT, TELEGRAM_TOKEN
from .channels import TELEGRAM_API
from .keep import keep_chat_name
from ..vocabulary import ArmingState

TELEGRAM = "telegram_remote"
TELEGRAM_CONTINUE = "telegram_continue"
POLL = 50                          # seconds Telegram is asked to hold one read open
IDLE = 30                          # seconds before asking again with no bot or chat kept, or a pairing under way
AFTER_REFUSAL = 60                 # ... after Telegram refused (a token it does not know)
AFTER_FAILURE = 10                 # ... after no answer, or another reader of the same bot (409: a pairing starting)
CONFLICT = 409
FRESH = 300                        # seconds a message may be old and still be obeyed
# Seconds a message may seem to come from the future: Telegram's `date` is its own clock, and a PC's clock a second
# behind it made every command look newer than now and be ignored (R1, the second advanced review of v0.6.23). FRESH is
# there so a command is not obeyed long after it was sent; a date ahead of this PC's clock can only be the two clocks
# differing, never an old command, so it is allowed as far as FRESH is the other way - a clock off by more than five
# minutes is one Windows' time service would have put right - and a date further ahead is still ignored.
AHEAD = FRESH
UPDATES = 2                        # messages one read may bring: each at most 4,096 characters
# A reply cut at http.MAX_REPLY or not Telegram's JSON (R2, the second advanced review of v0.6.23: it kept the offset
# still and the poller read it again at once, forever). Of the reports' three ways out, this one keeps every message that
# can be read: after such a reply the next read asks for one message alone, and one that alone is still too long to read
# is passed over by the first update_id in what was read - an update's own key, never a message's text, where every
# quote is escaped.
UPDATE_ID = re.compile(rb'[{,]\s*"update_id"\s*:\s*([0-9]{1,19})')
IGNORED_EVERY = 3600               # seconds between two journal lines for what other chats sent: one an hour at most
MAX_TEXT = 64                      # characters of a message read; a longer one is no command
LISTED = 20                        # rows of one /list answer: a Telegram message has a limit, and task N stays right
# Every command, with the capability that allows it. A test holds this table to the design's.
COMMANDS = {"/status": TELEGRAM, "/list": TELEGRAM, "/cancel": TELEGRAM, "/pause": TELEGRAM,
            "/continue": TELEGRAM_CONTINUE, "/recovery-on": TELEGRAM_CONTINUE}
TAKES_TASK = ("/cancel", "/continue")
CODES = ("status", "listed", "cancelled", "paused", "list_again", "ignored")


def parse(text):
    """(command, `task N` or None) of a message's text, or (None, None) for anything that is not one of COMMANDS: the
    command word (a `@bot` after it dropped), then for /cancel and /continue `task N` or `N`, then nothing more."""
    if not isinstance(text, str) or len(text) > MAX_TEXT:
        return None, None
    words = text.strip().split()
    if not words:
        return None, None
    command = words[0].split("@", 1)[0].lower()
    if command not in COMMANDS:
        return None, None
    rest = words[1:]
    if command not in TAKES_TASK:
        return (command, None) if not rest else (None, None)
    if len(rest) == 2 and rest[0].lower() == "task":
        rest = rest[1:]
    if len(rest) == 1 and rest[0].isascii() and rest[0].isdigit() and rest[0][0] != "0" and len(rest[0]) <= 4:
        return command, "task %s" % rest[0]
    return None, None


class Poller:
    """One bot read at a time, and what the paired chat last listed. `secrets`, `opener`, `layer` and `clock` are the
    seams a test fills."""

    def __init__(self, runtime, *, secrets=None, opener=None, layer=None, clock=None, locale=None):
        from ..control import remote
        self.runtime = runtime
        self._remote = remote
        self._secrets = secrets
        self._opener = opener
        self._layer = layer
        self.clock = clock or time.time
        self.locale = locale
        self.identity = None
        self.listed = None               # the snapshot of the list last answered to the paired chat - once it was sent
        self._listed_shown = None        # how many entries that list actually showed (at most LISTED)
        self._listed_owner = None        # (token, chat) that received self.listed
        self.offered = None              # (snapshot, shown) of a list being answered, until its answer is sent
        self.ignored_at = None           # when what other chats sent was last journalled
        self.name = None                 # this bot's own name, lower case, once getMe answered it
        self._name_token = None          # the bot token self.name was asked for
        self.alone = False               # the last reply could not be read: the next read asks for one message alone

    @property
    def secrets(self):
        if self._secrets is None:
            from .keep import secrets_of
            self._secrets = secrets_of(self.runtime.registry)
        return self._secrets

    @property
    def layer(self):
        if self._layer is None:
            self._layer = self._remote.control(self.runtime.paths)
        return self._layer

    def _kept(self):
        """(token, chat) push_notices' pairing kept, each checked - or None."""
        from .keep import read
        try:
            token, chat = read(self.secrets, "telegram_token"), read(self.secrets, "telegram_chat")
        except Exception:
            return None
        if not token or not chat or not TELEGRAM_TOKEN.match(token) or not TELEGRAM_CHAT.match(chat):
            return None
        return token, int(chat)

    def _pairing(self) -> bool:
        from .keep import pairing_now
        return pairing_now(self.runtime.state, self.clock())

    def _offset(self) -> int:
        from .keep import pairing
        found = (pairing(self.runtime.state) or {}).get("update_offset")
        return found if type(found) is int and found >= 0 else 0

    def _keep_offset(self, identity, stop, from_offset, offset) -> bool:
        with self.runtime.state._transaction() as connection:
            if stop is not None and stop.is_set():
                return False
            if self._kept() != identity[0]:
                return False
            row = connection.execute("SELECT * FROM remote WHERE channel = 'telegram'").fetchone()
            row = dict(row) if row is not None else {}
            expires = row.get("code_expires_at")
            pairing = bool(row.get("code_digest") and isinstance(expires, (int, float)) and expires > self.clock())
            if pairing or row.get("paired_at") != identity[1]:
                return False
            current = row.get("update_offset")
            current = current if type(current) is int and current >= 0 else 0
            if current != from_offset:
                return False
            connection.execute("INSERT INTO remote (channel, paired_at, bad_codes, update_offset) VALUES "
                               "('telegram', NULL, 0, ?) ON CONFLICT(channel) DO UPDATE SET "
                               "update_offset = excluded.update_offset", (offset,))
            return True

    def _keep_name(self, identity, stop, chat_object) -> None:
        try:
            with self.runtime.state._transaction():
                if self._same_pair(identity, stop):
                    keep_chat_name(self.secrets, chat_object)
        except Exception:
            pass

    def _clear_listed(self) -> None:
        self.listed = None
        self._listed_shown = None
        self._listed_owner = None

    def _same_pair(self, identity, stop):
        from .keep import pairing
        return (not (stop is not None and stop.is_set()) and self._kept() == identity[0]
                and not self._pairing() and (pairing(self.runtime.state) or {}).get("paired_at") == identity[1])

    def once(self, stop=None) -> int:
        """One read of the bot and every message it brought, answered; the seconds to wait before the next."""
        kept = self._kept()
        if kept is None or self._pairing():
            self.identity = None
            self._clear_listed()
            return IDLE
        from .keep import pairing
        paired_at = (pairing(self.runtime.state) or {}).get("paired_at")
        identity = (kept, paired_at)
        if self.identity != identity:
            # The task list and bot name belong to exactly one pairing.
            self.identity = identity
            self._clear_listed()
            self.name = None
            self._name_token = None
        token, chat = kept
        offset = self._offset()
        alone, self.alone = self.alone, False
        url = "%s%s/getUpdates?timeout=%d&offset=%d&limit=%d" % (TELEGRAM_API, token, POLL, offset, 1 if alone else UPDATES)
        try:
            reply = http.get(url, timeout=POLL + http.TIMEOUT, opener=self._opener)
        except http.Failed as exc:
            if exc.status == CONFLICT:
                return AFTER_FAILURE
            return AFTER_REFUSAL if exc.word in ("4xx", "tls") else AFTER_FAILURE
        if not self._same_pair(identity, stop):
            self._clear_listed()
            return 0                     # turned off while the read was held open: nothing it brought is obeyed
        found = readable(reply)
        if found is None:                # cut, or not Telegram's: never read again at once
            if alone:
                first = UPDATE_ID.search(reply) if isinstance(reply, bytes) else None
                if first is not None and int(first.group(1)) >= offset:
                    self._keep_offset(identity, stop, offset, int(first.group(1)) + 1)
            else:
                self.alone = True
            return AFTER_FAILURE
        start = offset
        # Ignore stale and duplicate updates even if Telegram returns them again.
        fresh = {}
        for update in found:
            number = update.get("update_id")
            if type(number) is int and number >= start:
                fresh.setdefault(number, update)
        if fresh:
            offset = max(fresh) + 1
        if not self._keep_offset(identity, stop, start, offset):
            self._clear_listed()
            return 0
        ignored = False
        now = self.clock()
        for _, update in sorted(fresh.items()):
            if not self._same_pair(identity, stop):
                self._clear_listed()
                return 0
            message = update.get("message") if isinstance(update.get("message"), dict) else {}
            sender = message.get("chat").get("id") if isinstance(message.get("chat"), dict) else None
            sent_at = message.get("date")
            if (type(sender) is not int or sender != chat or type(sent_at) is not int
                    or not -AHEAD <= now - sent_at <= FRESH):
                ignored = True
                continue
            self._keep_name(identity, stop, message.get("chat"))   # the card names the chat (M6): only when it changed
            if self.elsewhere(token, message.get("text")):
                continue                 # a command for another bot, in a group: not this one's to answer
            if not self._same_pair(identity, stop):
                self._clear_listed()
                return 0
            if self._listed_owner is not None and self._listed_owner != (token, chat):
                self._clear_listed()
            self.offered = None
            said = self.answer(message.get("text"))
            if not self._same_pair(identity, stop):
                self._clear_listed()
                return 0
            try:
                self.reply(token, chat, said)
            except (http.Failed, ValueError):
                continue                 # a list the person never saw is never what a later `task N` means
            if self.offered is not None:
                self.listed, self._listed_shown = self.offered
                self._listed_owner = (token, chat)
        if ignored and (self.ignored_at is None or not 0 <= now - self.ignored_at < IGNORED_EVERY):
            # One line an hour, however much strangers send: a flood must not wear the journal every capability shares.
            self.ignored_at = now
            self.runtime.state.counted(TELEGRAM, "ignored")
        return AFTER_FAILURE if found and offset == start else 0   # updates that moved nothing: never read again at once

    def own_name(self, token):
        """This bot's name (getMe), lower case - asked once per bot and kept - or None where it cannot be read."""
        if self.name is None or self._name_token != token:
            self.name = None
            self._name_token = token
            try:
                found = json.loads(http.get("%s%s/getMe" % (TELEGRAM_API, token), opener=self._opener).decode("utf-8"))
                name = found.get("result", {}).get("username") if found.get("ok") is True else None
            except (http.Failed, ValueError, UnicodeDecodeError, AttributeError):
                return None
            self.name = name.lower() if isinstance(name, str) and name else None
        return self.name

    def elsewhere(self, token, text) -> bool:
        """Whether `text` is a command addressed by name to another bot (or to a name this one cannot confirm)."""
        if not isinstance(text, str) or not text.strip().startswith("/"):
            return False
        first = text.strip().split()[0]
        if "@" not in first:
            return False
        return first.split("@", 1)[1].lower() != self.own_name(token)

    def reply(self, token, chat, text) -> str:
        """The paired chat answered (sendMessage): a Telegram message, never anything to Antigravity."""
        body = json.dumps({"chat_id": chat, "text": text, "disable_web_page_preview": True},
                          ensure_ascii=False).encode("utf-8")
        return http.post("%s%s/sendMessage" % (TELEGRAM_API, token), body, {"Content-Type": "application/json"},
                         opener=self._opener)

    # ---------------------------------------------------------------------------- the commands
    def word(self, key, fallback, **fields) -> str:
        from ..statement import CATALOGS
        return CATALOGS.text(key, self.locale, **fields) or fallback.format(**fields)

    def allowed(self, capability) -> bool:
        try:
            return self.runtime.states(fresh=True).get(capability) == ArmingState.ARMED
        except Exception:
            return False

    def help(self) -> str:
        names = [name for name, capability in COMMANDS.items() if self.allowed(capability)]
        return self.word("page.remote.answer.help", "Commands: {commands}", commands=", ".join(names))

    def answer(self, text) -> str:
        """What the paired chat is answered for `text` - and, for an allowed command, it carried out."""
        command, alias = parse(text)
        if command is None:
            return self.help()
        capability = COMMANDS[command]
        if not self.allowed(TELEGRAM) or not self.allowed(capability):
            return self.word("page.remote.answer.not_allowed", "That command is not turned on.")
        try:
            if command == "/status":
                self.runtime.state.counted(TELEGRAM, "status")
                return self.status()
            if command == "/list":
                self.runtime.state.counted(TELEGRAM, "listed")
                return self.list()
            if command == "/pause":
                self._remote.pause(self.layer)
                self.runtime.state.counted(TELEGRAM, "paused")
                return self.word("page.remote.answer.paused", "Recovery is paused.")
            if command == "/recovery-on":
                self._remote.lift_pause(self.layer)
                self.runtime.state.counted(TELEGRAM_CONTINUE, "pause_lifted")
                return self.word("page.remote.answer.pause_lifted", "Recovery is on again.")
            return self.by_task(command, alias)
        except self._remote.Stale:
            self.runtime.state.counted(TELEGRAM, "list_again")
            return self.word("page.remote.answer.list_again", "The list has changed. Send /list again.")
        except Exception:
            return self.word("page.remote.answer.refused", "That could not be done.")

    def by_task(self, command, alias) -> str:
        number = alias.split(" ", 1)[1]
        if self._listed_shown is not None and int(number) > self._listed_shown:
            self._remote.resolve(self.layer, alias, self.listed)
            raise ValueError("not_shown")
        if command == "/cancel":
            self._remote.cancel(self.layer, alias, self.listed)
            self.runtime.state.counted(TELEGRAM, "cancelled")
            return self.word("page.remote.answer.cancelled", "task {n} is cancelled.", n=number)
        self._remote.release(self.layer, alias, self.listed)
        self.runtime.state.counted(TELEGRAM_CONTINUE, "continued")
        return self.word("page.remote.answer.continued", "task {n} goes on. Nothing is sent until every check passes.",
                         n=number)

    def status(self) -> str:
        document = self._remote.status_document(self.layer, self.clock())
        return self.word("page.remote.answer.status", "Watcher {watcher}, recovery {recovery}, {n} waiting.",
                         watcher=self.word("page.remote.word." + document["watcher"], document["watcher"]),
                         recovery=self.word("page.remote.word." + document["recovery"], document["recovery"]),
                         n=document["pending"])

    def list(self) -> str:
        found = self._remote.pending(self.layer)
        if not found["pending"]:
            self.offered = (found["snapshot"], 0)
            return self.word("page.remote.answer.list_none", "Nothing waits.")
        lines = []
        for row in found["pending"][:LISTED]:
            at = row["next_check_at"]
            lines.append(self.word("page.remote.answer.list_item", "{task}: {state}, next check {at}",
                                   task=row["task"], state=self._state_word(row["state"]),
                                   at=time.strftime("%H:%M", time.localtime(at)) if at else "-"))
        self.offered = (found["snapshot"], len(lines))
        return "\n".join(lines)

    def _state_word(self, code) -> str:
        """A public state code in the person's language, core's word for it, else the code: closed either way."""
        from antigravity_auto_resume import l10n
        try:
            said = l10n.text("code." + code, self.locale or l10n.current())
        except Exception:
            return code
        return said if isinstance(said, str) and said and said != "code." + code else code


def readable(reply):
    """The updates of a getUpdates reply, a list of dicts - or None for a reply that cannot be read as one (cut, or not
    Telegram's JSON)."""
    try:
        found = json.loads(reply.decode("utf-8"))
    except (ValueError, UnicodeDecodeError, AttributeError):
        return None
    result = found.get("result") if isinstance(found, dict) and found.get("ok") is True else None
    return [entry for entry in result if isinstance(entry, dict)] if isinstance(result, list) else None


def updates(reply) -> list:
    """The updates of a getUpdates reply: a list of dicts, or empty for anything else."""
    return readable(reply) or []


def run(runtime, stop, **seams) -> None:
    """Read the bot until `stop` is set."""
    poller = Poller(runtime, **seams)
    while not stop.is_set():
        try:
            wait = poller.once(stop)
        except Exception:
            wait = AFTER_FAILURE
        if wait:
            stop.wait(wait)
