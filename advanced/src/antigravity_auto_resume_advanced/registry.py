# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The capability registry: every capability this edition can offer, and what each one is.

A capability is a definition here plus its code. The definition says everything a person is
asked to agree to and everything the plug holds it to:

* `id` - its closed name, the one every table, surface and journal line uses;
* `kind` - a ROUTE, which answers at plug points, or an ACTION, which answers at none: core never
  asks an action, it sends nothing to Codex and spends nothing, so it has no points, stands on no
  compatibility capability, rests on no measurement and has no ceilings - its own bounds are its
  code's, and a person in the Dashboard starts each thing it does (vocabulary.CapabilityKind);
* `points` - the plug points its code answers at (domain/plug.py), and no others;
* `revision` - the revision of its statement: the five fields in `statement.py`'s catalogs, in
  every language the product has a catalog for. Arming names the revision the person read, and a new revision turns the
  capability off until they have read that one (a tripwire, arming.py);
* `departs_from` - the standards it breaks (standards.py). Never empty: a capability that keeps
  every standard belongs in the standard edition, so the rule for which edition a capability is
  in is this field. Only the standard edition's standards may be named (standards.DECLARABLE):
  family K is the advanced edition's own rules, which every capability keeps;
* `compat` - the Compatibility Registry capability it stands on. Its grade here is shown in the
  statement - FAILED_HERE, INCOMPATIBLE or UNKNOWN as a warning the person confirms - and a
  failure the person did not confirm turns it off (arming.py);
* `measurements` - the measurements its route rests on (measure.py), if any. One that failed, or
  has no pass for the Codex in force (measured.py), is a warning in its statement, never a
  reason to withhold it; a fail the person did not confirm turns it off (arming.py);
* `narrowed_by` - the measurements only a part of it rests on (v0.6.20): warned of as `measurements` are, read
  where the part is decided, and never a tripwire - a fail narrows that part and leaves it on;
* `ceilings` - how many sends it may make in a day, overall and in one conversation. Beside them
  stands one global ceiling for every capability together, GLOBAL_HOURLY an hour, which a person
  may lower and never raise (state.AdvancedState.set_global_hourly). One conversation's ceiling is
  never above core's own five a day (CORE_DAILY_CAP) unless the capability says it departs from
  A20, the standard that sets them;
* `options` - the choices it offers a person in the Dashboard (`Option`): a key, the values it may
  take, smallest first, and the one it has until a person picks another. Stored in the state's
  `options` table, read by the capability's own code (state.Scoped);
* `rules_editor` and `samples` - whether the Dashboard shows it the rules a person writes for
  Codex's error codes, and whether it keeps samples of the failures it takes up (state/choices.py);
* `journal_prefix` and `codes` - the words its own journal lines are written in, `<prefix>.<code>`,
  closed like every other word the edition stores;
* `resends` - whether what it does is send an uncertain continuation once more (v0.6.14): such a
  capability answers at P7, is turned off by a resend of its found twice whether or not it is kept on,
  and is never given Keep on's Send again, which would be itself (arming.py);
* `requires` - the ids of other capabilities this one needs on (v0.6.16-beta.3, the owner's rule: a
  capability that needs another, or that makes another turn on, turns both on). Turning this one on
  turns on what it requires in the same confirmation (one yes, both statements), and turning a required
  one off turns off what requires it; a required one an administrator's policy forbids, or whose
  compatibility is Failed here, keeps the dependent off, with that reason (arming.py). Never names
  itself, and the registry is acyclic (Registry rejects a cycle when it is made);
* `make` - the factory for its code: given the installation's paths, it returns an object whose
  methods are the plug's hooks for its points, each answering as a plug would.

The edition ships these capabilities now: start-with-Codex, at P9 (control/codexstart.py); the
goal continuation, at P16, P3 and P5 (engine/goal.py); the marker-free continuation, at P5 and
P15 (engine/markerfree.py); and, from v0.6.14 (stage 3b), those that take up failures at P17 and
relax their records at P3: the short retries when Codex is at capacity (engine/capacity.py), the
rules for Codex's error codes, the retries of failures nothing classified, of Codex giving up and
of a sign-in failure (engine/admitted.py); at P8 and P7, a reset credit used at the limit a person picked
(engine/credits.py), and at P8, P2 and P3 a message of a person's own sent when the window they picked resets
(engine/resetmessage.py); and, at P7 and P3, the notice of a usage limit that lifts early (engine/earlyreset.py); at P7, an uncertain continuation sent once more (engine/oncemore.py),
and one waiting recovery a person asks to send now (control/sendnow.py); at P12, several conversations at once
(engine/parallel.py); at P16, a conversation queued in Codex for when it is opened (engine/foropen.py); from v0.6.18,
at P8, the weekly update check while idle (engine/updatecheck.py); from v0.6.20, at P8, a line a person steers into
the running turn over the Codex app's own pipe (engine/steer.py); and, at no point, three actions: longer
reset messages, Open Codex on a notice (control/opencodex.py), and the compatibility report (report/). The tests define
one of their own to hold every rule here.
"""
from __future__ import annotations

from dataclasses import dataclass, replace
from functools import cache
from pathlib import Path
import re
from typing import Callable

from antigravity_auto_resume.domain.plug import Point

from .standards import DECLARABLE
from .vocabulary import CapabilityKind, Measurement, OptionKey, RunEnd, Verdict, WordingKey

# The one ceiling over every capability together: advanced sends an hour. It is also the highest
# value a person may set it to - it can be lowered and never raised.
GLOBAL_HOURLY = 24
# Core's own caps on one conversation (engine/options.py): claims in 24 hours, and the spacing
# between them. The claim ledger counts advanced records against the same numbers (ledger.py), so
# no capability's own ceiling for one conversation can usefully be above the first.
CORE_DAILY_CAP = 5
CORE_COOLDOWN_SECONDS = 900

# Points a capability's code may answer at. The claim ledger (P11) and the surfaces (P10) are the
# plug's own: a capability is counted there, and shown there, but never handed core's connection
# or a surface to write into. So are the moves core tells of (P14), which the tripwires read
# (arming.py): what turns a capability off is never the capability's to hear first.
CAPABILITY_POINTS = frozenset(Point) - {Point.CLAIM_LEDGER, Point.SURFACES, Point.MOVED}

# The points whose answer leads to a send to Codex, as runtime.SENDING lists them (a test holds the two equal: the
# runtime imports this module, so it cannot be read from there while the registry is made).
SENDING_POINTS = frozenset({Point.GATES, Point.TEXT, Point.SENDER, Point.SCHEDULE, Point.OUTCOME, Point.DELIVERY,
                            Point.UNLOADED, Point.ADMISSION, Point.MODEL})

ID_SHAPE = re.compile(r"[a-z][a-z0-9_]{2,47}")
PREFIX_SHAPE = re.compile(r"[a-z]{2,8}")
CODE_SHAPE = re.compile(r"[a-z][a-z0-9_]{0,31}")


class RegistryError(ValueError):
    """A definition that breaks a rule of the registry. Raised when the registry is made, which
    is when the package is imported: a capability that cannot be described is never offered."""


@dataclass(frozen=True)
class Ceilings:
    per_day: int               # this capability's sends in 24 hours, every conversation together
    per_conversation: int      # its sends in 24 hours in any one conversation


@dataclass(frozen=True)
class Option:
    key: OptionKey             # what the choice is
    choices: tuple             # the values it may take: whole numbers from 1, smallest first
    default: int               # the one it has until a person picks another; one of the choices
    # v0.6.16-beta.4 (item (f), "이런 수치들은 직접 입력도 가능해야 한다니까"): (lowest, highest) a person may type in
    # beside the choices - any whole number in it - or None where only the choices are taken.
    custom: tuple | None = None

    def takes(self, value) -> bool:
        """Whether `value` is one this choice takes: one of its choices, or a whole number in its custom range."""
        if type(value) is not int:
            return False
        return value in self.choices or (self.custom is not None and self.custom[0] <= value <= self.custom[1])


@dataclass(frozen=True)
class CapabilityDef:
    id: str
    points: frozenset
    revision: int
    departs_from: tuple
    compat: str | None                   # None for an action, which stands on none
    ceilings: Ceilings | None            # None for an action, which spends nothing
    journal_prefix: str
    make: Callable
    codes: tuple = ()
    measurements: tuple = ()
    options: tuple = ()
    rules_editor: bool = False
    samples: bool = False
    resends: bool = False
    requires: tuple = ()
    kind: CapabilityKind = CapabilityKind.ROUTE
    # v0.6.16-beta.4: the WordingKeys of a person's own text it keeps (state `wordings`): the wrap-up's Custom text.
    wordings: tuple = ()
    # v0.6.20: the measurements only a part of it rests on - a narrower route taken until it passes (keep_going's three
    # continuations until MK, parallel_dispatch's two workers until MQ, subagent_parent's 5a alone until MS).
    # Each still shows in its statement as `measurements` do - a
    # fail as MEASUREMENT_FAILED, no pass for the Codex in force as UNMEASURED (arming.warnings_for) - and its code reads
    # it where the part is decided (arming.Arming.verdict, Scoped.passed/failed); but a fail of one is never a tripwire
    # (arming.standing): it narrows the part and never turns the capability off (2026-11-01: MAL's fail, listed among
    # account_switch's measurements, turned the owner's watched capability off at the v0.6.20 update).
    narrowed_by: tuple = ()
    # v0.6.22 (v0.6.23 audit seatB:B-R4): whether it sends to Codex where none of its points is a sending one - steer_send
    # writes each steer into the running turn at P8 and holds them to its own ceilings - or None: its points decide
    # (arming's listing `sends`, which the Advanced page reads to say whether its limits can bind).
    sends: bool | None = None
    # Independent routes have no target version to confirm.
    target_bound: bool = True
    unmeasured: bool = False
    # No `keepable` (v0.6.16-beta.4 to v0.6.19-beta.2): the owner's word of 2026-10-24 is that a person may keep every
    # capability on (K8) - the choice is offered on each, and none is kept on unless the person chose it there.

    def option(self, key) -> Option | None:
        """The choice of `key` this capability offers, or None."""
        return next((option for option in self.options if option.key == key), None)

    def code(self, word) -> str | None:
        """`word` as this capability's journal writes it, or None if it is not one of its own."""
        return "%s.%s" % (self.journal_prefix, word) if word in self.codes else None


def _count(value) -> bool:
    return type(value) is int and value >= 1


def _option_problem(option) -> bool:
    return (not isinstance(option, Option) or option.key not in tuple(OptionKey)
            or not isinstance(option.choices, tuple) or not option.choices
            or not all(_count(value) for value in option.choices)
            or list(option.choices) != sorted(set(option.choices))
            or not _count(option.default) or option.default not in option.choices
            or not (option.custom is None or (isinstance(option.custom, tuple) and len(option.custom) == 2
                                              and all(_count(end) for end in option.custom)
                                              and option.custom[0] <= option.choices[0]
                                              and option.choices[-1] <= option.custom[1])))


def problems(definition) -> list:
    """Every rule `definition` breaks, each named in a few words. Empty when it keeps them all."""
    if not isinstance(definition, CapabilityDef):
        return ["not a definition"]
    found = []
    if not isinstance(definition.id, str) or not ID_SHAPE.fullmatch(definition.id):
        found.append("id")
    if not isinstance(definition.kind, CapabilityKind):
        found.append("kind")
    action = definition.kind == CapabilityKind.ACTION
    points = definition.points
    if action:
        if points != frozenset():
            found.append("an action answers at no point")
        if definition.compat is not None:
            found.append("an action stands on no compatibility capability")
        if definition.ceilings is not None:
            found.append("an action has no ceilings: it spends nothing")
        if definition.measurements != () or definition.narrowed_by != ():
            found.append("an action rests on no measurement")
    elif (not isinstance(points, frozenset) or not points
            or not all(isinstance(point, Point) for point in points)):
        found.append("points")
    elif not points <= CAPABILITY_POINTS:
        found.append("points the plug keeps for itself")
    if not _count(definition.revision):
        found.append("revision")
    departs = definition.departs_from
    if not isinstance(departs, tuple) or not departs:
        found.append("departs_from is empty: it keeps every standard, so it is standard")
    elif (not all(isinstance(standard, str) for standard in departs)
          or len(set(departs)) != len(departs) or not set(departs) <= set(DECLARABLE)):
        found.append("departs_from names a standard the standard edition does not keep")
    if not action:
        if definition.target_bound and (not isinstance(definition.compat, str) or not ID_SHAPE.fullmatch(definition.compat)):
            found.append("compat")
        elif not definition.target_bound and (definition.compat is not None or definition.measurements
                                               or definition.narrowed_by):
            found.append("independent route has target dependencies")
        ceilings = definition.ceilings
        if (not isinstance(ceilings, Ceilings) or not _count(ceilings.per_day)
                or not _count(ceilings.per_conversation)
                or ceilings.per_conversation > ceilings.per_day
                or (ceilings.per_conversation > CORE_DAILY_CAP
                    and "A20" not in (departs if isinstance(departs, tuple) else ()))
                or ceilings.per_day > GLOBAL_HOURLY * 24):
            found.append("ceilings")
    if not isinstance(definition.journal_prefix, str) or not PREFIX_SHAPE.fullmatch(definition.journal_prefix):
        found.append("journal_prefix")
    codes = definition.codes
    if (not isinstance(codes, tuple)
            or not all(isinstance(code, str) and CODE_SHAPE.fullmatch(code) for code in codes)
            or len(set(codes)) != len(codes)):
        found.append("codes")
    if not callable(definition.make):
        found.append("make")
    measurements = definition.measurements
    if (not isinstance(measurements, tuple)
            or not all(isinstance(measurement, Measurement) for measurement in measurements)
            or len(set(measurements)) != len(measurements)):
        found.append("measurements")
    narrowed_by = definition.narrowed_by
    if (not isinstance(narrowed_by, tuple)
            or not all(isinstance(measurement, Measurement) for measurement in narrowed_by)
            or len(set(narrowed_by)) != len(narrowed_by)
            or (isinstance(measurements, tuple) and set(narrowed_by) & set(measurements))):
        found.append("narrowed_by")
    options = definition.options
    if (not isinstance(options, tuple) or any(_option_problem(option) for option in options)
            or len({option.key for option in options}) != len(options)):
        found.append("options")
    if type(definition.rules_editor) is not bool or type(definition.samples) is not bool:
        found.append("rules_editor or samples")
    if type(definition.resends) is not bool or (
            definition.resends is True and Point.SCHEDULE not in (points if isinstance(points, frozenset) else ())):
        found.append("resends")
    # v0.6.22: P22 is asked while recovery is paused, so answering there says the capability sends nothing to Codex: a
    # resident answers at P8 and P22 alone, never at a point that decides or sends.
    if isinstance(points, frozenset) and Point.RESIDENT in points and not points <= {Point.TICK, Point.RESIDENT}:
        found.append("a resident answers at P8 and P22 alone: it sends nothing to Codex")
    requires = definition.requires
    # Taken from Codex Auto Resume's v0.6.27 line: each required id has an id's shape too, not only the type of text.
    if (not isinstance(requires, tuple)
            or not all(isinstance(other, str) and ID_SHAPE.fullmatch(other) for other in requires)
            or len(set(requires)) != len(requires)
            or definition.id in requires):
        found.append("requires")
    # The same line: a wording key given twice is named (the wordings were not checked at all). Compared by `==` so an
    # unhashable value is a finding too, never a raise.
    wordings = definition.wordings
    if (not isinstance(wordings, tuple)
            or any(key in wordings[:at] for at, key in enumerate(wordings))):
        found.append("wordings")
    # The same line: `sends` must agree with the points. "Sends nothing" is wrong where a point other than P3 leads to a
    # send (the answer at P3 alone only holds a record and pays for no send), and an action sends nothing to Codex.
    # steer_send (P8 alone, sends) and usage_pause (P3 and P8, sends nothing) agree.
    if definition.sends is not None and isinstance(points, frozenset):
        if ((definition.sends is False and points & (SENDING_POINTS - {Point.GATES}))
                or (definition.sends is True and action)):
            found.append("sends")
    return found


