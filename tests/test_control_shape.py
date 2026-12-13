"""The control layer is one module and one class, however many files they are written in.

v0.6.10-alpha split `control.py` - 1,083 lines - into `control/`, ten files behind the name
every surface already used. `Control` is composed from eight mixins, the way `Store`, `Engine`
and `Tray` are, so no call site changed.

What every front is held to - it gives every name it gave, no import of it names a module that
is not there, a patch on it must reach something outside it - is in `tests/test_reexports.py`
and `tests/test_names.py`. What is here is this layer's own shape.

The two rules worth reading for what they say rather than what they check:

* **No two mixins define the same method.** That is not an error in Python; it is a silent
  choice made by the order the bases are listed in, and moving a method between files would
  change which one wins.
* **`actions.py` sends nothing.** The layer's whole safety claim is that a person asking for
  something changes a flag, a schedule or a budget, and that the watcher remains the only
  thing that hands anything to Codex. `preview.py` builds the message and does not send it,
  which is why it is its own file and not part of `actions`.
"""
from __future__ import annotations

import ast
import inspect
from pathlib import Path
import re
import sys
import unittest

_HERE = str(Path(__file__).resolve().parent)
for entry in (str(Path(_HERE).parent / "src"), _HERE):
    if entry not in sys.path:
        sys.path.insert(0, entry)

import srcscan  # noqa: E402
from antigravity_auto_resume import control  # noqa: E402
from antigravity_auto_resume.control import (actions, codexstart, layer, policy,  # noqa: E402
                                       poweraction, preview, records, seen, state, tools, watcher)

PACKAGE = "antigravity_auto_resume.control"

# The ten, in the order `__init__` imports them, which is their dependency order - and
# `wire`, the eleventh, which `__init__` does not import: the shapes the layer hands every
# surface, written down as types, imported by the tests that hold them to the goldens and by
# nothing that runs.
# v0.6.12 adds `poweraction`, the power action's file, below everything but the composition.
MODULES = ("errors", "state", "seen", "policy", "records", "preview", "actions",
           "codexstart", "watcher", "tools", "poweraction", "layer", "wire")

MIXINS = (state.StateMixin, seen.SeenMixin, policy.SettingsMixin, records.RecordsMixin,
          preview.PreviewMixin, actions.ActionsMixin, codexstart.CodexStartMixin,
          watcher.WatcherMixin, tools.ToolsMixin, poweraction.PowerActionMixin)

