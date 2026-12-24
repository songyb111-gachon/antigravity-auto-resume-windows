# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The one module core imports from this package: the interface it was written for, and its plug.

`antigravity_auto_resume/edition.py` imports this, takes the plug only when PLUG_API is the number
core was built with, and calls `create` once for each home. Anything that goes wrong on the way
leaves the installation running as the standard edition, with a badge that says so.

Every hook hands its question to the runtime (runtime.py), which asks the registry's
capabilities in the state each one is in; the claim ledger (P11) and the surfaces (P10) are the
plug's own. Nothing is opened, read or written until a hook needs it, and with no capability on
every decision point answers as NULL does.
"""
from __future__ import annotations

from antigravity_auto_resume.domain.plug import DEFER, Edition, Plug, Point, Surface

# Written out rather than read from core. The check is whether this package was written for the
# core beside it, and a number taken from that core would agree with any core at all.
PLUG_API = 9


class AdvancedPlug(Plug):
    """The advanced edition's plug.

    Every capability is off until a person turns it on, and while none is on every decision
    answers as NULL does: an advanced installation with nothing on is the standard one
    (advanced/tests/test_advanced_package.py holds that at every point). What it adds is on its
    surfaces: the Dashboard's bridge commands and a model's MCP tools, which list the
    capabilities and turn them off."""
    __slots__ = ("paths", "_options", "_runtime", "_desktop")
    edition = Edition.ADVANCED
    badge = "Advanced"

    def __init__(self, paths, *, desktop=None, **options):
        self.paths = paths
        self._desktop = ('registry' not in options) if desktop is None else desktop
        self._options = options
        self._runtime = None

    @property
    def runtime(self):
        if self._runtime is None:
            from .runtime import Runtime, create_runtime
            self._runtime = (create_runtime(self.paths, **self._options) if self._desktop
                             else Runtime(self.paths, desktop=False, **self._options))
        return self._runtime

    def records(self, view):
        return self.runtime.records(view)

    def gate(self, name, record, facts):
        return self.runtime.ask(Point.GATES, name, record, facts)

    def text(self, record, text):
        return self.runtime.ask(Point.TEXT, record, text)

    def sender(self, record, backend):
        return self.runtime.ask(Point.SENDER, record, backend)

    def outcome(self, record, outcome):
        return self.runtime.ask(Point.OUTCOME, record, outcome)

    def schedule(self, record, due):
        return self.runtime.ask(Point.SCHEDULE, record, due)

    def tick(self, view):
        return self.runtime.tick(view)

    def resident(self, view):
        """P22 (v0.6.22): while recovery is paused, the residents that declare they send nothing (runtime.py)."""
        return self.runtime.resident(view)

    def model(self, record):
        """P23: explicit model choice for a continuation (pool_switch), or DEFER."""
        return self.runtime.ask(Point.MODEL, record)

    def start_route(self, request):
        return self.runtime.start_route(request)

    def start_held(self):
        """Why the start route just asked named none (core's Plug.start_held, runtime.Runtime.start_held)."""
        return self.runtime.start_held()

    def surface(self, name, facts):
        from . import surfaces
        return surfaces.answer(self.runtime, name, facts)

    def claim_ledger(self, connection, record, now, carried):
        return self.runtime.claim(connection, record, now, carried)

    def partition(self, records):
        return self.runtime.partition(records)

    def supervise(self, facts):
        # v0.6.23 (python_choice): which Python the watcher runs under; reads nothing where no choice was made.
        if isinstance(facts, dict) and facts.get("phase") in ("runtime", "runtime_failed"):
            from .control import pythons
            return pythons.supervised(self.runtime, facts)
        return self.runtime.supervise(facts)

    def supervise_held(self):
        """Why the start question just named no supervisor (core's Plug.supervise_held, runtime.Runtime.supervise_held)."""
        return self.runtime.supervise_held()

    def moved(self, record, state):
        return self.runtime.moved(record, state)

    def notice(self, facts):
        """P20 (v0.6.20): a notice core raised, told to push_notices (engine/push.py) - only while the plug wants it, as
        core's Guarded.notice asks first; its answer is not read."""
        return self.runtime.ask(Point.NOTICE, facts)

    def power(self, facts):
        """P21 (v0.6.20, Discussion #57): how the tasks a person armed the power action for stand - power_after_tasks'
        word (engine/powertasks.py), or NULL's DEFER."""
        return self.runtime.ask(Point.POWER, facts)

    def delivery(self, record):
        return self.runtime.ask(Point.DELIVERY, record)

    def unloaded(self, record):
        return self.runtime.ask(Point.UNLOADED, record)

    def admission(self, failure):
        return self.runtime.ask(Point.ADMISSION, failure)

    def source_for_home(self, desktop_home, key):
        if self._desktop:
            from .engine.cli_sessions import source_for
            return source_for(desktop_home, key)
        return None

    def extra_homes(self, desktop_home, backend, kinds, existing):
        if not self._desktop:
            return ()
        if getattr(self.runtime, "_unreadable", False):
            return None
        if not (kinds or existing):
            return ()
        from .engine.cli_sessions import adapters
        return adapters(desktop_home, backend, kinds, existing, self.runtime)

    def sessions(self):
        return self.runtime.sessions()

    def eligibility(self):
        return self.runtime.eligibility()

    def wants(self, point):
        """Whether a capability may answer at `point` now (core's Plug.wants), so core makes the
        reads that point needs only then (runtime.py)."""
        return self.runtime.wants(point)

    def codex(self, codex_exe, codex_home):
        """The Codex this installation's watcher drives (core's Plug.codex), kept for the
        capabilities' own sessions and reads (codex/inuse.py). Nothing is opened or read."""
        if self._desktop:
            return None
        from .codex import inuse
        inuse.tell(self.paths, codex_exe, codex_home)
        return None

    @property
    def served_elsewhere(self) -> frozenset:
        """v0.6.26 final (S5): the codex.exe paths a capability's own look last found the app main running instead of
        the engine the watcher told (codex/inuse.py saw), which core's runtime/app.py `_served_elsewhere` reads where its
        own backend found none. Core alone decides whether one is taken up; nothing is opened or read here."""
        if self._desktop:
            return frozenset()
        try:
            from .codex import inuse
            return inuse.elsewhere(self.paths)
        except Exception:
            return frozenset()

    def conversation_off(self, thread_id):
        """A person switched a conversation off (core's Plug.conversation_off): every message of a person's
        own still waiting there ends, its words with it (runtime.py)."""
        self.runtime.conversation_off(thread_id)
        return None

    def edition_changed(self, previous):
        """Entering from the standard edition turns every capability off, whatever an earlier
        advanced installation of this home left on - arming never carries across an edition
        change. Where no advanced state was ever written, nothing can be on, and nothing is
        written now."""
        self.runtime.arming.edition_entered()
        return None


# v0.6.16: this edition's kinds of notice a person can keep on screen until clicked, as core's registry takes an
# edition's (antigravity_auto_resume.notice_kinds.register): an id, the notifier kinds it covers, and its words in every
# language. Every notice this edition raises is one: the usage meter's warning (issue #29), and the forced stop's three
# (v0.6.16-beta.4) - a turn it could not stop, a queue to Resume in Codex, a conversation it could not continue after
# the reset - and (v0.6.18) the weekly update check's offer of a newer version. Each is named by its notice's own title. Its other capabilities raise no notice of their own: a turn run
# here, a compaction or another model ends as core's own notices say (resumed, failed, stopped).
NOTICE_KINDS = (("near_limit", ("near_limit",), "msg.toast_near_limit"),
                ("near_limit_not_stopped", ("near_limit_not_stopped",), "msg.toast_near_limit_not_stopped"),
                ("near_limit_press_resume", ("near_limit_press_resume",), "msg.toast_near_limit_press_resume"),
                ("near_limit_not_continued", ("near_limit_not_continued",), "msg.toast_near_limit_not_continued"),
                # v0.6.18: the weekly update check's offer of a newer version.
                ("update_offered", ("update_offered",), "msg.toast_update_offered"),
                # v0.6.19: the crash restart left the watcher stopped after its third restart in an hour.
                ("restart_gave_up", ("restart_gave_up",), "msg.toast_restart_gave_up"),
                # v0.6.20: another Codex account signed in, and what waited for a usage limit waits for you (account_switch).
                ("account_changed", ("account_changed",), "msg.toast_account_changed"),
                # v0.6.22: every saved account at its limit, and recoveries waiting for the reset (account_auto_switch).
                ("accounts_exhausted", ("accounts_exhausted",), "msg.toast_accounts_exhausted"),
                # v0.6.23: the watcher went back to the bundled Python by itself (python_choice).
                ("python_returned", ("python_returned",), "msg.toast_python_returned"),
                # pool_switch: on another model, or answered by one not asked for. Named by this edition's own words.
                ("model_switched", ("model_switched", "model_mismatch"), "notice.pool_switched.title"))


def register_notice_kinds(registry=None):
    """Register NOTICE_KINDS with core, which then lists them in Settings and keeps their notices on screen when a
    person chose to. Registering again replaces, so a second plug in one process changes nothing."""
    from antigravity_auto_resume import l10n, notice_kinds
    from .registry import REGISTRY
    from .statement import CATALOGS
    registry = REGISTRY if registry is None else registry
    owners = {"near_limit": "usage_meter", "near_limit_not_stopped": "usage_pause",
              "near_limit_press_resume": "usage_pause", "near_limit_not_continued": "usage_pause",
              "restart_gave_up": "crash_restart", "python_returned": "python_choice",
              "update_offered": "idle_update_check", "account_changed": "account_switch",
              "accounts_exhausted": "account_auto_switch", "model_switched": "pool_switch"}
    for kind_id, notices, key in NOTICE_KINDS:
        owner = registry.get(owners[kind_id])
        # A pause that stops no turn has nothing to say of one (engine/pause.py).
        if owner is None or (owner.id == "usage_pause" and "stopped" not in owner.codes):
            continue
        said = CATALOGS.text if key.startswith("notice.") else l10n.text
        notice_kinds.register(kind_id, notices, {locale: said(key, locale) for locale in l10n.LOCALES})


def create(paths) -> AdvancedPlug:
    """The plug shared by the watcher, launcher, Dashboard and MCP server."""
    register_notice_kinds()
    return AdvancedPlug(paths, desktop=True)