class Registry:
    """A closed set of capabilities: the ids it was made with, and no others, ever.

    Anything a table or a surface holds under an id the registry does not know - a capability a
    newer version offered, a hand-edited row - is not one of these, and is never evaluated."""

    def __init__(self, definitions=()):
        definitions = tuple(definitions)
        for definition in definitions:
            found = problems(definition)
            if found:
                raise RegistryError("%s: %s" % (getattr(definition, "id", definition), "; ".join(found)))
        for attribute in ("id", "journal_prefix"):
            values = [getattr(definition, attribute) for definition in definitions]
            if len(set(values)) != len(values):
                raise RegistryError("two capabilities share one %s" % attribute)
        self.definitions = definitions
        self._by_id = {definition.id: definition for definition in definitions}
        self._check_requirements()

    def _check_requirements(self) -> None:
        """Every required id is a capability of this registry, and the requirement graph has no cycle:
        a capability that cannot have every requirement turned on, or that would require itself round a
        loop, is never offered."""
        for definition in self.definitions:
            for other in definition.requires:
                if other not in self._by_id:
                    raise RegistryError("%s requires an unknown capability %s" % (definition.id, other))
        colour = {}                              # 0 visiting, 1 done

        def visit(capability):
            if colour.get(capability) == 1:
                return
            if colour.get(capability) == 0:
                raise RegistryError("the requirements of %s form a cycle" % capability)
            colour[capability] = 0
            for other in self._by_id[capability].requires:
                visit(other)
            colour[capability] = 1

        for definition in self.definitions:
            visit(definition.id)

    def requires(self, capability) -> tuple:
        """The ids `capability` needs on, transitively, in a stable order (each required capability's own
        requirements before it); empty for one that needs none or is not of this registry."""
        found, seen = [], set()

        def visit(current):
            definition = self._by_id.get(current)
            for other in definition.requires if definition is not None else ():
                if other not in seen:
                    seen.add(other)
                    visit(other)
                    found.append(other)
        visit(capability)
        return tuple(found)

    def required_by(self, capability) -> tuple:
        """The ids that need `capability` on, transitively, in the registry's order: what turning it off
        turns off too (arming.disarm)."""
        return tuple(definition.id for definition in self.definitions
                     if capability in self.requires(definition.id))

    @property
    def ids(self) -> tuple:
        return tuple(self._by_id)

    def get(self, capability) -> CapabilityDef | None:
        return self._by_id.get(capability) if isinstance(capability, str) else None

    def at(self, point) -> tuple:
        """The capabilities whose code answers at `point`, in the registry's order. Never an action,
        which answers at none: core never asks it anything."""
        return tuple(definition for definition in self.definitions
                     if definition.kind == CapabilityKind.ROUTE and point in definition.points)

    def __iter__(self):
        return iter(self.definitions)

    def __len__(self):
        return len(self.definitions)


# The capabilities this edition ships.
#
# Start with Antigravity: opt in to core's independent launcher when the plugin server starts (P9).
# The stored capability id is retained. No sending or spending; the start's outcome is journalled.
# The historical definition retains its measurement metadata for legacy adapter tests only.
@cache
def _start_with_codex():
    from .control.codexstart import make as make_start_with_codex
    return CapabilityDef(
        id="start_with_codex",
        points=frozenset({Point.START_ROUTE}),
        revision=1,
        departs_from=("C4",),
        compat="engine_present",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="swc",
        codes=("held", "started", "running", "uncertain", "paused", "unasked", "installing", "not_installed",
               "refused", "failed", "ended"),
        make=make_start_with_codex,
        measurements=(Measurement.MW,),
    )

# Restart the watcher if it stops unexpectedly (v0.6.19, plans/v0619-design/D-watcher-ops.md A). At P13 it answers
# SUPERVISE before the launcher runs the watcher, so the launcher runs it as a child - itself again, under pythonw.exe,
# with no window - and stays; and once that child ended, RESTART only for an abnormal end: not clean in the heartbeat,
# an exit code that is none of 0, EXIT_BUSY 3, EXIT_SCHEMA_NEWER 4 (whose relaunch-once path is unchanged) and
# EXIT_MEMORY_GUARD 5, no stop asked through the stop event, and fewer than three restarts in the hour before, each a
# row of `restarts` written before it is made (engine/supervise.py). After the third in an hour the watcher is left
# stopped - the standard "stopped unexpectedly" - with one notice of its own kind, restart_gave_up. It departs from F6 (a
# second pythonw.exe of the product's own, the supervisor beside the watcher) and F8 (a resident helper: the launcher
# stays as the watcher's parent); it never kills anything (E8 kept), and a restarted watcher reconciles before it sends
# as every watcher does (E2, A5-A7 kept). It sends nothing and reads nothing of Codex, and stands on engine_present, the
# installation every recovery stands on; its ceilings are the schema's floor and never bind.
@cache
def _crash_restart():
    from .engine.supervise import make as make_crash_restart
    return CapabilityDef(
        id="crash_restart",
        points=frozenset({Point.SUPERVISION}),
        revision=1,
        departs_from=("F6", "F8"),
        compat="engine_present",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="crash",
        make=make_crash_restart,
        codes=("restarted", "gave_up"),
    )

# The marker-free continuation (v0.6.11 stage 3a, the owner's request of 2026-09-26): each
# continuation goes with no marker, queued through the app server's thread/queue/add under the
# client id core derives from the interruption, and core proves delivery by that id alone
# (domain/plug.py, P15). It is the channel at P5 and answers CLIENT_ID at P15, so it pays one unit
# at the claim of each send it carries, and past its ceilings core sends with the marker as the
# standard edition does. It departs from A2 (one channel only: `codex queue`), A4 (the marker
# proves delivery), B3 (Codex's state changes only through `codex queue`, thread/queue/delete and
# the plugin command) and B4 (the app server is asked only initialize, account/rateLimits/read and
# thread/queue/delete) - the last two because its session calls thread/queue/add, as the goal
# continuation's does (codex/protocol.CAPABILITY_METHODS); revision 2 names them, where revision 1
# named A2 and A4 alone. It stands on recovery_turn_tracking - the history and queue tables the
# proof is read from, with local checks - and on measurement M7, where thread/queue/add with a
# clientUserMessageId was accepted and delivered as plain text. A send it cannot prove is held as
# core holds any uncertain one, and the tripwire for a paid send gone submission_unknown turns it
# off. Its ceilings: core's own five a conversation a day, and 48 a day in all.
@cache
def _marker_free():
    from .engine.markerfree import make as make_marker_free
    return CapabilityDef(
        id="marker_free_continuation",
        points=frozenset({Point.SENDER, Point.DELIVERY}),
        revision=2,
        departs_from=("A2", "A4", "B3", "B4"),
        compat="recovery_turn_tracking",
        ceilings=Ceilings(per_day=48, per_conversation=CORE_DAILY_CAP),
        journal_prefix="mfc",
        make=make_marker_free,
        measurements=(Measurement.M7,),
    )

# The goal continuation (v0.6.11 stage 3a, the owner's request of 2026-09-26): for a usage limit in
# a conversation the app does not hold, it is the route core carries out at P16 - the conversation's
# goal, paused by the limit, set active again through the app server's thread/goal/set, an existing
# goal only and never its words - so Codex carries the goal on when the app next opens it (M2: a goal
# set so is not seen while the app holds the conversation, and is live once it loads it again). At
# P3 it holds the standard continuation back while that goal is active, so the two never both run;
# at P5, only where M2b passed for the Codex in force, it is the channel that sets the goal active
# before the continuation it queues. Anywhere else the standard queue route stands.
#
# It departs from 0.5 (goal-state manipulation is rejected from the product), A2 (one channel only),
# A11 (nothing is done for a conversation the app does not hold), B3 (Codex's state changes only
# through the queue and the plugin command) and B4 (the app server's three methods). It stands on
# loaded_state_detection - whether the app holds the conversation, with local checks, which is what
# decides its route - and reads the goals table's columns itself at every use, doing what the
# standard edition does where they are not there. Core's own goal_continuation entry in the
# Compatibility Registry has no local check and stays 'unsupported' (G12), as the standard
# edition's. Its route rests on M2, which failed for a conversation the app holds - a warning in its
# statement the person confirms; M2b only widens where it acts, and is read where it is used.
# Ceilings: five a conversation a day - a usage limit resets a few times a day at most - and 24
# a day in all. From v0.6.22 (issue #59, the owner's choice of 2026-11-07) a continuation that answers
# a reset the watcher verified - a usage limit, its expected reset passed, core's usage reading before
# the send showing room - is not held by the five in one conversation, nor by core's five: at P3's
# known_failure it answers VERIFIED_RESET, which core claims within its own fifteen minutes and a day
# of its own (ladder.RESET_PER_DAY) for a send its channel or route carries, so it departs from A20
# too, and from H2 (nothing moves an engine constant: A20's five are the engine's, and turning this on
# moves them here); its day, the hour and every gate still hold. Its statement names A20 and H2 at
# revision 2 still: the owner's word of 2026-11-07 - one who turned it on keeps it on after the update
# and reads the changed statement on its card, as for the raised ceilings.
# It comes before the marker-free continuation, so where both are on and the goal
# applies its channel carries the send, under the client id P15 gives it.
@cache
def _goal_continuation():
    from .engine.goal import make as make_goal_continuation
    return CapabilityDef(
        id="goal_continuation",
        points=frozenset({Point.UNLOADED, Point.GATES, Point.SENDER}),
        # Revision 2 (v0.6.15-beta): its risks say it acts on a conversation the app holds where M2b passed.
        # v0.6.22 (issue #59): A20 and H2 at a verified reset, at revision 2 by the owner's word of 2026-11-07.
        revision=2,
        departs_from=("0.5", "A2", "A11", "A20", "B3", "B4", "H2"),
        compat="loaded_state_detection",
        ceilings=Ceilings(per_day=24, per_conversation=5),
        journal_prefix="goal",
        make=make_goal_continuation,
        measurements=(Measurement.M2,),
    )

# Queue for opening (v0.6.15-beta; the plan's item 4: an unloaded conversation through the deferred queue). At P16,
# for a usage-limited conversation the Codex app does not hold (notLoaded, never unknown), it answers QUEUE_FOR_OPEN:
# core sends its own words with its marker through its own backend, under the one claim - which writes this
# capability's override, one per interruption (ledger.py) - and leaves the item in Codex's queue for when the
# conversation is opened. In the watch it keeps the item queued while the override is within the person's Days (3 to
# 30, 3 by default); core takes it back at 30 days and an hour whatever it answers, and at once when it is turned
# off. Opened and not delivered within core's 300 seconds, the item is taken back, given back to waiting and sent the
# ordinary way, and this turns off (NOT_DELIVERED_ON_OPEN). It departs from A11 (nothing is queued on the off chance)
# and keeps A17, H4 and H6 - every withdrawal still fires at once - and stands on loaded_state_detection, what decides
# that a conversation is not held. Its route rests on M1, passed on codex-cli 0.158 and a warning on any other.
# Ceilings: five a conversation a day, 24 a day in all. After the goal continuation, whose route comes first
# where both are on and a goal applies - and (v0.6.17, #47) which, while MQG has no pass on the Codex in force, it leaves
# a conversation whose goal is active to: one continuation, its codes saying why (engine/foropen.py).
@cache
def _queue_for_open():
    from .engine.foropen import DAYS
    from .engine.foropen import DEFAULT_DAYS
    from .engine.foropen import CODES as FOROPEN_CODES
    from .engine.foropen import make as make_queue_for_open
    return CapabilityDef(
        id="queue_for_open",
        points=frozenset({Point.UNLOADED}),
        revision=1,
        departs_from=("A11",),
        compat="loaded_state_detection",
        ceilings=Ceilings(per_day=24, per_conversation=5),
        journal_prefix="qfo",
        make=make_queue_for_open,
        codes=FOROPEN_CODES,
        options=(Option(OptionKey.DAYS, DAYS, DEFAULT_DAYS),),
        measurements=(Measurement.M1,),
    )

# Run a conversation here while Codex is closed (v0.6.16-beta.4, stage 4; the plan's "unloaded conversation: recover
# it here, headless"). At P16, asked by core where the Codex app is not running and nothing holds the conversation's
# writer lock (`holder="none", app=False`, for the default home), it is the route: core decides the words - with its
# marker - claims, this paying one unit, and calls it inside its launch guard; the route runs that one turn on our own
# app server on the settings Codex saved for the conversation, declines every approval, refuses full access, an
# outside sandbox and another reviewer before anything starts, and lets go (codex/headless.py). One run at a time; the
# person's Hours (1 to 12, 1 by default) cap it; a Stop on Pending's row, and the Codex app starting (Q3, at once),
# interrupt it. At P8 it writes the live run's row, hands a Stop on and journals how each run ended. It departs from
# 0.5 (it wakes a conversation through thread/resume), A2 (a channel beside codex queue), A11 (nothing is done for a
# conversation the app does not hold), B3 and B4 (four more app-server methods), E8 and F8 (a Codex helper that lives
# for the turn, ended by us), and keeps A4. It stands on loaded_state_detection and rests on M6 and M6B. A full
# context window is compact_continue's, never this one's. Ceilings: five a conversation, 24 a day.
@cache
def _headless_run():
    from .engine.headless import DEFAULT_HOURS as HEADLESS_DEFAULT_HOURS
    from .engine.headless import HOURS as HEADLESS_HOURS
    from .engine.headless import make as make_headless_run
    return CapabilityDef(
        id="headless_run",
        points=frozenset({Point.UNLOADED, Point.TICK}),
        revision=1,
        departs_from=("0.5", "A2", "A11", "B3", "B4", "E8", "F8"),
        compat="loaded_state_detection",
        ceilings=Ceilings(per_day=24, per_conversation=5),
        journal_prefix="head",
        make=make_headless_run,
        codes=tuple(str(word) for word in RunEnd),
        options=(Option(OptionKey.CEILING_HOURS, HEADLESS_HOURS, HEADLESS_DEFAULT_HOURS),),
        measurements=(Measurement.M6, Measurement.M6B),
    )

# Recover the conversations of a terminal's Codex TUI and of VS Code (v0.6.16-beta.4, stage 4; one capability for
# both, Q10). At P18 it names both other kinds, `cli` and `ide`, and core watches their conversations as the app's:
# detected, and every check of their records made with them (core's codex/eligibility.py); turned off, core cancels
# their waiting records (session_kind_off) and follows what it sent to its end. At P16, for a conversation another
# Codex session holds (`holder="session"`), it answers TO_SESSION: core's ordinary send through `codex queue`, with
# its marker, for that session to take (M5) - taken back when that session lets go of it, and given back to waiting;
# taken back because the session did not take it within core's delivery window, it turns off
# (NOT_DISPATCHED_BY_SESSION). A person may keep it on (K8; the owner's word of 2026-10-24, v0.6.19-beta.3, before
# it could not be): kept on, that tripwire - and a new Codex version - is a note and it stays on, while what was sent
# is still taken back and given back to waiting, and its ceilings and every gate hold. It departs from A15 (only the app's
# conversations are detected), A11 (sent while a session other than the app holds the conversation) and B6 (the
# version skew guard reads which Codex wrote such a conversation off its file's first line, core's engine/kinds.py,
# and waits while that is newer than the engine), keeps A2, A3,
# A4, A17, H4 and H6, stands on thread_eligibility and rests on M5 and MO - the words that tell these conversations
# apart, a warning until MO passes for the Codex in force. Ceilings: five a conversation, 48 a day.
@cache
def _other_sessions():
    from .engine.sessions import make as make_other_sessions
    return CapabilityDef(
        id="other_sessions",
        points=frozenset({Point.SESSIONS, Point.UNLOADED}),
        revision=1,
        departs_from=("A11", "A15", "B6"),
        compat="thread_eligibility",
        ceilings=Ceilings(per_day=48, per_conversation=5),
        journal_prefix="sess",
        make=make_other_sessions,
        measurements=(Measurement.M5, Measurement.MO),
    )