# What `Control` has, as the one class had it. Thirty-eight methods, counted the day the file
# was split; one added or taken away is a decision, and this is where it is made. v0.6.10 adds
# `launch_ends_with_job`: the MCP server's Start watcher asks it, to say how long its start lasts.
METHODS = {
    "__init__", "_confirm_watcher", "_described", "_launch_watcher", "_newest_failure", "_open",
    "_confirm_codex_start", "_seen_file", "_start_for_codex", "_watcher", "acknowledge_failure", "cancel_all_pending",
    # v0.6.11 stage 3: carrying out an armed advanced start-with-Codex route through WMI, and
    # the pause it and core's own start both stop for (control/codexstart.py).
    "_start_through_route", "_paused",
    "cancel_interruption", "cancel_thread", "clear_history", "describe_settings",
    "failure_seen_at", "failure_unseen", "get_settings", "get_status", "history",
    # v0.6.20 (standard J14): whether a sending nobody can confirm is still unseen - amber, not red (control/seen.py).
    "unconfirmed_unseen",
    "launch_ends_with_job",
    # v0.6.11: a task's row menu - postpone it, let a held one continue, a conversation's tier.
    "_postpone_until", "postpone", "release_hold", "set_thread_tier",
    # v0.6.16: Pending's Rescan and reconcile (issue #39), each waiting record judged by what the bridge hands in.
    "rescan_pending",
    # and Always or Never for its project, and observe only written into the state.
    "set_project_rule", "_bound_record", "_project_of", "_observe_only",
    # and what an administrator's policy keys hold, which every setting is read through.
    "managed",
    # v0.6.11: Don't postpone, and one conversation's own message - and Diagnostics' own tools, each
    # asked on request: the log searched, who may open the state folder, and a demo (control/tools.py).
    "unpostpone", "set_conversation_message", "validated_text", "_log_files", "search_logs",
    "state_access", "show_demo",
    # v0.6.17: and whether the watcher and the bridge run inside another app (control/tools.py).
    "host_app",
    # and which edition Codex's copy of this plugin is, asked from Diagnostics (control/watcher.py).
    "plugin_copy", "desktop_view", "desktop_suggestion",
    # and whether a setting takes a value of the person's own, which Custom... asks (control/policy.py).
    "check_setting",
    # v0.6.12: the power action after usage-limit recoveries - read, offered, armed only from the Dashboard,
    # turned off from anywhere, stopped for one batch, and ended and shown by the watcher (control/poweraction.py).
    "read_power_action", "power_view", "power_options", "_power_available", "_power_change",
    "arm_power_action", "disarm_power_action", "stop_power_countdown", "power_batch_end", "_fresh_nonce",
    "power_show",
    # and the countdown's own end, done or skipped under the one lock, and Windows' refusal remembered.
    "power_batch_finish", "power_refused",
    # v0.6.16-beta.3: one waiting recovery's words for this time, read and written from the Dashboard alone.
    "once_words", "set_once_words",
    # v0.6.16: a Save keeps the kinds of notice an edition registered that this process draws no box for.
    "_keep_unlisted_kinds",
    # v0.6.23 (audit C2): the stored settings an edit builds a whole list on, refused where they cannot be read now.
    "stored_settings",
    "list_pending", "preview_continuation", "request_retry_now", "reset_recovery_budget",
    "restore_defaults", "_strict_homes", "homes_view",
    # v0.6.18: the Codex home Settings > Advanced offers to watch too, and Not now for it (control/policy.py).
    "home_suggestion", "dismiss_home_suggestion", "set_enabled", "set_interruption_recovery", "set_startup_enabled",
    "set_thread_enabled", "settings_path", "start_for_codex", "start_watcher",
    "startup_enabled", "statistics", "stop_watcher", "timeline", "update_settings",
    "watcher_running",
    # v0.6.19 (the review of 2026-10-24): what would stop the watcher reading usage at a person's Retry now.
    "_not_checked",
    # v0.6.19 (the owner's decision of 2026-10-24): Rescan reads Codex's usage once for every recovery that waits.
    "_ask_usage_for_all",
}


def siblings(module: str) -> set:
    path = srcscan.modules()[PACKAGE + "." + module]
    found = set()
    for node in ast.walk(srcscan.package_asts()[path]):
        if isinstance(node, ast.ImportFrom) and node.level == 1 and node.module in MODULES:
            found.add(node.module)
    return found


class ShapeTests(unittest.TestCase):
    def test_the_eleven_are_all_there_and_nothing_else_is(self):
        listed = {srcscan.module_name(path).split(".")[-1] for path in srcscan.files_of(PACKAGE)}
        self.assertEqual(listed, set(MODULES) | {"control"})

    def test_each_file_uses_only_what_is_above_it(self):
        above = set()
        for module in MODULES:
            with self.subTest(module):
                self.assertLessEqual(siblings(module), above, "it uses a file below it")
            above.add(module)

    def test_the_order_in_the_file_is_the_order_here(self):
        source = srcscan.read(srcscan.modules()[PACKAGE])
        named = re.findall(r"^from \.(\w+) import", source, re.M)
        self.assertEqual(named, [module for module in MODULES if module in named])

    def test_nothing_here_is_called_settings(self):
        """`antigravity_auto_resume/settings.py` is the module this layer calls. A `control/
        settings.py` beside it would make every `from .. import settings` in the package a
        puzzle for a reader, whatever Python resolves it to - so the file is `policy.py`."""
        self.assertNotIn("settings", MODULES)
        self.assertFalse((Path(srcscan.modules()[PACKAGE]).parent / "settings.py").exists())
        self.assertIn("settings", srcscan.read(srcscan.modules()[PACKAGE + ".policy"]))

    def test_the_process_is_launched_in_one_file(self):
        holders = {name for name in MODULES
                   if "subprocess" in srcscan.read(srcscan.modules()[PACKAGE + "." + name])}
        self.assertEqual(holders, {"watcher"})