# Compact a full conversation, then continue (v0.6.16-beta.4, stage 4). At P17 it takes up Codex's own
# contextWindowExceeded alone (core offers a terminal_invalid failure for that one code, failures.admits); at P3 it
# admits it again while it is worth going on - less than a day since, and no compaction after it failed - and, where
# the app holds the conversation, HOLDs until a compaction turn is the latest: Pending asks the person to run /compact
# in Codex (MXA), and core's ordinary continuation follows, which a compaction turn does not supersede (core's
# engine/detect.py). Where nothing holds it and Codex is closed it compacts it here at P16 on the headless route
# (thread/compact/start, MX), then continues it the same way, and at P8 journals each run. It departs from 0.5, A2,
# A11, B3, B4, E8 and F8 (as headless_run), A13 and A14 (a context-length failure is taken up), A16 (the continuation
# follows the compaction turn), A17 (a compaction turn supersedes nothing of its record) and A26 (the continuation's
# words for a failure the standard edition does not recover). It stands on transient_classification and rests on M7,
# MX and MXA. Ceilings: four a conversation - the compaction's claim and its continuation's, twice over - and twelve a day. Before
# headless_run in DEFINITIONS, so its own record is its route's at P16.
@cache
def _compact_continue():
    from .engine.compact import make as make_compact_continue
    return CapabilityDef(
        id="compact_continue",
        points=frozenset({Point.ADMISSION, Point.GATES, Point.UNLOADED, Point.TICK}),
        revision=1,
        departs_from=("0.5", "A2", "A11", "A13", "A14", "A16", "A17", "A26", "B3", "B4", "E8", "F8"),
        compat="transient_classification",
        ceilings=Ceilings(per_day=12, per_conversation=4),
        journal_prefix="compact",
        make=make_compact_continue,
        codes=tuple(str(word) for word in RunEnd),
        measurements=(Measurement.M7, Measurement.MX, Measurement.MXA),
    )

# Another model when one is at capacity (v0.6.16-beta.4, stage 4; headless only). At P16, for a server error Codex
# coded serverOverloaded whose task has had the person's Attempts (1 to 3, 2 by default) of continuations, and only
# where nothing holds the conversation while Codex is closed, it is the headless route in fallback mode: one turn on
# Codex's own default model where the conversation is on another, the conversation's own model put back before it
# lets go (codex/headless.py), on every path; at P8 it journals each run, and a model Codex would not put back
# (model_not_restored) - and, where one is still owed (stored before the turn/start: a watcher stopped mid-turn), puts
# it back as its errand, with no run live, Codex closed and nothing holding the conversation.
# It departs from 0.5 (it changes and replays a model setting), A2, A11, B3, B4, E8 and F8 (as headless_run) and B9
# (it reads Codex's error code), stands on transient_classification and rests on MF. Ceilings: four a conversation,
# twelve a day. Before headless_run in DEFINITIONS, so its own case is its route's at P16.
@cache
def _model_fallback():
    from .engine.fallback import ATTEMPTS as FALLBACK_ATTEMPTS
    from .engine.fallback import DEFAULT_ATTEMPTS as FALLBACK_DEFAULT_ATTEMPTS
    from .engine.fallback import NOT_RESTORED
    from .engine.fallback import make as make_model_fallback
    return CapabilityDef(
        id="model_fallback",
        points=frozenset({Point.UNLOADED, Point.TICK}),
        revision=1,
        departs_from=("0.5", "A2", "A11", "B3", "B4", "B9", "E8", "F8"),
        compat="transient_classification",
        ceilings=Ceilings(per_day=12, per_conversation=4),
        journal_prefix="model",
        make=make_model_fallback,
        codes=tuple(str(word) for word in RunEnd) + (NOT_RESTORED,),
        options=(Option(OptionKey.ATTEMPTS, FALLBACK_ATTEMPTS, FALLBACK_DEFAULT_ATTEMPTS),),
        measurements=(Measurement.MF,),
    )

# Continue with no words (v0.6.16-beta.4, stage 4; headless only). At P15 it answers SILENT, which core carries out
# only through a route that takes words - headless_run's turn, compact_continue's continuation - calling it with no
# words at all under the client id it derives, its proof (core's engine/routes.py); through codex queue or a channel
# core ignores it (M3: Codex refuses an empty queue item). It continues nothing by itself. Where Codex refuses a turn
# with no input it answers DEFER from then on in this process, so the next attempt carries words - it never tries an
# empty turn again in a loop - and it turns off (REFUSED_BY_CODEX). A person may keep it on (K8; the owner's word of
# 2026-10-24, v0.6.19-beta.3, before it could not be): kept on, that refusal is a note and it stays on, still answering
# DEFER for the rest of the process. It departs from A4 (no marker) and A26 (no words), stands
# on recovery_turn_tracking and rests on M3B. Ceilings: five a conversation, 48 a day.
@cache
def _silent_continuation():
    from .engine.silent import make as make_silent_continuation
    return CapabilityDef(
        id="silent_continuation",
        points=frozenset({Point.DELIVERY}),
        revision=1,
        departs_from=("A4", "A26"),
        compat="recovery_turn_tracking",
        ceilings=Ceilings(per_day=48, per_conversation=5),
        journal_prefix="silent",
        make=make_silent_continuation,
        measurements=(Measurement.M3B,),
    )

# Chat with a conversation in the Dashboard (v0.6.19, stage 4's item 7; the owner's of 2026-10-02). A person
# reads a conversation the Codex app has open on the Dashboard's Chat page - its messages and replies, read on demand
# (codex/conversation.py; MC2: in progress until Codex records the turn finished, approvals answered in Codex) - and
# sends a message of up to 2,000 characters (control/chat.py). At P2 its oldest waiting message in a conversation is
# core's MESSAGE record; at P5 and P15 it is the channel and CLIENT_ID: the words go into the conversation exactly as
# typed through thread/queue/add under the client id core derives (MC1), proven by it (core's
# engine/recordchannel.py). Its own pace (A20, H2): one in flight in a conversation, thirty a conversation and sixty a
# day. It departs from A2, A4, A8, A17, A20, A26, A27, B3, B4, B7, D2, H2, H4 and H6; stands on
# recovery_turn_tracking; rests on M7, MC1 and MC2 (MC2 a warning: partial).
@cache
def _codex_chat():
    from .engine.chat import make as make_codex_chat
    return CapabilityDef(
        id="codex_chat",
        points=frozenset({Point.RECORDS, Point.SENDER, Point.DELIVERY}),
        revision=1,
        departs_from=("A2", "A4", "A8", "A17", "A20", "A26", "A27", "B3", "B4", "B7", "D2", "H2", "H4", "H6"),
        compat="recovery_turn_tracking",
        ceilings=Ceilings(per_day=60, per_conversation=30),
        journal_prefix="chat",
        make=make_codex_chat,
        measurements=(Measurement.M7, Measurement.MC1, Measurement.MC2),
    )

# Short retries when Codex is at capacity (v0.6.14 stage 3b; the plan's row: serverOverloaded alone,
# 60 seconds to 5 minutes apart with jitter, a 60-second cooldown, 96 in 24 hours, 1 to 24 hours in
# all). At P17 it takes up Codex's own
# `serverOverloaded` with CAPACITY, and at P3 known_failure it answers CAPACITY again for a record it
# took up, while the task is inside the hours the person chose (one to 24, two by default), on the
# clock from its first failure. Core carries CAPACITY out within its own bounds - a minute, two, four
# and five, lengthened by up to a fifth, a minute apart, 96 a day, 24 hours on the clock
# (ladder.py) - so it departs from A20 (five a conversation a day, fifteen minutes apart), A21 (the
# attempt, no-progress and continuation budgets), A22 (waits only from the retry timing) and B9 (it
# reads Codex's error code, not only a kind), and from H2 (nothing can move an engine constant: A20's
# caps are the engine's, and a person's choice moves them here). It stands on transient_classification,
# the history table the failure's kind and code are read from, and rests on no measurement: core sends
# what it always sends. Its ceilings are core's capacity day, 96 in one conversation and in all, which
# only A20's departure allows. Revision 2 (v0.6.15-beta) names H2, where revision 1 did not.
@cache
def _capacity_retry():
    from .engine.capacity import CEILING_HOURS
    from .engine.capacity import DEFAULT_HOURS
    from .engine.capacity import make as make_capacity_retry
    return CapabilityDef(
        id="capacity_retry",
        points=frozenset({Point.ADMISSION, Point.GATES}),
        revision=2,
        departs_from=("A20", "A21", "A22", "B9", "H2"),
        compat="transient_classification",
        ceilings=Ceilings(per_day=96, per_conversation=96),
        journal_prefix="cap",
        make=make_capacity_retry,
        options=(Option(OptionKey.CEILING_HOURS, CEILING_HOURS, DEFAULT_HOURS),),
    )

# Rules for Codex's error codes (v0.6.14 stage 3b; the plan's row: an error code, and if wished a
# range of status numbers, mapped to a kind of temporary failure; ten at most; only where the kind is
# unknown; never a terminal code, never a usage limit; the Dashboard only). A person writes up to ten
# rules (state/choices.py); a failure nothing classified, with a code core offers (a tagged code of
# Codex's naming no decision, failures.admits), is taken up at P17 as the kind the lowest-numbered
# matching rule names (AS_*), and at known_failure the same word again while that rule is there - its
# removal ends what it took up. Core paces it as that kind, counts it against that kind's budget and
# follows that kind's switch. It departs from 0.5 (unknown failures are never retried), A13 and A14
# (only classified kinds), A26 (continuation text for a recovered kind), B9 (it reads Codex's code) and
# H2 (nothing can retry an unknown failure: a rule is a person's setting, and it retries only what
# nothing classified), and stands on transient_classification. Its hits are counted (`matched`) the
# first time core goes on with what a rule took up. Ceilings: five a conversation, 48 a day.
# Revision 2 (v0.6.15-beta) names H2, where revision 1 did not.
@cache
def _structured_rules():
    from .engine.admitted import make_structured_rules
    return CapabilityDef(
        id="structured_rules",
        points=frozenset({Point.ADMISSION, Point.GATES}),
        revision=2,
        departs_from=("0.5", "A13", "A14", "A26", "B9", "H2"),
        compat="transient_classification",
        ceilings=Ceilings(per_day=48, per_conversation=5),
        journal_prefix="rule",
        make=make_structured_rules,
        codes=("matched",),
        rules_editor=True,
    )

# Retry failures it cannot name (v0.6.14 stage 3b; the plan's row: a failure nothing classified
# retried on its own budget, one to five times, five a conversation in 24 hours, with a sample of
# no words - Codex's code, the status number, item counts and times only). At P17 it takes up with
# ADMIT a failure nothing classified - core offers it only for a code of Codex's that names no
# decision - while its task has tries left (Option attempts, one by default), after the rules, which
# come first; at known_failure ADMIT again. Core waits ten minutes, then 15 and 30
# (ladder.ADMITTED_WAITS), and its own no-progress and chain budgets still bind. The first time core
# goes on with one it keeps a sample (state/choices.py; `sampled`). It departs from 0.5, A13, A14,
# A26, B9 and H2 as the rules do, and from D2 too: a sample keeps a code Codex chose. Ceilings: five
# a conversation, 24 a day. Revision 2 (v0.6.15-beta) names H2, where revision 1 did not.
@cache
def _unknown_failure_budget():
    from .engine.admitted import ATTEMPTS
    from .engine.admitted import DEFAULT_ATTEMPTS
    from .engine.admitted import make_unknown_failure_budget
    return CapabilityDef(
        id="unknown_failure_budget",
        points=frozenset({Point.ADMISSION, Point.GATES}),
        revision=2,
        departs_from=("0.5", "A13", "A14", "A26", "B9", "D2", "H2"),
        compat="transient_classification",
        ceilings=Ceilings(per_day=24, per_conversation=5),
        journal_prefix="unk",
        make=make_unknown_failure_budget,
        codes=("sampled",),
        options=(Option(OptionKey.ATTEMPTS, ATTEMPTS, DEFAULT_ATTEMPTS),),
        samples=True,
    )

# Retry when Codex gave up (v0.6.14 stage 3b; the plan's row: responseTooManyFailedAttempts with a
# 5xx or no status, retried with a first wait of five minutes or more, twice at most). At P17 it takes
# up with ADMIT what core offers - Codex's responseTooManyFailedAttempts on a server error or none, a
# 429 being a rate limit core recovers already - while the task it continues has had fewer than two
# continuations, and at known_failure ADMIT again. Core waits ten minutes, then 15 (ladder.py). It
# departs from A14 (Codex giving up without a 429 is never retried), A26 and B9 (it reads Codex's code
# and status), and stands on transient_classification. Ceilings: four a conversation, 24 a day.
@cache
def _codex_gave_up():
    from .engine.admitted import make_codex_gave_up
    return CapabilityDef(
        id="codex_gave_up",
        points=frozenset({Point.ADMISSION, Point.GATES}),
        revision=1,
        departs_from=("A14", "A26", "B9"),
        compat="transient_classification",
        ceilings=Ceilings(per_day=24, per_conversation=4),
        journal_prefix="gup",
        make=make_codex_gave_up,
    )

# Retry a sign-in failure after proof (v0.6.14 stage 3b; the plan's row: retried once when a usage read
# succeeds; once a failure, twice in 24 hours, stopping at the second failure; auth.json and the way of
# signing in never touched). At P17 it takes up with ADMIT what core offers - Codex's unauthorized with
# no status or a 401, never a 403 (permission is on the plan's exclusions) - unless the task it
# continues is one whose continuation failed at sign-in already, and at known_failure ADMIT again. The
# proof is core's own: the usage read every continuation waits for works only while Codex is signed
# in, and core ends the record unsent a day on the clock after the failure (ladder.py). It departs
# from 0.5 (sign-in failures are never retried), A14 (401 and 403 are never retried) and A26, and
# stands on usage_probe - the usage read is its proof. Ceilings: two a conversation and four a day.
@cache
def _sign_in_retry():
    from .engine.admitted import make_sign_in_retry
    return CapabilityDef(
        id="sign_in_retry",
        points=frozenset({Point.ADMISSION, Point.GATES}),
        revision=1,
        departs_from=("0.5", "A14", "A26"),
        compat="usage_probe",
        ceilings=Ceilings(per_day=4, per_conversation=2),
        journal_prefix="sgn",
        make=make_sign_in_retry,
    )

# Use a reset credit when the limit a person picked is reached (v0.6.14, the owner's request of 2026-10-05; the
# plan's row "reset credits"): a person picks an occasion - the next 5-hour limit, a later one, the weekly one - and
# when that window fills while a recovery waits for usage, the errand at P8 spends one reset credit of theirs: only
# with the window still full, the count and the soonest expiry both readable, one for each filling, two a day and
# seven a week at most, inside core's errand guard, and on its own only where MR passed and the person did not ask to
# be asked first (until then, the Dashboard's Use a reset credit now). For fifteen minutes after its credit reset a
# window, it answers EARLY at P7 for the recoveries that wait, so they go at core's next early window. It departs
# from A12 (a look before the reset time), B3 and B4 (account/rateLimitResetCredit/consume changes the account),
# B10 (it keeps the count and the soonest expiry), C4 (it reads and spends on its own) and C9 (it reads usage when no
# recovery is due); it stands on usage_probe and rests on MU and MN; MR only narrows it (`narrowed_by`, v0.6.20: failed or
# unmeasured, it asks first and stays on). A spend whose result cannot be known turns
# it off, as a send it paid for gone submission_unknown does (K7). Ceilings: the early looks it causes, five a
# conversation, 24 a day. It comes before early_reset, whose hold lets go of a look it made (not_taken).
@cache
def _reset_credit():
    from .engine.credits import make as make_reset_credit
    return CapabilityDef(
        id="reset_credit",
        points=frozenset({Point.TICK, Point.SCHEDULE}),
        revision=1,
        departs_from=("A12", "B3", "B4", "B10", "C4", "C9"),
        compat="usage_probe",
        ceilings=Ceilings(per_day=24, per_conversation=5),
        journal_prefix="credit",
        make=make_reset_credit,
        codes=("hit", "spent", "nothing", "no_credit", "asked", "lapsed", "unknown", "gap", "gone"),
        measurements=(Measurement.MU, Measurement.MN),
        narrowed_by=(Measurement.MR,),
    )

# A message of a person's own when the window they picked resets (v0.6.14, the owner's request of 2026-10-06; the
# plan's row "at the next reset", pulled forward from 3c): a person writes it in the Dashboard for one conversation
# that is switched on and picks an occasion, and when that window resets core sends it - its gates, its one claim,
# its one send - as a record of this edition's own (P2), at most 2,000 characters unless Longer reset messages is on
# (A27 kept). At P8 it counts the windows (engine/resetwatch.py); at P2 it hands core the messages due and in flight,
# cancelling one whose conversation was switched off (H5) and ending one that waited too long; at P3 `usage` it holds
# a core record of the same conversation while a message there is due or in flight, or counts for the very reset
# that record waits for, so the message goes in its place (the owner's answer). It departs from A8 (a recovery's
# budgets and failure checks are not run), A17 (a turn after it does not take it back), A26 (the words are the
# person's), C4 (it sends at a time chosen), C9 (it reads usage when no recovery is due), D2 (the words kept until
# sent), H4 (a Pause does not take back one already queued) and H6 (Cancel no longer reaches one being sent); its
# reads are core's own method, so not B4. It stands on exact_thread_recovery and rests on MU. One that cannot be
# proven to have arrived a day after it was sent turns it off (K7). Ceilings: four a conversation, 20 a day.
@cache
def _reset_message():
    from .engine.resetmessage import make as make_reset_message
    return CapabilityDef(
        id="reset_message",
        points=frozenset({Point.TICK, Point.RECORDS, Point.GATES}),
        # Revision 2 (v0.6.15-beta): a Pause takes back a message Codex already holds and cancels it (core's
        # engine/plugrecords.py), which its statement's H4 now says.
        revision=2,
        departs_from=("A8", "A17", "A26", "C4", "C9", "D2", "H4", "H6"),
        compat="exact_thread_recovery",
        ceilings=Ceilings(per_day=20, per_conversation=4),
        journal_prefix="resetmsg",
        make=make_reset_message,
        codes=("due", "sent", "delivered", "unknown", "expired", "not_started", "gap", "gone"),
        measurements=(Measurement.MU,),
    )

# Notice a usage limit that lifts early (v0.6.14 stage 3b; the plan's row: continue at once when usage
# frees up before the time given; two checks at least five minutes apart; only while a record waits for
# a usage limit). At P7, asked by core before such a record's time (EARLY), it answers EARLY once a
# probe - one every five minutes for every waiting record together, as core's own early window is - so
# core reads usage once for them all; at P3 `usage`, which core reaches only when that reading found
# usage, it holds a record on a first yes and lets core go on at a second at least five minutes after.
# Core keeps every other gate, a postponement and quiet hours included, and a look that meets a wait
# leaves the record as it was. It departs from A12 (never before the real reset time) and C9 (usage is
# read only when a recovery is due), and stands on usage_probe. Its words: `probed` for a first early
# yes, `lifted` for the second. Ceilings: five a conversation, 24 a day.
@cache
def _early_reset():
    from .engine.earlyreset import make as make_early_reset
    return CapabilityDef(
        id="early_reset",
        points=frozenset({Point.SCHEDULE, Point.GATES}),
        revision=1,
        departs_from=("A12", "C9"),
        compat="usage_probe",
        ceilings=Ceilings(per_day=24, per_conversation=5),
        journal_prefix="erl",
        make=make_early_reset,
        codes=("probed", "lifted"),
    )

# Once more when unsure (v0.6.14 stage 3b; the plan's row: when a delivery is uncertain, send it once
# more with the same words and the same marker - no marker in the history or the queue, no wait, a
# fresh reading, no later turn; off by itself where a duplicate is seen). At P7, asked by core for an
# uncertain submission a look of its watch has just found no trace of (core's engine/resend.py), it
# answers RESEND once, for one this edition never resent and no channel or route paid for; core proves
# every other condition - 15 minutes to 6 hours after the send, Codex never seen holding it, its history
# current at every look since, neither the marker nor the client id it went under anywhere, no later
# turn and nothing queued, every gate a send passes with every budget - and charges no attempt. It
# departs from 0.2 (never again when the first may have been delivered), A6 (an uncertain delivery is
# never resent), E2 (better to miss a resume than resume twice) and H2 (nothing can resend an uncertain
# submission), and stands on recovery_turn_tracking - the history, queue and projection tables its
# proof reads. A resend of its found twice turns it off, kept on or not. Ceilings: four a conversation,
# twelve a day.
@cache
def _once_more():
    from .engine.oncemore import make as make_once_more
    return CapabilityDef(
        id="once_more_when_unsure",
        points=frozenset({Point.SCHEDULE}),
        revision=1,
        departs_from=("0.2", "A6", "E2", "H2"),
        compat="recovery_turn_tracking",
        ceilings=Ceilings(per_day=12, per_conversation=4),
        journal_prefix="oncemore",
        make=make_once_more,
        resends=True,
    )

# Send now (v0.6.14 stage 3b; the plan's row: skip the schedule, the cooldown and the attempt budget and
# go at once; the Dashboard's alone; consent, compatibility, ownership, identity, the daily cap, loading,
# new work and the live usage check stay). A person asks for one waiting recovery in the Dashboard
# (advanced-send-now) while it is on, and at P7 it answers SEND_NOW for that record, once, within fifteen
# minutes: core then passes the retry's wait, a postponement, the objection window, the fifteen minutes
# between two continuations and an attempt budget of the person's own - never an administrator's - and
# every other gate holds, a reset still ahead and quiet hours among them. It departs from A8 (the claim's
# re-check passes nothing), A20 (fifteen minutes between two continuations), A21 (the attempt budget
# stops a recovery) and H2 (nothing can force a send), and stands on exact_thread_recovery - the official
# Codex and its queue flags every send rests on. Its word: `requested`, a person's request. Ceilings: core's
# five a conversation a day, 48 a day in all.
@cache
def _send_now():
    from .control.sendnow import make as make_send_now
    return CapabilityDef(
        id="send_now",
        points=frozenset({Point.SCHEDULE}),
        revision=1,
        departs_from=("A8", "A20", "A21", "H2"),
        compat="exact_thread_recovery",
        ceilings=Ceilings(per_day=48, per_conversation=CORE_DAILY_CAP),
        journal_prefix="sendnow",
        make=make_send_now,
        codes=("requested",),
    )

# Several conversations at once (v0.6.15-beta; the plan's row: parallel processing across conversations). At P12 it
# answers how many sends may wait for their receipts at once - the Workers option, 2 by default, 2 at most until MQ
# passes on the Codex in force - and core lets that many wait on workers, one in each conversation, while every gate,
# claim and look stays on the tick (core's engine/launches.py). Each pooled claim pays one unit, so a pooled send whose
# fate cannot be known turns it off (K7). It departs from 0.5 (one recovery dispatched at a time) and A19 (in sequence,
# under one lock) - and keeps A19's one continuation in flight per conversation - and stands on exact_thread_recovery.
# MQ only narrows it (`narrowed_by`, v0.6.20): failed or unmeasured, two workers at most, and it stays on.
# Ceilings: core's five a conversation a day, 96 a day in all.
@cache
def _parallel_dispatch():
    from .engine.parallel import DEFAULT_WORKERS
    from .engine.parallel import WORKERS
    from .engine.parallel import make as make_parallel
    return CapabilityDef(
        id="parallel_dispatch",
        points=frozenset({Point.CONCURRENCY}),
        revision=1,
        departs_from=("0.5", "A19"),
        compat="exact_thread_recovery",
        ceilings=Ceilings(per_day=96, per_conversation=CORE_DAILY_CAP),
        journal_prefix="par",
        make=make_parallel,
        options=(Option(OptionKey.WORKERS, WORKERS, DEFAULT_WORKERS),),
        narrowed_by=(Measurement.MQ,),
    )

# The prompt queue (v0.6.15-beta; the plan's item 7, on reset_message's way). A person queues messages of their own
# for one conversation in the Dashboard - after the turn now running, at a time, or every day or week from a time, 30
# times at most, as many as picked - and at P2 each conversation's first one still to go is made due and handed core with its
# words, a P2 MESSAGE core sends exactly as typed: in order, each once, one waiting for the one before it to arrive
# where asked, paced like every recovery (A20 kept, the owner's answer). Cancel and a Pause take back one Codex already
# holds (the owner's answer of 2026-10-09). It departs from A8, A17, A26, A27, C4, D2, H4 and H6 as its statement says,
# and stands on exact_thread_recovery. Only its after_turn route rests on MT, which only narrows it (`narrowed_by`, v0.6.20:
# failed or unmeasured, that choice is marked and the rest stays on). Ceilings: core's five a conversation, 60 a
# day. Before the edition's own continuations, so a person's message is handed first (P2's eight). Revision 2 (v0.6.19,
# issue #50): a message at a time or on a schedule waits while a turn of its conversation runs, or goes into Codex's
# queue at once, as the person chooses (engine/promptqueue.py) - the statement describes the default, so a person who
# had it on reads the new one before it is on again. Revision 3 (v0.6.20, issue #50 item 1, MIMG): a message may carry
# pictures, kept as the product's own copies until it is delivered (images.py); one with pictures goes by this
# capability's own channel at P5 - thread/queue/add, words then localImage items - and is proven by its client id at P15,
# with no marker, so its statement names A2, A4, B3 and B4 too. A message with no pictures goes as before.
@cache
def _prompt_queue():
    from .engine.promptqueue import make as make_prompt_queue
    return CapabilityDef(
        id="prompt_queue",
        points=frozenset({Point.RECORDS, Point.SENDER, Point.DELIVERY}),
        revision=3,
        departs_from=("A2", "A4", "A8", "A17", "A26", "A27", "B3", "B4", "C4", "D2", "H4", "H6"),
        compat="exact_thread_recovery",
        ceilings=Ceilings(per_day=60, per_conversation=CORE_DAILY_CAP),
        journal_prefix="queue",
        make=make_prompt_queue,
        codes=("due", "sent", "delivered", "unknown", "expired", "missed", "held", "superseded"),
        narrowed_by=(Measurement.MT,),
    )

# Steer the running turn (v0.6.20, issue #50 item 2; the owner's decision of 2026-10-29, "경고와 함께 만들기"). A person
# writes a line in the prompt queue's editor, choosing Now, into the turn that is running (steer) as its When; the
# Dashboard's request writes it `requested` (control/steer.py) and at P8 the watcher's errand alone checks and writes it,
# once, through the Desktop's own IPC pipe (codex/ipc.steer_turn, inside core's errand guard): only while Codex's history
# says the conversation's latest turn is running and the app holds it (the holder count, then core's loaded check with
# the app's identity), claimed before the write and never written again once it may have been (engine/steer.py). The
# Codex app showed no steered line on codex-cli 0.165.0-alpha.1.2 (MSTEER2 failed not_as_expected there: delivered once,
# into the same turn, obeyed, never shown) and shows it on 0.167.0-alpha.3.2 as the person's own message (MSTEER2 passed,
# 2026-11-08) - its statement says what the app shows, and every steer is kept with its words for
# History (state/steers.py). It departs from A4 (a send not shown as the person's message, with no marker, its arrival
# unprovable in the conversation), A2 and B3 (an undocumented route, not codex queue), A1 (handed on by the watcher's
# errand, not Engine.dispatch), A8 (its own checks, not core's gates), A17 (it joins the running turn), A20 (its own
# caps, and so H2), A26 (a person's words, no continuation), D2 (the words kept after the send) and H6 (nothing takes it
# back). It
# needs the prompt queue, whose editor is where it is written, and stands on loaded_state_detection; its route rests on
# MIPC and MSTEER2 - a failed MSTEER2 would be the warning its statement shows and the person confirms. Ceilings: 60 a
# conversation and 120 a day, the request's own caps (A20 departed).
@cache
def _steer_send():
    from .engine.steer import make as make_steer_send
    return CapabilityDef(
        id="steer_send",
        points=frozenset({Point.TICK}),
        revision=1,
        departs_from=("A1", "A2", "A4", "A8", "A17", "A20", "A26", "B3", "D2", "H2", "H6"),
        compat="loaded_state_detection",
        ceilings=Ceilings(per_day=120, per_conversation=60),
        journal_prefix="steer",
        make=make_steer_send,
        codes=("accepted", "unconfirmed", "refused"),
        measurements=(Measurement.MIPC, Measurement.MSTEER2),
        requires=("prompt_queue",),
        sends=True,
    )

# Empty-response recovery (v0.6.15-beta; the plan's item 3). At P8, at most once a minute, it looks at the
# conversations with a turn completed in the last hour: one switched on whose latest turn Codex completed with no
# error, no final agent item and only a message of the person's and Codex's reasoning in it - judged by kinds alone
# (codex/turns.py) - seen so twice, thirty seconds apart and ten after it ended, is continued once in the edition's
# own words, its turn's record a P2 CONTINUATION that core sends only while that turn is the latest. A goal Codex
# keeps going or stopped (active, blocked) is left alone; goals unreadable, nothing. Twice a chain at most. It departs
# from 0.5 (a completed turn is no failure), A13 (only classified failures) and A26 (words of its own), and stands on
# outcome_observation, the history its kinds are read from. Its route rests on ME. Ceilings: four a conversation, 24
# a day.
@cache
def _empty_response():
    from .engine.emptyreply import make as make_empty_response
    return CapabilityDef(
        id="empty_response",
        points=frozenset({Point.TICK, Point.RECORDS}),
        revision=1,
        departs_from=("0.5", "A13", "A26"),
        compat="outcome_observation",
        ceilings=Ceilings(per_day=24, per_conversation=4),
        journal_prefix="empty",
        make=make_empty_response,
        codes=("found", "goal_left", "chain_spent", "sent", "delivered", "unknown", "superseded"),
        measurements=(Measurement.ME,),
    )

# Subagent recovery through the parent (v0.6.15-beta; the plan's item 5). At P4, for a core continuation of a parent
# whose subagents stopped on a failure, it adds one line a subagent, at most five, in fixed words with only the
# subagent's id and a closed kind word varying (5a); at P8 and P2, once MS passes on the Codex in force, one
# continuation of its own to a parent that finished normally after a subagent stopped (5b). Every record is the
# parent's: nothing is ever sent to a subagent. It departs from 0.5 (only failed turns are recovered), A15 (subagents
# are never detected or recovered) and A26 (words of its own), and stands on thread_eligibility, which conversations
# are a person's own. Its 5b rests on MS, which only narrows it (`narrowed_by`, v0.6.20): failed or unmeasured, 5a
# alone runs and it stays on. Ceilings: five a conversation, 24 a day.
@cache
def _subagent_parent():
    from .engine.subagent import make as make_subagent_parent
    return CapabilityDef(
        id="subagent_parent",
        points=frozenset({Point.TEXT, Point.TICK, Point.RECORDS}),
        revision=1,
        departs_from=("0.5", "A15", "A26"),
        compat="thread_eligibility",
        ceilings=Ceilings(per_day=24, per_conversation=5),
        journal_prefix="sub",
        make=make_subagent_parent,
        codes=("told", "followed_up", "sent", "delivered", "unknown", "superseded"),
        narrowed_by=(Measurement.MS,),
    )

# Keep going (v0.6.15-beta; the plan's item 6). A person picks conversations in the Dashboard, each with a count of 1
# to 10; at P8, at most once a minute, a picked conversation whose latest turn ended well and that has been idle a
# minute is sent one continuation of the edition's own words, a P2 CONTINUATION core sends only while that turn is the
# latest. It stops on no progress, a finished plan (its steps' statuses alone), an unreadable plan, the count used, an
# active goal, a failed or interrupted turn, and the conversation switched off. Until MK passes on the Codex in force,
# three at most are sent. It departs from A13 (only failures are recovered), A26 (words of its own) and B9 (a plan's
# step statuses are read from an item's content), and stands on outcome_observation. MK only narrows it (`narrowed_by`,
# v0.6.20): failed or unmeasured, three at most, and it stays on. Ceilings: core's five a conversation, 48 a day.
@cache
def _keep_going():
    from .engine.keepgoing import make as make_keep_going
    return CapabilityDef(
        id="keep_going",
        points=frozenset({Point.TICK, Point.RECORDS}),
        revision=1,
        departs_from=("A13", "A26", "B9"),
        compat="outcome_observation",
        ceilings=Ceilings(per_day=48, per_conversation=CORE_DAILY_CAP),
        journal_prefix="keep",
        make=make_keep_going,
        codes=("found", "stopped", "sent", "delivered", "unknown", "superseded"),
        narrowed_by=(Measurement.MK,),
    )