class CompositionTests(unittest.TestCase):
    def test_every_method_belongs_to_exactly_one_mixin(self):
        owners: dict[str, list[str]] = {}
        for mixin in MIXINS:
            for name, value in vars(mixin).items():
                if inspect.isfunction(value):
                    owners.setdefault(name, []).append(mixin.__name__)
        self.assertEqual({name: where for name, where in owners.items() if len(where) > 1}, {})

    def test_the_class_has_the_methods_it_had(self):
        have = {name for name, value in inspect.getmembers(control.Control, inspect.isfunction)
                if value.__module__.startswith(PACKAGE)}
        self.assertEqual(have, METHODS)

    def test_the_mixins_are_named_in_the_order_written_down(self):
        self.assertEqual([base.__name__ for base in control.Control.__bases__],
                         [mixin.__name__ for mixin in MIXINS])

    def test_the_composition_is_in_layer_not_in_the_front(self):
        self.assertEqual(control.Control.__module__, PACKAGE + ".layer")
        self.assertIs(layer.Control, control.Control)
        self.assertNotIn("class Control(", srcscan.read(srcscan.modules()[PACKAGE]))


class SafetyTests(unittest.TestCase):
    """What the split must not have loosened."""

    def imports_of(self, module: str) -> set:
        return {entry.target for entry in
                srcscan.imports(srcscan.modules()[PACKAGE + "." + module])}

    def test_only_preview_reaches_what_writes_a_message(self):
        """`continuation` builds the text the watcher sends. One file of this layer may import
        it, and that file's whole point is that it returns the text instead of handing it
        anywhere. Asked as an import rather than as a word, because half these files mention
        continuations in prose and none of the others may call one."""
        readers = {name for name in MODULES
                   if "antigravity_auto_resume.continuation" in self.imports_of(name)}
        self.assertEqual(readers, {"preview"})

    def test_the_actions_file_reaches_no_backend(self):
        """The file that holds every change a person can ask for imports nothing that could
        carry one to Codex."""
        for forbidden in ("continuation", "source", "engine"):
            with self.subTest(forbidden):
                self.assertNotIn("antigravity_auto_resume." + forbidden, self.imports_of("actions"))
        self.assertNotIn("subprocess", self.imports_of("actions"))
        # It does reach `windows`, for one name: `WakeEvent`, so that a change a person just
        # made is looked at on the next tick rather than in a minute. Waking the watcher is
        # not sending anything, and it is the only thing taken from there.
        taken = set()
        for node in ast.walk(srcscan.package_asts()[srcscan.modules()[PACKAGE + ".actions"]]):
            if isinstance(node, ast.ImportFrom) and node.module == "windows":
                taken |= {alias.name for alias in node.names}
        self.assertEqual(taken, {"WakeEvent"})

    def test_every_refusal_code_is_raised_from_the_file_that_owns_the_words(self):
        """`errors.py` holds the codes and the two refusal tables; a file that raises without
        them would be inventing a refusal no catalogue has a sentence for."""
        source = srcscan.read(srcscan.modules()[PACKAGE + ".errors"])
        self.assertIn("ERROR_CODES", source)
        self.assertIn("FALLBACK_CODE", source)
        for name in MODULES:
            text = srcscan.read(srcscan.modules()[PACKAGE + "." + name])
            if "ControlError(" in text and name != "errors":
                with self.subTest(name):
                    self.assertIn("from .errors import", text)


if __name__ == "__main__":
    unittest.main()