# Recover every conversation but Codex's own (v0.6.16-beta.3; users asked, the owner's plan of 2026-10-13). At P19 it
# answers EVERY_DESKTOP, and core takes up every desktop conversation of the app but the kinds Codex makes for itself
# (core's codex/values.INTERNAL_THREAD_SOURCES: subagent, guardian_review, memory_consolidation, agent_created_thread),
# and from v0.6.24 (the owner's word of 2026-11-19) whatever program the app's row's first line names but VS Code's own
# (core's codex/values.NOT_DESKTOP_ORIGINATORS) - every other check of a conversation, and every gate of a recovery,
# standing. Its statement says so at revision 1 still, after goal_continuation's precedent of 2026-11-07: one who turned
# it on keeps it on after the update - it was asked for one who had - and reads the wider statement on its card. It departs from A15 (only the desktop
# app's own user conversations are detected), stands on thread_eligibility - the state row and the rollout's first
# line it is judged by - and rests on no measurement. It sends nothing itself: what it takes up is core's recovery, under
# core's own limits, so its ceilings are the schema's floor and never bind. Turned off, the waiting records only it took
# up are cancelled by core (session_kind_off, v0.6.20), as other_sessions' are.
@cache
def _every_conversation():
    from .engine.everyconversation import make as make_every_conversation
    return CapabilityDef(
        id="every_conversation",
        points=frozenset({Point.ELIGIBILITY}),
        revision=1,
        departs_from=("A15",),
        compat="thread_eligibility",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="every",
        make=make_every_conversation,
    )

# The usage meter (v0.6.16-beta.3, issue #29; the v0.6.11 design's "Live usage meter"). At P8, while the Codex app
# runs, it reads usage on its own every POLL_MINUTES (5 to 60, 15 by default) through one finite session that asks
# account/rateLimits/read alone (codex/protocol.CAPABILITY_METHODS), keeps the windows as core keeps a reading
# (state/meter.py), shows them in the icon's tooltip and the popup (surfaces.meter_view), and at the person's
# warning percentage of the five-hour or the weekly window (85 by default, each its own) shows a notice once for that
# window. It never satisfies core's usage gate. It departs from C4 (it reads on a schedule, on its own) and C9 (usage
# read when no recovery is due), stands on usage_probe and rests on MU. It sends nothing: its ceilings are the
# schema's floor and never bind, as start_with_codex's. Wrap up near a limit and Pause near a limit require it.
# Its two window switches decide only its warnings (v0.6.16 final): each of the other two has a pair of its own.
@cache
def _usage_meter():
    from .engine.usage import DEFAULT_POLL
    from .engine.usage import DEFAULT_WARN
    from .engine.usage import ON
    from .engine.usage import PERCENTS
    from .engine.usage import PERCENT_RANGE
    from .engine.usage import POLL_CHOICES
    from .engine.usage import POLL_RANGE
    from .engine.usage import SWITCH
    from .engine.usage import make_meter
    return CapabilityDef(
        id="usage_meter",
        points=frozenset({Point.TICK}),
        revision=2,
        departs_from=("C4", "C9"),
        compat="usage_probe",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="meter",
        make=make_meter,
        codes=("read", "unreadable", "warned", "app_closed", "unmatched", "no_engine"),
        measurements=(Measurement.MU,),
        options=(Option(OptionKey.POLL_MINUTES, POLL_CHOICES, DEFAULT_POLL, custom=POLL_RANGE),
                 Option(OptionKey.WARN_FIVE_HOUR, PERCENTS, DEFAULT_WARN, custom=PERCENT_RANGE),
                 Option(OptionKey.WARN_WEEKLY, PERCENTS, DEFAULT_WARN, custom=PERCENT_RANGE),
                 Option(OptionKey.WINDOW_FIVE_HOUR, SWITCH, ON),
                 Option(OptionKey.WINDOW_WEEKLY, SWITCH, ON)),
    )

# Wrap up near a limit (v0.6.16-beta.3, issue #29; the v0.6.11 design's "Near-limit wrap-up nudge"). At P8, when the
# meter's reading of the five-hour or the weekly window is at the person's wrap-up percentage (90 by default, each its
# own), each conversation switched on whose latest turn is running is given one message of the edition's own - short,
# standard or detailed, as the person chose - once for that window (its key the conversation, the window and its
# reset); at P2 each waiting one is handed core as a WRAP_UP record, which core queues through `codex queue` only
# while that turn is still the latest and still running, so Codex delivers it when the turn ends. It departs from
# A13 (no failure is recovered) and A26 (words of its own), stands on exact_thread_recovery, the queue every send
# rests on, and rests on MT (a message queued while a turn runs is delivered after it). It requires the meter.
# Ceilings: four a conversation (both windows), 24 a day.
@cache
def _usage_wrap_up():
    from .engine.usage import DEFAULT_STOP_WORDS
    from .engine.usage import DEFAULT_STYLE
    from .engine.usage import DEFAULT_WRAP
    from .engine.usage import ON
    from .engine.usage import PERCENTS
    from .engine.usage import PERCENT_RANGE
    from .engine.usage import STYLES
    from .engine.usage import SWITCH
    from .engine.usage import make_wrap_up
    return CapabilityDef(
        id="usage_wrap_up",
        points=frozenset({Point.TICK, Point.RECORDS}),
        revision=2,
        departs_from=("A13", "A26"),
        compat="exact_thread_recovery",
        ceilings=Ceilings(per_day=24, per_conversation=4),
        journal_prefix="wrap",
        make=make_wrap_up,
        codes=("found", "sent", "delivered", "unknown", "superseded", "continued"),
        measurements=(Measurement.MT,),
        options=(Option(OptionKey.WRAP_FIVE_HOUR, PERCENTS, DEFAULT_WRAP, custom=PERCENT_RANGE),
                 Option(OptionKey.WRAP_WEEKLY, PERCENTS, DEFAULT_WRAP, custom=PERCENT_RANGE),
                 Option(OptionKey.STOP_WORDS_FIVE_HOUR, PERCENTS, DEFAULT_STOP_WORDS, custom=PERCENT_RANGE),
                 Option(OptionKey.STOP_WORDS_WEEKLY, PERCENTS, DEFAULT_STOP_WORDS, custom=PERCENT_RANGE),
                 Option(OptionKey.WRAP_STYLE, STYLES, DEFAULT_STYLE),
                 Option(OptionKey.WRAP_RESET_TIME, SWITCH, ON),
                 Option(OptionKey.WRAP_AFTER_RESET, SWITCH, ON),
                 # v0.6.16 final: the windows it acts on, its own pair (the meter's pair decided for all three before).
                 Option(OptionKey.WINDOW_FIVE_HOUR, SWITCH, ON),
                 Option(OptionKey.WINDOW_WEEKLY, SWITCH, ON)),
        wordings=(WordingKey.WRAP_CUSTOM_FIVE_HOUR, WordingKey.WRAP_CUSTOM_WEEKLY),
        requires=("usage_meter",),
    )

# Stop near a limit (v0.6.16-beta.4, item (h); Pause near a limit in v0.6.16-beta.3). At P8, when the meter's reading of
# a window switched on is at the person's stop percentage (97 by default, each its own), the window is marked held until
# its reset (state/meter.py) - at P3 HOLD for every record of core's, and the edition's own continuations waiting not
# handed to core (`holds`) - and each conversation switched on whose turn runs is stopped through the Codex app's own
# IPC channel (engine/usagestop.py, codex/ipc.py; measurement MIPC), falling back to the hold alone, with a notice, where
# it cannot; after the reset a conversation it stopped is continued once by a turn the app starts (Continue after the
# reset). A person's own messages, a wrap-up and anything typed in Codex are untouched. It departs from A2 (a turn
# started through the app's channel, not `codex queue`), B3 (Codex's state changed through that channel), C9 (it acts
# on the meter's reading) and H6 (a running turn is stopped), stands on usage_probe and rests on MU. Its ceilings are
# the schema's floor: its stops and continuations are IPC writes, not the ledger's sends, so no ceiling binds them
# (`sends` False, the v0.6.23 second round's R3) - what does is one stop and one continuation a conversation a window,
# which the Advanced page says in place of the day's numbers. It requires the meter.
@cache
def _usage_pause():
    from .engine.usage import DEFAULT_PAUSE
    from .engine.usage import ON
    from .engine.usage import PERCENTS
    from .engine.usage import PERCENT_RANGE
    from .engine.usage import SWITCH
    from .engine.usage import make_pause
    return CapabilityDef(
        id="usage_pause",
        points=frozenset({Point.GATES, Point.TICK}),
        revision=2,
        departs_from=("A2", "B3", "C9", "H6"),
        compat="usage_probe",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        sends=False,
        journal_prefix="pause",
        make=make_pause,
        codes=("paused", "resumed", "stopped", "not_stopped", "stop_unconfirmed", "held", "resume_unproven", "continued",
               "not_continued", "message_instead"),
        measurements=(Measurement.MU, Measurement.MIPC),
        options=(Option(OptionKey.PAUSE_FIVE_HOUR, PERCENTS, DEFAULT_PAUSE, custom=PERCENT_RANGE),
                 Option(OptionKey.PAUSE_WEEKLY, PERCENTS, DEFAULT_PAUSE, custom=PERCENT_RANGE),
                 # v0.6.16 final: the windows it acts on, its own pair, as the wrap-up's.
                 Option(OptionKey.WINDOW_FIVE_HOUR, SWITCH, ON),
                 Option(OptionKey.WINDOW_WEEKLY, SWITCH, ON)),
        requires=("usage_meter",),
    )

# A weekly update check while idle (v0.6.18, the owner's list of 2026-10-21). At P8, at most once in seven days and only
# while core holds no recovery waiting, being sent or watched, it starts the very check the Dashboard's Check for updates
# runs - this installation's scripts/bootstrap.ps1 -CheckOnly, by Windows PowerShell's full path, CREATE_NO_WINDOW, the
# window's 120 s, never killed - on a thread of its own (engine/updatecheck.py); what that check offers, read as the
# window reads it (a newer release, or the pre-release a pressed check would offer), is one notice of its own kind whose
# button opens Diagnostics, where an update is installed. It downloads and installs nothing. An administrator's
# DisableUpdateCheck holds it. The time of the last check is a stamp in `options` (state/choices.py), kept before the
# check starts, so a failed or refused one waits a week too. It departs from C4 (it acts on a schedule, on its own), C5
# (the update check without a button pressed) and C7 (the compatibility data, which the check refreshes, refreshed
# from the watcher). It sends nothing to Codex and reads nothing of it; it stands on engine_present, the installation
# every recovery stands on, so a Codex the product cannot find holds it with them. Its ceilings are the schema's
# floor and never bind.
@cache
def _idle_update_check():
    from .engine.updatecheck import make as make_idle_update_check
    return CapabilityDef(
        id="idle_update_check",
        points=frozenset({Point.TICK}),
        revision=1,
        departs_from=("C4", "C5", "C7"),
        compat="engine_present",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="update",
        make=make_idle_update_check,
        codes=("checked", "offered", "unanswered"),
    )

# Usage and token analytics. At P8, at most every ten minutes and a bounded piece at a time, it reads what was added to
# the full transcripts of Antigravity's conversations - and of agy's while their recovery is on - and adds up the token
# counts of each model call (engine/tokens.py) by local day under its conversation's project key; the usage meter, which
# it requires, keeps its readings as samples while it is on (state/analytics.py; both 90 days). The card shows the pace
# of each pool's windows and the projects' counts, and saves them as CSV (control/analytics.py). It departs from B6 (a
# transcript is read beyond what a recovery needs), C4 and C9 (on a schedule, with no recovery due), D2 (token counts are
# kept, under a digest of the project) and F3 (the CSV goes where the person chooses), and sends nothing. MTOK measured
# the counts in agy's transcripts (2026-12-19) and the desktop's (2026-12-24, eight conversations: per call, the same
# fields); where a subagent's calls stand is still unmeasured, as no conversation with one was there to read.
@cache
def _usage_analytics():
    from .engine.analytics import DAYS as ANALYTICS_DAYS
    from .engine.analytics import DEFAULT_DAYS as ANALYTICS_DEFAULT_DAYS
    from .engine.analytics import make as make_usage_analytics
    return CapabilityDef(
        id="usage_analytics",
        points=frozenset({Point.TICK}),
        revision=2,
        departs_from=("B6", "C4", "C9", "D2", "F3"),
        compat=None, target_bound=False, unmeasured=True,
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="analytic",
        make=make_usage_analytics,
        codes=("ingested", "capped", "unreadable"),
        options=(Option(OptionKey.ANALYTICS_DAYS, ANALYTICS_DAYS, ANALYTICS_DEFAULT_DAYS),),
        requires=("usage_meter",),
    )

# Power after tasks: core owns the nonce, power checks, notice and countdown. P21 answers
# whether the selected Antigravity user turns have ended as chosen, including their recoveries.
# Unreadable history waits, and turning the capability off disarms a tasks arming.
@cache
def _power_after_tasks():
    from .engine.powertasks import make as make_power_after_tasks
    return CapabilityDef(
        id="power_after_tasks",
        points=frozenset({Point.POWER}),
        revision=1,
        departs_from=("H14",),
        compat="recovery_turn_tracking",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="pwrtask",
        make=make_power_after_tasks,
    )

# Switch the Codex account (v0.6.20, plans/v0619-design/D-account.md): its card in the Dashboard shows the account this
# PC is signed in to - its plan and a masked address, read by account/read in the Dashboard's process and never stored -
# and, once MAL passed on the Codex in force, offers Codex's own `codex logout` then `codex login` (codex/account.py);
# until then it says how to switch in Codex instead (the narrower route, K6: a warning, never a refusal). The product
# never asks Codex for a sign-in method (codex/protocol.FORBIDDEN_METHODS unchanged) and never reads Codex's sign-in
# file, a token or a cookie. While on, the watcher reads the account at its start and every 30 minutes at P8 and keeps
# only a keyed digest of it (engine/account.py); another account signed in holds every recovery waiting for a usage
# limit (core's hold `account_changed`) and every reset rule still counting, for the person to let go, with one notice.
# It departs from B4 (account/read beyond core's calls), B10 (an account's plan and address are read), B11 (it starts
# Codex's own sign-in, which handles the credentials), C4 (it reads on a schedule), C9 (Codex is asked when no recovery
# is due), D2 (a digest of the account is kept), F6 (`codex logout` and `codex login` are not listed processes) and H7
# (a change of account holds recoveries, beside the settings that do). It stands on usage_probe - the app server's
# reads, as the usage meter's - rests on MA, and sends nothing: its ceilings are the floor and never bind. MAL only
# narrows it (`narrowed_by`, as MK, MQ, MS and MTOK do): only the button rests on it, and its code reads MAL where the
# button is offered (control/account.offered, arming.Arming.verdict). So MAL failed hides the button and the statement
# says so, and no tripwire turns the capability off for it (2026-11-01: listed among its measurements, MAL's fail turned
# the owner's watched account_switch off at the v0.6.20 update).
# v0.6.20 final (the owner, 2026-11-01: ask, then restart): MAL failed partial - the running app follows the outside
# sign-out but not the sign-in, which only a full restart of the app brings in. So a sign-in from the button ends with
# the card asking "Restart Codex now so it uses the new account?": Restart - only while no turn runs, no recovery waits
# or runs and nothing is queued in Codex - asks Windows to close the Codex app (the Restart Manager, not forced), ends
# its main process only if that did not end it, starts it again through its own codex: link (core's open_in_codex) and
# reads the account afresh (codex/restart.py, control/account.restart). Not now leaves the account signed in and the
# card saying Codex needs a restart. That adds E8 (it ends another program's process, after the person agreed). The
# button now rests on MALR - this route, measured - in place of MAL, which stays measured.py's record of the plain one.
# Revision 2: its statement now says it may restart Codex after asking (E8), so a person who had it on, or watched it,
# since the betas reads the new one before it is on again.
# Revision 3 (v0.6.22 final, the owner's 2026-11-08: "두 기능에서 같은 계정 저장을 저장할 수 있게"): its card shows the
# saved accounts too - the automatic switch's one store (profiles.py, control/autoswitch.py), the same rows under both
# cards - with Add an account..., Save the account in use, Delete, Delete all, Read usage and Switch to this account
# (control/autoswitch.switch, the automatic switch's own switch, after the window asks). So it now keeps encrypted copies
# of Codex's sign-in file and writes it: B2, B3 and D2 for them, and its statement says what it keeps, where, who can
# open it and how to delete it. A person reads it again before it is on again; a kept-on row gets a notice.
@cache
def _account_switch():
    from .engine.account import make as make_account_switch
    return CapabilityDef(
        id="account_switch",
        points=frozenset({Point.TICK}),
        revision=3,
        departs_from=("B2", "B3", "B4", "B10", "B11", "C4", "C9", "D2", "E8", "F6", "H7"),
        compat="usage_probe",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="account",
        make=make_account_switch,
        codes=("changed", "held", "switch_asked", "signed_in", "not_signed_in", "switch_failed", "restart_asked",
               "codex_closed", "codex_ended", "restarted", "restart_not_needed", "restart_failed",
               # v0.6.22 final: Switch to this account, journalled here where the automatic switch is not in the runtime.
               "manual_switched", "manual_not_finished", "manual_not_done"),
        measurements=(Measurement.MA,),
        narrowed_by=(Measurement.MALR,),
    )

# Wake this PC for a reset: a process-owned waitable timer for the earliest waiting usage-limit
# recovery, less the selected lead. It consults Windows' power plan without changing it and
# cancels when its reason to wake disappears. The errand runs last so it sees updated due times.
# MWAKE is the historical definition's measurement, not evidence for an Antigravity PC.
@cache
def _wake_for_reset():
    from .engine.wake import DEFAULT_LEAD as WAKE_DEFAULT_LEAD
    from .engine.wake import LEADS as WAKE_LEADS
    from .engine.wake import make as make_wake_for_reset
    return CapabilityDef(
        id="wake_for_reset",
        points=frozenset({Point.TICK}),
        revision=1,
        departs_from=("B16", "C4"),
        compat="engine_present",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="wake",
        make=make_wake_for_reset,
        codes=("set", "cancelled", "not_allowed"),
        measurements=(Measurement.MWAKE,),
        options=(Option(OptionKey.WAKE_LEAD_MINUTES, WAKE_LEADS, WAKE_DEFAULT_LEAD),),
    )

# Send notices to your phone or inbox (v0.6.20, plans/v0619-design/D-courier.md): at P20 a notice core raises is mapped
# to a closed event and, for the events a person picked and each channel they switched on and saved - ntfy, a webhook,
# Telegram, e-mail - written to the outbox (engine/push.py); at P8 the courier is started to send it (courier/), the
# advanced edition's only network code: HTTPS with verification, no redirect, at most 30 an hour across channels, three
# tries, dropped after seven days, never a title, a path, an id or a word of a conversation. Its secrets are Credential
# Manager's alone (credentials.py). It departs from C1 and C2 (network code, in a second shipped file), C3 (hosts the
# person types), C8 (each service sees this PC's address and the courier's User-Agent), D1 (event codes leave the PC, to
# a service the person chose), D6 (a channel that is not a Windows notice), F6 (a process of its own besides the listed
# ones) and F8 (a second process while it runs). It keeps A1 - nothing it does reaches Codex - E11, never deciding or
# delaying a recovery, and K5: paused, nothing is written or sent. It stands on engine_present as the update check does;
# its ceilings are the schema's floor and never bind: it sends nothing to Codex.
@cache
def _push_notices():
    from .engine.push import DEFAULT_EVENTS
    from .engine.push import EVENT_CHOICES
    from .engine.push import SWITCH as PUSH_SWITCH
    from .engine.push import make as make_push_notices
    from .courier.outbox import codes as push_codes
    return CapabilityDef(
        id="push_notices",
        points=frozenset({Point.NOTICE, Point.TICK}),
        revision=1,
        departs_from=("C1", "C2", "C3", "C8", "D1", "D6", "F6", "F8"),
        compat="engine_present",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="push",
        make=make_push_notices,
        codes=push_codes(),
        options=(Option(OptionKey.PUSH_EVENTS, EVENT_CHOICES, DEFAULT_EVENTS),
                 Option(OptionKey.NTFY, PUSH_SWITCH, PUSH_SWITCH[1]), Option(OptionKey.WEBHOOK, PUSH_SWITCH, PUSH_SWITCH[1]),
                 Option(OptionKey.TELEGRAM, PUSH_SWITCH, PUSH_SWITCH[1]), Option(OptionKey.EMAIL, PUSH_SWITCH, PUSH_SWITCH[1])),
    )

# Show OpenAI's service status (v0.6.20, D-courier.md): while a recovery waits in a usage limit or a connection failure,
# the courier reads status.openai.com's summary every 10, 30 or 60 minutes (the person's choice) and once when
# the Dashboard opens, and keeps two words and a count (courier/feed.py); the Overview shows a line while it says degraded
# or an outage. A word to show, never a gate's input. It departs from C1, C2, C3 (status.openai.com), C4 (it reads on its
# own) and C8 (the page sees this PC's address); it keeps A1, E11 and K5 - paused, nothing is read.
@cache
def _status_feed():
    from .engine.feed import DEFAULT_MINUTES as FEED_DEFAULT_MINUTES
    from .engine.feed import MINUTES as FEED_MINUTES
    from .engine.feed import make as make_status_feed
    return CapabilityDef(
        id="status_feed",
        points=frozenset({Point.TICK}),
        revision=1,
        departs_from=("C1", "C2", "C3", "C4", "C8"),
        compat="engine_present",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="feed",
        make=make_status_feed,
        codes=("checked", "unknown", "refused"),
        options=(Option(OptionKey.FEED_MINUTES, FEED_MINUTES, FEED_DEFAULT_MINUTES),),
    )

# See your other PCs (v0.6.22, the owner's choice of 2026-11-05; plans/v0619-design/D-remote.md): at P8, at most every 5
# minutes and on a thread of its own, this PC's status as statusfile holds it, with an alias and the edition, goes whole
# into a file in a folder the person syncs themselves, and the Overview lists the other PCs' files, read-only - each
# checked against the closed shape. No network, and no action on a peer. It departs from D1 (state leaves this PC through
# the person's own sync tool - the reading push_notices gave it: to whom a person chose, never to the developer), D2 (the
# state keeps a folder path), F3 (a file outside the home) and C4 (it writes on a schedule). Its ceilings are the schema's
# floor and never bind: it sends nothing to Codex. Paused, P8 is not asked, so nothing is written or read by the watcher.
# The folder may be a network share (the owner, 2026-11-07), each access to it waited on 5 seconds at most; the statement
# said so before any release carried it, so its revision is still 1: no person has read another.
@cache
def _fleet_view():
    from .engine.fleet import CODES as FLEET_CODES
    from .engine.fleet import make as make_fleet_view
    return CapabilityDef(
        id="fleet_view",
        points=frozenset({Point.TICK}),
        revision=1,
        departs_from=("C4", "D1", "D2", "F3"),
        compat="engine_present",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="fleet",
        make=make_fleet_view,
        codes=FLEET_CODES,
        wordings=(WordingKey.FLEET_ALIAS, WordingKey.FLEET_FOLDER),
    )

# Read this PC's status from a browser or a script (v0.6.22, the owner's word of 2026-11-05, "넣되 단계별로";
# plans/v0619-design/D-remote.md). While it stands on, the watcher keeps one resident courier beside it (courier/resident.py,
# engine/remote.py: at most three restarts an hour, then its card says stopped), and that process - the one listening
# socket of this product - serves on 127.0.0.1 alone (47625, or the port the person types): the status file's closed keys
# as JSON and Prometheus' text, the waiting recoveries as `task N` and their public codes, and a small page (courier/api.py,
# page.py). Host checked (421), a Bearer token kept in Credential Manager and compared in constant time (401), ten wrong
# in a minute close it for five minutes, no CORS, no query string read, nothing logged. Nothing it serves sends, chats or
# changes a setting; only the watcher sends. It departs from C1 and C2 (its server's file imports networking modules: one
# more shipped file the privacy test counts beside the courier's), B14 (a listening socket and a localhost server), F8 (a
# resident process), F6 (a process of its own besides the listed ones), D1 (state readable by whatever local program
# holds the token) and C12 (the window's words reach a page a browser shows). It stands on engine_present as push_notices
# does; its ceilings are the schema's floor and never bind: it sends nothing to Codex.
@cache
def _local_api():
    from .engine.remote import API_CODES
    from .engine.remote import DEFAULT_PORT as API_DEFAULT_PORT
    from .engine.remote import PORT_RANGE as API_PORT_RANGE
    from .engine.remote import make_local_api
    return CapabilityDef(
        id="local_api",
        points=frozenset({Point.TICK, Point.RESIDENT}),
        revision=1,
        departs_from=("C1", "C2", "B14", "F8", "F6", "D1", "C12"),
        compat="engine_present",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="api",
        make=make_local_api,
        codes=API_CODES,
        options=(Option(OptionKey.API_PORT, (API_DEFAULT_PORT,), API_DEFAULT_PORT, API_PORT_RANGE),),
    )

# Let what holds the token pause and cancel (v0.6.22, D-remote.md): an action - core never asks it. While it stands on
# beside local_api, the API also answers POST /pause, /resume-off (the same pause: there is no remote resume) and
# /cancel/<N> against the list it was read on, through core's own control calls, each counted. Reduce-actions alone. It
# departs from H3 (a surface beside the three that changes state) and H8 (no destructive hint: an HTTP route carries
# none). It requires local_api.
@cache
def _local_api_actions():
    from .engine.remote import API_ACTION_CODES
    from .engine.remote import make_widening
    return CapabilityDef(
        id="local_api_actions",
        points=frozenset(),
        revision=1,
        departs_from=("H3", "H8"),
        compat=None,
        ceilings=None,
        journal_prefix="apiact",
        make=make_widening,
        codes=API_ACTION_CODES,
        requires=("local_api",),
        kind=CapabilityKind.ACTION,
    )

# Open the status server to the local network (v0.6.22, D-remote.md): an action - core never asks it. While it stands on
# beside local_api, the resident binds to every network instead of 127.0.0.1 and takes a Host that is an IPv4 address with
# its port; every other check stays. Windows asks about its firewall; the product never edits a rule. It departs from B14
# (a listening socket, reachable from other devices), F8 (the resident process) and D1 (the status can reach whoever on the
# network holds the token). It requires local_api.
@cache
def _local_api_lan():
    from .engine.remote import make_widening
    return CapabilityDef(
        id="local_api_lan",
        points=frozenset(),
        revision=1,
        departs_from=("B14", "F8", "D1"),
        compat=None,
        ceilings=None,
        journal_prefix="apilan",
        make=make_widening,
        requires=("local_api",),
        kind=CapabilityKind.ACTION,
    )

# Both declare they send nothing to Codex by answering at P22 (the owner's word of 2026-11-06), so core keeps their resident
# running while recovery is paused too, a watcher restart included: a pause made from the phone can be lifted from it.
# Control recovery from Telegram (v0.6.22, D-remote.md): while it stands on, the resident courier long-polls the bot
# push_notices keeps, obeying the one chat its pairing kept and ignoring every other in silence (courier/telegram.py):
# /status, /list, /cancel task N against the list last sent, /pause. Reads and reduce-actions; no command sends to Codex,
# chats, changes a setting or turns a feature on, and answers are closed words, numbers and `task N`. Five wrong codes
# during a pairing turn it off (BAD_CODES, whether or not it is kept on). It departs from C1 and C2 (the courier is a second
# shipped file reaching the network), C3 (api.telegram.org), C8 (Telegram sees this PC's address and the courier's name),
# D1 (how recoveries stand goes to Telegram), F6 (a process of its own) and F8 (a resident process). It requires
# push_notices, whose bot and pairing it uses; a chat not yet paired means it waits. It stands on engine_present; its
# ceilings are the schema's floor and never bind.
@cache
def _telegram_remote():
    from .engine.remote import TELEGRAM_CODES
    from .engine.remote import make_telegram_remote
    return CapabilityDef(
        id="telegram_remote",
        points=frozenset({Point.TICK, Point.RESIDENT}),
        revision=1,
        departs_from=("C1", "C2", "C3", "C8", "D1", "F6", "F8"),
        compat="engine_present",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="tgram",
        make=make_telegram_remote,
        codes=TELEGRAM_CODES,
        requires=("push_notices",),
    )

# Let Telegram continue a held recovery and lift a pause (v0.6.22, D-remote.md): an action. While it stands on beside
# telegram_remote, the paired chat may also send /continue task N (core's release_hold, the person's own move: it sends
# nothing and skips no gate) and /recovery-on (core's set_enabled(True), which an administrator's policy still refuses).
# It departs from H4 (a pause lifted from outside the PC). It requires telegram_remote.
@cache
def _telegram_continue():
    from .engine.remote import TELEGRAM_CONTINUE_CODES
    from .engine.remote import make_widening
    return CapabilityDef(
        id="telegram_continue",
        points=frozenset(),
        revision=1,
        departs_from=("H4",),
        compat=None,
        ceilings=None,
        journal_prefix="tgcont",
        make=make_widening,
        codes=TELEGRAM_CONTINUE_CODES,
        requires=("telegram_remote",),
        kind=CapabilityKind.ACTION,
    )

# Start the 5-hour window early (v0.6.20, the owner's request of 2026-10-28; plans/v0620-anchor-design.md). At P8,
# when Codex's 5-hour window is idle - 0 % in two reads STEADY_GAP apart, its reset ~5 h ahead and moving with the
# clock, as MANCHOR found an idle window reports - its errand starts one near-free request, the measured
# `codex exec --ephemeral -s read-only` "Reply with OK" from an empty folder of its own, so the window starts now and
# its reset is fixed five hours on: at the times of day a person picks (up to three, off by default), right after a
# reset it has seen (a switch, on by default), or both. One start a window at most, inside core's errand guard; never
# while a window runs, the weekly window is full, recovery is paused or only observed, no account is signed in, or for
# any Codex but the one the watcher told its plug. Every start and every skip is a journal word; the reset it fixed is
# on the Advanced page and in the watcher's log. It departs from A1 and A2 (a request beside core's one send, through
# `codex exec`), A13 and A26 (nothing failed, and its words are no continuation's), A25 (it opens a usage window),
# B3 (`codex exec` changes Codex's usage), B4 (it asks account/read), C4 (it acts on a schedule), C9 (it reads usage
# when no recovery is due) and F6 (`codex exec` is not a process the product starts). It stands on usage_probe and
# rests on MANCHOR. Ceilings: five starts a day (a day holds fewer than five windows), one a conversation (it sends to
# none). Before wake_for_reset, which stays last at P8.
@cache
def _window_anchor():
    from .engine.anchor import CODES as ANCHOR_CODES
    from .engine.anchor import TIME_OFF as ANCHOR_OFF
    from .engine.anchor import TIME_RANGE as ANCHOR_RANGE
    from .engine.anchor import TIME_CHOICES as ANCHOR_TIMES
    from .engine.usage import ON
    from .engine.usage import SWITCH
    from .engine.anchor import make as make_window_anchor
    return CapabilityDef(
        id="window_anchor",
        points=frozenset({Point.TICK}),
        revision=1,
        departs_from=("A1", "A2", "A13", "A25", "A26", "B3", "B4", "C4", "C9", "F6"),
        compat="usage_probe",
        ceilings=Ceilings(per_day=5, per_conversation=1),
        journal_prefix="anchor",
        make=make_window_anchor,
        codes=ANCHOR_CODES,
        measurements=(Measurement.MANCHOR,),
        options=(Option(OptionKey.ANCHOR_AT_1, ANCHOR_TIMES, ANCHOR_OFF, custom=ANCHOR_RANGE),
                 Option(OptionKey.ANCHOR_AT_2, ANCHOR_TIMES, ANCHOR_OFF, custom=ANCHOR_RANGE),
                 Option(OptionKey.ANCHOR_AT_3, ANCHOR_TIMES, ANCHOR_OFF, custom=ANCHOR_RANGE),
                 Option(OptionKey.ANCHOR_AFTER_RESET, SWITCH, ON)),
    )

# Longer reset messages (v0.6.14, the owner's answer of 2026-10-08): a message sent at a reset may be up to what one
# continuation carries (continuation.PROMPT_LIMIT, 29,962 characters) instead of A27's 2,000 - a separate opt-in, off
# until a person turns it on after its statement, which names A27. An action: it answers at no point and sends
# nothing; reset_message reads whether it stands on, and when it does not, a waiting message over 2,000 is cancelled.
# It requires nothing (v0.6.16-beta.3's audit of the registry for `requires`): it lengthens what reset_message and
# prompt_queue send, either one, so neither is a requirement - requiring one would turn on a feature a person who wants
# longer queued prompts never asked for. No capability of the registry before v0.6.16-beta.3 needs another; the pairs
# are new: the usage meter, which Wrap up near a limit and Pause near a limit require.
@cache
def _long_reset_message():
    from .engine.resetmessage import make_long as make_long_messages
    return CapabilityDef(
        id="long_reset_message",
        kind=CapabilityKind.ACTION,
        points=frozenset(),
        # Revision 2 (v0.6.15-beta): "Longer messages" - a queued prompt's too (engine/promptqueue.py). v0.6.23 (audit K2) adds
        # to `does` that plain text has the whole 29,962 and many quotes or emoji fewer, refused when written: no new revision -
        # what it lets a person do is the same, the sentence only says the command line's limit the send always had.
        revision=2,
        departs_from=("A27",),
        compat=None,
        ceilings=None,
        journal_prefix="longmsg",
        make=make_long_messages,
    )

# Open Codex on a notice (v0.6.18, the owner's list of 2026-10-21): while it stands on, a notice about one conversation
# offers Open Codex beside Open Dashboard, the Codex app's own link to that conversation (core's notify.codex_thread_uri,
# measured on Codex app 26.1007), opened by the card through notify.open_in_codex and by Windows' toast through the
# handler registered for `codex:` - and only where one is (control/opencodex.py reads Software\Classes\codex, never
# writes it). An action: core never asks it; the icon's surface says whether the button is offered, and core's
# notifier adds it. It departs from A28 (a button cancels one interruption or opens one page of the Dashboard), B16
# (Windows is asked only the listed content-free questions: the `codex:` key is read too) and F6 (explorer.exe, which
# opens the link, is not a listed process). The link only shows a conversation; nothing is sent (A1 kept).
@cache
def _open_codex_button():
    from .control.opencodex import make as make_open_codex_button
    return CapabilityDef(
        id="open_codex_button",
        kind=CapabilityKind.ACTION,
        points=frozenset(),
        revision=1,
        departs_from=("A28", "B16", "F6"),
        compat=None,
        ceilings=None,
        journal_prefix="opencdx",
        make=make_open_codex_button,
    )

# The compatibility report (v0.6.14 stage 3b, the plan's in-app report): this PC's own records written
# up as codex-compat-reporter writes them (report/records.py, evidence.py, document.py), shown whole in
# the Dashboard, saved where the person chooses, and sent to the project as a public pull request -
# through gh, the GitHub CLI the person installed, signed in as them - only after they type send. An
# action: it answers at no point, so core never asks it, nothing goes to Codex and no unit is spent; it
# stands on no compatibility capability, since a failing Codex is when a report matters most, and has no
# ceilings: one check or send at a time per home, and each send its own typed word for exactly the file
# and the writes shown, are its bounds (report/flow.py). It departs from B11 (gh reads the person's GitHub
# sign-in on the product's behalf), C1 and C2 (network work, by delegation, from a second shipped file),
# C3 (GitHub addresses beyond the two lists of releases), C8 (the person's GitHub identity and gh's own
# User-Agent), D1 (the report's counts go to the project), E8 (a hung gh, and one still running when the
# Dashboard's service ends, is ended), F3 (the file saved where the person chooses) and F6 (gh is not a
# listed process). It keeps G13 - a report grants nothing - and K5: a pause stops checking and sending.
@cache
def _compat_report():
    from .report import make as make_compat_report
    return CapabilityDef(
        id="compat_report",
        kind=CapabilityKind.ACTION,
        points=frozenset(),
        revision=1,
        departs_from=("B11", "C1", "C2", "C3", "C8", "D1", "E8", "F3", "F6"),
        compat=None,
        ceilings=None,
        journal_prefix="rpt",
        make=make_compat_report,
        codes=("built", "saved", "checked", "sent", "partial", "refused", "lost"),
    )

# In this order, which is also which answers first where two answer at one point; the action, which
# answers at none, last.
@cache
def _definitions():
    return (_start_with_codex(), _crash_restart(), _goal_continuation(), _queue_for_open(), _compact_continue(), _model_fallback(), _headless_run(), _other_sessions(), _marker_free(), _capacity_retry(), _structured_rules(),
                   _unknown_failure_budget(), _codex_gave_up(), _sign_in_retry(), _reset_credit(), _reset_message(), _early_reset(),
                   _once_more(), _send_now(), _parallel_dispatch(), _prompt_queue(), _empty_response(), _subagent_parent(), _keep_going(),
                   _usage_meter(), _usage_wrap_up(), _usage_pause(), _every_conversation(), _silent_continuation(), _codex_chat(), _idle_update_check(),
                   # v0.6.20 (the usage and token analytics; the 5-hour window started early; the courier; the account switch;
                   # #50's steer), before the wake timer, whose errand reads last at P8.
                   _usage_analytics(), _window_anchor(), _push_notices(), _status_feed(), _account_switch(), _steer_send(),
                   # v0.6.22: this PC's status in a folder the person syncs, and the other PCs' (engine/fleet.py).
                   _fleet_view(),
                   # v0.6.20 (Discussion #57): the power action after tasks a person picked, the one answer at P21.
                   _power_after_tasks(),
                   # v0.6.22: the resident courier, before the wake timer.
                   _local_api(), _telegram_remote(),
                   _wake_for_reset(),
                   # v0.6.22: what widens the loopback API: actions, core never asks them.
                   _local_api_actions(), _local_api_lan(), _telegram_continue(),
                   _open_codex_button(), _long_reset_message(),
                   _compat_report())
# Codex's own retry settings (stage 4's item 6): Attempts (6, 8, 10, 12, 16 or 20; 8 by default) for both of its built-in
# provider's retry keys, written at P8 and put back (engine/retries.py). MB failed on codex-cli 0.162.0-alpha.17.2 -
# Codex refuses any write under model_providers.openai - so it waits in WAITING: hidden, its statement unwritten. Made
# again on codex-cli 0.166.0-alpha.5.1 (2026-10-31), MB failed the same way: hidden because its measurement failed.
# v0.6.22 (plans/v0622-retry-settings-design.md): a new route - a provider of our own copying the built-in one with the
# Attempts, given as `-c` settings to the servers this product starts for its own turns and written nowhere - rests on
# MB2; MB stays the record of the plain route. Still hidden, because its measurement failed: on codex-cli
# 0.166.0-alpha.6 (2026-11-06) MB2 found that Codex refuses thread/resume (-32600) of a conversation made under the
# built-in openai provider under a provider of our own (modelProviderMismatch), though its scratch part held.
@cache
def _codex_retry_settings():
    from .engine.retries import ATTEMPTS as RETRY_ATTEMPTS
    from .engine.retries import DEFAULT_ATTEMPTS as RETRY_DEFAULT_ATTEMPTS
    from .engine.retries import make as make_retry_settings
    return CapabilityDef(
        id="codex_retry_settings",
        points=frozenset({Point.TICK}),
        revision=1,
        departs_from=("B3", "B4"),
        compat="engine_present",
        ceilings=Ceilings(per_day=1, per_conversation=1),
        journal_prefix="retry",
        make=make_retry_settings,
        options=(Option(OptionKey.ATTEMPTS, RETRY_ATTEMPTS, RETRY_DEFAULT_ATTEMPTS),),
        measurements=(Measurement.MB2,),
    )

# Open a waiting conversation in Codex (v0.6.19, issue #50). At P8, as an errand, a recovery or a scheduled message
# that waits only because the Codex app does not have its conversation open - core's record failing thread_available
# alone with the conversation known not loaded, one queue_for_open queued for when it is opened, or a message of the
# edition's own waiting at that gate - gets that exact conversation opened through Codex's own link (core's
# codex_link), once, only while the PC has been idle for the minutes chosen (2, 5 or 15; 5 by default), Windows has a
# `codex:` handler and the Codex app is running - unless Also start Codex is on (off by default). Nothing is sent here:
# the next check finds it loaded and sends as always. The caps are kept in `opens` (state/opens.py): ten minutes
# between opens, an hour a conversation, three a record, 24 a day (engine/opentarget.py). It departs from 0.5 (it
# wakes a conversation the app does not hold, through the app's own link), B16 (it asks Windows the last input time and
# reads the `codex:` handler), C4 (it acts on its own) and F6 (explorer opens the link); it keeps B13 - it simulates no
# input and drives no UI - and A11, since nothing is sent until core's own loaded check passes. It stands on
# loaded_state_detection, what says a conversation is not loaded, and rests on MOPEN. It waited in WAITING, hidden, until
# opening was measured to load a conversation (no narrower route: opening that loads nothing does nothing); MOPEN passed on
# codex-cli 0.165.0-alpha.1.2 (2026-10-29), so it is offered - and, as every capability resting on a measurement, shows
# the UNMEASURED warning on any other Codex until it is measured there (arming.warnings_for). It composes with queue_for_open (opening delivers what that queued) and leaves a conversation
# another session holds alone. Ceilings: the schema's, beside its own caps; it spends nothing.
@cache
def _open_to_send():
    from .engine.opentarget import DEFAULT_IDLE as OPEN_DEFAULT_IDLE
    from .engine.opentarget import IDLE_MINUTES as OPEN_IDLE_MINUTES
    from .engine.opentarget import OFF as OPEN_OFF
    from .engine.usage import SWITCH
    from .engine.opentarget import make as make_open_to_send
    return CapabilityDef(
        id="open_to_send",
        points=frozenset({Point.TICK}),
        revision=1,
        departs_from=("0.5", "B16", "C4", "F6"),
        compat="loaded_state_detection",
        ceilings=Ceilings(per_day=24, per_conversation=5),
        journal_prefix="open",
        make=make_open_to_send,
        codes=("opened", "loaded", "not_loaded"),
        options=(Option(OptionKey.OPEN_IDLE_MINUTES, OPEN_IDLE_MINUTES, OPEN_DEFAULT_IDLE),
                 Option(OptionKey.OPEN_START_CODEX, SWITCH, OPEN_OFF)),
        measurements=(Measurement.MOPEN,),
    )

# Continue inside the turn (v0.6.20, plans/v0619-design/D-stop-hook.md): a continuation of a short temporary failure
# carried inside the turn that failed, by this edition's Stop hook - a program Codex starts as the turn stops
# (gui/HookLauncher.cs, hook/handler.py) - in place of the watcher's queued message after the wait. The hook claims in
# core's file under core's claim's lock (engine/hookclaims.py): the watcher first, the hook passes; the hook first,
# core is held at P3 and at P11 (ledger.py) from a second continuation of the same interruption, and its units count
# in the caps on one conversation. Its declaration is written into this product's plugin copy only while it is on
# (control/hookplugin.py). It departs from A2 (a second channel: Codex's own hook answer, not `codex queue`), A5 (the
# claim is made by the hook's process, in the same transaction core's claim takes, not by core's claim), A26 (the
# continuation is carried as the hook's reason, not a queued message), B3 (Codex's state changes through the hook's
# declaration in the plugin copy) and F6 (Codex starts the hook's program, which is not a listed process). It stands on
# recovery_turn_tracking - the history it reads the failed turn from - and rests on M4 (a plugin's Stop hook runs after
# a failed turn, its row already written), M4B (Codex carries out the block: the turn goes on, without a console window)
# and MHK (the declaration's format on the engine in force). Hidden in WAITING until all three pass - and hidden because its
# measurement failed: on codex-cli 0.166.0-alpha.5.1 (2026-10-31) M4 found that Codex runs a plugin's Stop hook after a
# completed turn but none after a failed one, the turn this capability is for (MHK passed). Ceilings:
# core's own five a conversation a day, and 48 a day in all.
@cache
def _stop_hook():
    from .engine.hookclaims import make as make_stop_hook
    return CapabilityDef(
        id="stop_hook_continuation",
        points=frozenset({Point.GATES, Point.TICK}),
        revision=1,
        departs_from=("A2", "A5", "A26", "B3", "F6"),
        compat="recovery_turn_tracking",
        ceilings=Ceilings(per_day=48, per_conversation=CORE_DAILY_CAP),
        journal_prefix="shk",
        make=make_stop_hook,
        measurements=(Measurement.M4, Measurement.M4B, Measurement.MHK),
    )

# Switch to another saved account at a usage limit (v0.6.22, the owner's decisions of 2026-11-01;
# plans/v0622-account-autoswitch-design.md). The person saves their own other Codex accounts - Codex's own sign-in on a
# scratch home, or the account in use - each a copy of Codex's sign-in file sealed for the current Windows user
# (profiles.py, win/dpapi.py), shown only as a masked address and plan. At P8, once a recovery has waited for a usage
# limit five minutes, nothing runs or is queued anywhere, no other recovery waits or runs and nobody has used the PC
# for two minutes, it reads each saved account's usage on a scratch home, closes the Codex app as account_switch's
# Restart does, seals the file in use back into its profile, puts the chosen account's copy in its place in one rename,
# starts the app and reads the account; at P7, for fifteen minutes after a switch, it answers EARLY for the records
# waiting for a usage limit, and core reads live usage before it sends (engine/autoswitch.py, codex/swap.py,
# codex/authfile.py). At most ten switches a day, one attempt for each set of waiting records, never back to an account
# found exhausted until a reset still ahead; all exhausted, recovery waits as today. A sign-in Codex keeps outside a file
# (keyring, auto, ephemeral) fails closed. This is the one capability that reads Codex's sign-in file: every other one,
# and the standard edition, keep "never reads Codex's sign-in file, a token or a cookie" (B11) - and
# codex/protocol.FORBIDDEN_METHODS stays as it is: no token method is ever asked. It departs from A12 (a waiting
# usage-limit recovery is looked at before its reset, live usage still read first), B2 (Codex's auth.json is written),
# B3 (Codex's state changes outside its listed interfaces), B4 (account/read, on scratch homes too), B10 (each saved
# account's address and plan are kept, sealed), B11 (it reads and keeps sign-in files), C4 (it acts on its own), C9 (it
# reads usage when no recovery is due on that account), D2 (sealed sign-in copies kept beside the state), E8 (it ends the
# Codex app's process if Windows' request is not enough) and F6 (Codex's own `codex login` for Add an account). It
# requires account_switch, whose watch holds no recovery for a switch of this capability's (profiles.switched_to) and
# still holds for a change a person made. It stands on usage_probe and rests on MPROFILE and MSWAP. It waited hidden in
# WAITING until both passed; both passed on codex-cli 0.166.0-alpha.6 (2026-11-06), so it is offered, off until a person
# turns it on, with the UNMEASURED warning on any other Codex (arming.warnings_for). Ceilings: those of early_reset's EARLY.
# Revision 2 (v0.6.23 audit): the statement names the bound on its early looks (A-M7), and its stop text the one thing
# that still happens once it is off - a switch that did not finish is undone (A-M3, AutoSwitch.tend).
@cache
def _account_auto_switch():
    from .engine.autoswitch import make as make_account_auto_switch
    return CapabilityDef(
        id="account_auto_switch",
        points=frozenset({Point.TICK, Point.SCHEDULE}),
        revision=2,
        departs_from=("A12", "B2", "B3", "B4", "B10", "B11", "C4", "C9", "D2", "E8", "F6"),
        compat="usage_probe",
        ceilings=Ceilings(per_day=24, per_conversation=5),
        journal_prefix="autoswch",
        make=make_account_auto_switch,
        codes=("switched", "not_signed_in", "not_usable", "not_closed", "failed", "all_exhausted", "ceiling", "left",
               "not_put_back", "sweep_failed", "changed_under",
               "locked", "not_started", "engine_alive", "held",
               # v0.6.23 second round R1: the target's copy in, but who is signed in could not be read yet (swap.UNVERIFIED).
               "unverified",
               # v0.6.22 final: a person's own Switch to this account (engine/autoswitch.MANUAL_*, control/autoswitch.switch).
               "manual_switched", "manual_not_finished", "manual_not_done"),
        measurements=(Measurement.MPROFILE, Measurement.MSWAP),
        requires=("account_switch",),
    )

# Run on another Python version (v0.6.23, the owner's 2026-11-10). A person presses Check python.org, which reads the
# newest final release of each line in control/pythons.LINES live from python.org, and one button puts a version in use: its
# embeddable package from the one exact address, verified before a byte of it runs (its SHA-256, a safe unpacking into
# <home>\runtimes\<version>, the Python Software Foundation's signature, then every shipped module imported under it), named in
# one record that every launcher reads (chosen_runtime.py, gui/RuntimeChoice.cs), and taken up by the watcher at a restart it
# asks for. If the watcher does not come up, it is back on the bundled runtime by itself, and says so once. An action: core
# asks it nothing at any point but the launcher's question (control/pythons.supervised), and nothing here reaches Codex. It
# departs from B14 (a second runtime), C1 and C2 (network code, in the courier's package, for python.org), F3 (program files
# it fetched itself), F6 (the chosen interpreter is a process of its own) and I10 (a Python not pinned by a release).
# Offered only on an installation (`on_an_installation`): a source run has no bundled runtime to come back to.
@cache
def _python_choice():
    from .control.pythons import CODES as PYTHON_CODES
    from .control.pythons import make as make_python_choice
    return CapabilityDef(
        id="python_choice",
        kind=CapabilityKind.ACTION,
        points=frozenset(),
        revision=1,
        departs_from=("B14", "C1", "C2", "F3", "F6", "I10"),
        compat=None,
        ceilings=None,
        journal_prefix="pychoice",
        make=make_python_choice,
        codes=PYTHON_CODES,
    )

# The one gate for a capability that cannot work on any Codex measured so far (the owner's rule of 2026-10-16): each
# here, with the measurement that must pass first, is hidden - not in the registry this edition runs, so no row, no
# statement and no switch anywhere - until that measurement passes (measured.MEASURED), and then offered after
# DEFINITIONS. Its code and its probe stay in the tree. (v0.6.19: open_to_send's statement was written already, so a
# pass offers it whole - MOPEN's did, 2026-10-29; codex_retry_settings' is not.) v0.6.20: a tuple of measurements is
# several, every one of which must pass (Continue inside the turn: MHK, M4 and M4B). Waiting now: codex_retry_settings
# (MB2 failed) and stop_hook_continuation (M4 failed); open_to_send and account_auto_switch are offered.
@cache
def _waiting():
    return ((_codex_retry_settings(), Measurement.MB2), (_open_to_send(), Measurement.MOPEN),
               (_stop_hook(), (Measurement.MHK, Measurement.M4, Measurement.M4B)),
               # v0.6.22: the automatic account switch; MPROFILE and MSWAP passed on 2026-11-06, so it is offered.
               (_account_auto_switch(), (Measurement.MPROFILE, Measurement.MSWAP)))


def offered(measured) -> tuple:
    """The waiting capabilities `measured` (measured.MEASURED's shape) lets out: those whose measurements all passed."""
    def passed(measurement):
        return (measured.get(measurement) or (None,))[0] == Verdict.PASS
    return tuple(definition for definition, measurement in _waiting()
                 if all(passed(each) for each in (measurement if isinstance(measurement, tuple) else (measurement,))))


# Not in SHOWN_ORDER: `shown` puts it after every capability the order names, the last of the rare cases and expert settings.
@cache
def _installed_only():
    return (_python_choice(),)


def on_an_installation(root=None) -> tuple:
    """The capabilities only an installation can have: those for which a bundled runtime stands beside `app\\src`."""
    home = Path(__file__).resolve().parents[3] if root is None else Path(root)
    return _installed_only() if (home / "runtime" / "python.exe").is_file() else ()


# All historical definitions remain individually addressable for their later ports.
_DEFINITION_BUILDERS = {
    'START_WITH_CODEX': _start_with_codex,
    'CRASH_RESTART': _crash_restart,
    'MARKER_FREE': _marker_free,
    'GOAL_CONTINUATION': _goal_continuation,
    'QUEUE_FOR_OPEN': _queue_for_open,
    'HEADLESS_RUN': _headless_run,
    'OTHER_SESSIONS': _other_sessions,
    'COMPACT_CONTINUE': _compact_continue,
    'MODEL_FALLBACK': _model_fallback,
    'SILENT_CONTINUATION': _silent_continuation,
    'CODEX_CHAT': _codex_chat,
    'CAPACITY_RETRY': _capacity_retry,
    'STRUCTURED_RULES': _structured_rules,
    'UNKNOWN_FAILURE_BUDGET': _unknown_failure_budget,
    'CODEX_GAVE_UP': _codex_gave_up,
    'SIGN_IN_RETRY': _sign_in_retry,
    'RESET_CREDIT': _reset_credit,
    'RESET_MESSAGE': _reset_message,
    'EARLY_RESET': _early_reset,
    'ONCE_MORE': _once_more,
    'SEND_NOW': _send_now,
    'PARALLEL_DISPATCH': _parallel_dispatch,
    'PROMPT_QUEUE': _prompt_queue,
    'STEER_SEND': _steer_send,
    'EMPTY_RESPONSE': _empty_response,
    'SUBAGENT_PARENT': _subagent_parent,
    'KEEP_GOING': _keep_going,
    'EVERY_CONVERSATION': _every_conversation,
    'USAGE_METER': _usage_meter,
    'USAGE_WRAP_UP': _usage_wrap_up,
    'USAGE_PAUSE': _usage_pause,
    'IDLE_UPDATE_CHECK': _idle_update_check,
    'USAGE_ANALYTICS': _usage_analytics,
    'POWER_AFTER_TASKS': _power_after_tasks,
    'ACCOUNT_SWITCH': _account_switch,
    'WAKE_FOR_RESET': _wake_for_reset,
    'PUSH_NOTICES': _push_notices,
    'STATUS_FEED': _status_feed,
    'FLEET_VIEW': _fleet_view,
    'LOCAL_API': _local_api,
    'LOCAL_API_ACTIONS': _local_api_actions,
    'LOCAL_API_LAN': _local_api_lan,
    'TELEGRAM_REMOTE': _telegram_remote,
    'TELEGRAM_CONTINUE': _telegram_continue,
    'WINDOW_ANCHOR': _window_anchor,
    'LONG_RESET_MESSAGE': _long_reset_message,
    'OPEN_CODEX_BUTTON': _open_codex_button,
    'COMPAT_REPORT': _compat_report,
    'CODEX_RETRY_SETTINGS': _codex_retry_settings,
    'OPEN_TO_SEND': _open_to_send,
    'STOP_HOOK': _stop_hook,
    'ACCOUNT_AUTO_SWITCH': _account_auto_switch,
    'PYTHON_CHOICE': _python_choice,
    # Not the original's: Antigravity alone has two quotas.
    'POOL_SWITCH': lambda: _desktop_pool_switch(),
    'DEFINITIONS': _definitions,
    'WAITING': _waiting,
    'INSTALLED_ONLY': _installed_only,
}


def __getattr__(name):
    builder = _DEFINITION_BUILDERS.get(name)
    if builder is None:
        raise AttributeError(name)
    return builder()


def _desktop_meter():
    from .engine import meter
    return CapabilityDef(
        id="usage_meter", points=frozenset({Point.TICK}), revision=3,
        departs_from=("C4", "C9"), compat=None, target_bound=False,
        ceilings=Ceilings(per_day=1, per_conversation=1), journal_prefix="meter",
        make=meter.Meter, codes=("read", "unreadable", "warned", "app_closed"),
        options=(Option(OptionKey.POLL_MINUTES, meter.POLL_CHOICES, meter.DEFAULT_POLL, custom=(5, 60)),
                 Option(OptionKey.WARN_FIVE_HOUR, meter.PERCENTS, meter.DEFAULT_WARN, custom=(1, 100)),
                 Option(OptionKey.WARN_WEEKLY, meter.PERCENTS, meter.DEFAULT_WARN, custom=(1, 100)),
                 Option(OptionKey.WINDOW_FIVE_HOUR, (1, 2), 1),
                 Option(OptionKey.WINDOW_WEEKLY, (1, 2), 1)),
    )


def _desktop_pause():
    """usage_pause where no turn can be stopped: it holds what this product would send (revision 3)."""
    from .engine.limits import DEFAULT_PAUSE, PERCENTS, PERCENT_RANGE
    from .engine.pause import HoldNearLimit
    from .engine.wrapwords import ON, SWITCH
    return CapabilityDef(
        id="usage_pause", points=frozenset({Point.GATES, Point.TICK}), revision=3,
        departs_from=("C9",), compat=None, target_bound=False,
        ceilings=Ceilings(per_day=1, per_conversation=1), sends=False, journal_prefix="pause",
        make=HoldNearLimit, codes=("paused", "resumed"),
        options=(Option(OptionKey.PAUSE_FIVE_HOUR, PERCENTS, DEFAULT_PAUSE, custom=PERCENT_RANGE),
                 Option(OptionKey.PAUSE_WEEKLY, PERCENTS, DEFAULT_PAUSE, custom=PERCENT_RANGE),
                 Option(OptionKey.WINDOW_FIVE_HOUR, SWITCH, ON),
                 Option(OptionKey.WINDOW_WEEKLY, SWITCH, ON)),
        requires=("usage_meter",),
    )


def _desktop_prompt_queue():
    """prompt_queue where a message is text, and nothing takes one while a turn runs (revision 4): it waits here for the
    turn's end, and core sends it with its own checks."""
    from .engine.messages import make
    return CapabilityDef(
        id="prompt_queue", points=frozenset({Point.RECORDS}), revision=4,
        departs_from=("A8", "A17", "A26", "C4", "D2", "H6"), compat=None, target_bound=False,
        ceilings=Ceilings(per_day=60, per_conversation=CORE_DAILY_CAP), sends=True, journal_prefix="queue", make=make,
        codes=("due", "sent", "delivered", "unknown", "expired", "missed", "held", "superseded"),
    )


def _desktop_reset_message():
    """reset_message where a window is one of a quota pool's and the count is of its own readings (revision 3). Nothing
    takes a message back here, so a Pause departs from nothing."""
    from .engine.poolresets import make
    return CapabilityDef(
        id="reset_message", points=frozenset({Point.TICK, Point.RECORDS, Point.GATES}), revision=3,
        departs_from=("A8", "A17", "A26", "C4", "C9", "D2", "H6"), compat=None, target_bound=False,
        ceilings=Ceilings(per_day=20, per_conversation=4), sends=True, journal_prefix="resetmsg", make=make,
        codes=("due", "sent", "delivered", "unknown", "expired", "not_started", "gap", "gone"),
    )


def _desktop_early_reset():
    """early_reset where usage is two pools' and read in the background (revision 2: what it asks, and whom)."""
    from .engine.earlyreset import make_patient
    return replace(_early_reset(), revision=2, make=make_patient)


def _desktop_pool_switch():
    """Continue with another model from the other quota pool when a limit is reached (pool_switch)."""
    from .engine.poolswitch import (CODES, DEFAULT_LIMIT_ORDER, DEFAULT_MIN_PERCENT, LIMIT_ORDER_CHOICES,
                                    MIN_PERCENT_CHOICES, MIN_PERCENT_RANGE, RETURN_BACK, RETURN_CHOICES, make)
    return CapabilityDef(
        id="pool_switch",
        points=frozenset({Point.MODEL, Point.TICK}),
        revision=1,
        departs_from=("A12", "A32", "A33", "C9"),
        compat=None,
        target_bound=False,
        sends=True,
        ceilings=Ceilings(per_day=24, per_conversation=CORE_DAILY_CAP),
        journal_prefix="pswitch",
        make=make,
        codes=CODES,
        wordings=(WordingKey.POOL_SWITCH_TO_CLAUDE, WordingKey.POOL_SWITCH_TO_GEMINI),
        options=(
            Option(OptionKey.POOL_MIN_PERCENT, MIN_PERCENT_CHOICES, DEFAULT_MIN_PERCENT, custom=MIN_PERCENT_RANGE),
            Option(OptionKey.POOL_RETURN_MODE, RETURN_CHOICES, RETURN_BACK),
            Option(OptionKey.LIMIT_STEP_ORDER, LIMIT_ORDER_CHOICES, DEFAULT_LIMIT_ORDER),
        ),
    )


def _cli_sessions():
    from .engine.cli_sessions import make
    from .engine.cli_backend import CREDIT_OVERRIDE_FROM
    return CapabilityDef(
        id="other_sessions", points=frozenset({Point.SESSIONS}), revision=2,
        departs_from=("A2", "A11", "A15", "A30", "A32", "B3", "B4", "B6", "C9", "F6"),
        compat=None, target_bound=False, sends=True, unmeasured=CREDIT_OVERRIDE_FROM is None,
        ceilings=Ceilings(per_day=48, per_conversation=5), journal_prefix="sess", make=make,
        codes=tuple(str(word) for word in RunEnd),
        options=(Option(OptionKey.CEILING_HOURS, (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12), 1),),
    )


# The only capabilities available in the product.
def offered_registry(root=None):
    definitions = (
        _crash_restart(), _idle_update_check(), _push_notices(), _desktop_meter(), _desktop_pause(), _desktop_early_reset(), _desktop_pool_switch(), _send_now(),
        _desktop_reset_message(), _desktop_prompt_queue(), _usage_analytics(),
        replace(_capacity_retry(), revision=3), _cli_sessions(),
        replace(_start_with_codex(), measurements=()),
        _power_after_tasks(),
        _local_api(), _local_api_actions(), _local_api_lan(),
        _telegram_remote(), _telegram_continue(), _fleet_view(), _compat_report(),
        replace(_wake_for_reset(), measurements=()),
    ) + on_an_installation(root)
    return Registry(replace(definition, compat=None, target_bound=False) for definition in definitions)


REGISTRY = offered_registry()

# The order a person sees them in - the Dashboard's Advanced features page and every list arming.listing
# answers - which is not the order above: that one decides which answers first, and this one only what is
# read first. The owner's order, 2026-10-10 ("고급 기능 순서를 중요하고 많이 쓸만한거 순서대로 해줘. 그리고
# 호환성 보고서를 제일 위로 해줘"): the compatibility report at the top, then 1) what gets work going again
# after a usage limit with no hands, 2) what saves the person work, 3) the other common failures, 4) rare
# cases and expert settings. A measurement's warning never pushes a capability down. The owner approved the
# whole list again on 2026-10-31 ("이대로", before the final), the groups below. Every capability of
# DEFINITIONS appears here exactly once, and so may one waiting in WAITING, at the place it takes once offered
# (test_advanced_registry holds it).
SHOWN_ORDER = (
    "compat_report",
    # 2026-10-31, group 1: what gets work going again after a usage limit with no hands (what keeps the watcher
    # going, what starts the recovering, which conversations, and the continuations that need no marker).
    "start_with_codex", "crash_restart", "wake_for_reset", "every_conversation", "queue_for_open", "headless_run",
    "other_sessions", "marker_free_continuation", "reset_credit", "early_reset", "pool_switch",
    # 2026-11-04 (v0.6.22): the automatic account switch, shown here since MPROFILE and MSWAP passed (2026-11-06).
    "account_auto_switch", "window_anchor", "parallel_dispatch",
    # 2026-10-31, group 2: what saves the person work (messages, the usage meter and what serves it, what a person
    # is told and does about one conversation). open_to_send is shown once MOPEN passes.
    "reset_message", "long_reset_message", "keep_going", "prompt_queue", "usage_meter", "usage_wrap_up", "usage_pause",
    "push_notices",
    # 2026-11-05 (v0.6.22): what is told on a phone can be answered from it, beside the notices it uses.
    "telegram_remote", "telegram_continue",
    "send_now", "open_to_send", "open_codex_button", "codex_chat", "steer_send", "usage_analytics",
    # 2026-11-01 (Discussion #57): it spares the person waiting at the PC for the tasks they started to finish.
    "power_after_tasks",
    # 2026-10-31, group 3: the other common failures.
    "empty_response", "once_more_when_unsure", "capacity_retry", "model_fallback", "compact_continue", "codex_gave_up",
    "goal_continuation", "subagent_parent", "sign_in_retry", "unknown_failure_budget",
    # 2026-10-31, group 4: rare cases and expert settings. stop_hook_continuation is hidden (WAITING) until MHK, M4
    # and M4B pass and then takes this place.
    "silent_continuation", "stop_hook_continuation", "status_feed", "account_switch", "idle_update_check",
    # 2026-11-05 (v0.6.22): for a person with several PCs and a folder they sync: rare, and it restarts nothing.
    "fleet_view",
    "structured_rules",
    # 2026-11-05 (v0.6.22): what a person's own scripts and browser may read and do: rare and expert.
    "local_api", "local_api_actions", "local_api_lan")


def shown(registry) -> tuple:
    """`registry`'s capabilities in SHOWN_ORDER; any it does not name (a registry a test made) after
    them, in the registry's own order."""
    place = {capability: index for index, capability in enumerate(SHOWN_ORDER)}
    definitions = tuple(registry)
    return tuple(sorted(definitions, key=lambda definition: (place.get(definition.id, len(place)),
                                                             definitions.index(definition))))
