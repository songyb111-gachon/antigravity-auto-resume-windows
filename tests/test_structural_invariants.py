"""Safety properties that used to rest on one file's text, asserted over the whole package.

Each of these was true because of where a line sat - `engine.py` held the only call that hands
a message to the backend, `codex/transport.py` the only argv that runs `codex queue`, `commands/base.py` the only
mention of `--last` - and nothing would have noticed a second one appearing in another
module. They are asserted here by qualified name across every tracked file (`srcscan`), so a
function that moves keeps its guarantee, and a second site anywhere fails.

The second half pins the names and paths other programs depend on. Some of those programs
are not in this repository at all: a launcher copied into a user's home by an older release
keeps running after this code is upgraded underneath it.
"""
from __future__ import annotations

import ast
import importlib
from pathlib import Path
import re
import sys
import guiscan
import unittest

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)        # srcscan lives next to this file

import srcscan  # noqa: E402

ROOT = srcscan.ROOT
SPAWNERS = {"Popen", "run", "call", "check_call", "check_output"}
# Everything in the standard library, or in Win32 through ctypes, that starts a process.
PROCESS_STARTERS = SPAWNERS | {
    "system", "popen", "startfile", "spawnl", "spawnle", "spawnlp", "spawnlpe", "spawnv", "spawnve",
    "spawnvp", "spawnvpe", "execl", "execle", "execlp", "execlpe", "execv", "execve", "execvp", "execvpe",
    "posix_spawn", "posix_spawnp", "create_subprocess_exec", "create_subprocess_shell",
    "ShellExecuteW", "ShellExecuteExW", "CreateProcessW"}
QUEUE_WORD = re.compile(r"\bqueue\b")
# The message flag as an argument: a token on its own, or after `queue` in a command line.
# "`codex queue` still offers --thread/--message" is a sentence, and does not match. The send spells
# `"--message=" + prompt`, read here as `--message={}` (one argument, so a message starting with "-"
# is the message, not an option).
MESSAGE_ARGUMENT = re.compile(r"^\s*--message(?:=\{\})?\s*$|\bqueue\s+(?:\S+\s+)*?--message\b")


def calls(predicate):
    """(file, qualified name, node) for every call in the package the predicate accepts."""
    found = []
    for path, tree in srcscan.package_asts().items():
        names = srcscan.qualnames(tree)
        for node in ast.walk(tree):
            if isinstance(node, ast.Call) and predicate(node):
                found.append((srcscan.relative(path), names[node], node))
    return found


def constants(node):
    return {value for _, value in srcscan.string_constants(node)}


def docstrings(tree):
    return {id(node.body[0].value) for node in ast.walk(tree)
            if isinstance(node, (ast.Module, ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef))
            and node.body and isinstance(node.body[0], ast.Expr)
            and isinstance(node.body[0].value, ast.Constant) and isinstance(node.body[0].value.value, str)}


def spelled(tree):
    """(node, text) for every string a tree spells, docstrings aside: a literal; an f-string,
    with each replacement field as {}; and a chain of pieces joined with +, the same way. A
    piece of an f-string or of a chain is read as part of it, not again on its own, so an
    argv spelled as `f"{exe} queue --thread {t} --message {m}"` reads as one command line."""
    skip, found = docstrings(tree), []

    def piece(node):
        if isinstance(node, ast.Constant) and isinstance(node.value, str):
            return node.value
        if isinstance(node, ast.JoinedStr):
            return "".join(piece(value) for value in node.values)
        if isinstance(node, ast.BinOp) and isinstance(node.op, ast.Add):
            return piece(node.left) + piece(node.right)
        return "{}"

    def textual(node):
        if isinstance(node, ast.JoinedStr) or (isinstance(node, ast.Constant) and isinstance(node.value, str)):
            return True
        return isinstance(node, ast.BinOp) and isinstance(node.op, ast.Add) and (
            textual(node.left) or textual(node.right))

    def visit(node):
        if id(node) in skip:
            return
        if textual(node):
            found.append((node, piece(node)))
            return
        for child in ast.iter_child_nodes(node):
            visit(child)

    visit(tree)
    return found


def scopes(tree):
    """Qualified name -> the node of that function or class; "" is the module."""
    names = srcscan.qualnames(tree)
    return {name: node for node, name in names.items()
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef))} | {"": tree}


def starts_a_process(node):
    return isinstance(node, ast.Call) and getattr(node.func, "attr", getattr(node.func, "id", None)) in PROCESS_STARTERS


# The one binding of what the one send is handed to (P5): core's backend, unless the edition's
# plug names a channel - asked through the plug core holds, so NULL hands back the backend itself.
SENDER_BINDING = "sender = self.plug.sender(current, self.backend)"


class OneSenderTests(unittest.TestCase):
    """The watcher is the only sender, and inside it one function sends."""

    def test_only_the_dispatch_hands_a_message_to_the_backend(self):
        """One call of a method named `send`, on anything, in the whole package - so an alias
        (`b = self.backend; b.send(...)`) is caught as well - and it is made on `sender`, which
        that function binds exactly once, to what the plug hands back for core's own backend.
        v0.6.11 moved the call from `self.backend` to that one name (P5): the edition's plug may
        name a channel there and nowhere else, and the send is still this call, after the one
        claim and the pre-send look, inside the launch guard."""
        sends = calls(lambda node: isinstance(node.func, ast.Attribute) and node.func.attr == "send")
        self.assertEqual([(where, name) for where, name, _ in sends],
                         [("antigravity_auto_resume/engine/dispatch.py", "DispatchMixin.dispatch")])
        receiver = sends[0][2].func.value
        self.assertIsInstance(receiver, ast.Name)
        self.assertEqual(receiver.id, "sender")
        path = srcscan.modules()["antigravity_auto_resume.engine.dispatch"]
        dispatch = scopes(srcscan.package_asts()[path])["DispatchMixin.dispatch"]
        bindings = [node for node in ast.walk(dispatch)
                    if isinstance(node, (ast.Assign, ast.AnnAssign, ast.AugAssign, ast.NamedExpr))
                    and any(isinstance(target, ast.Name) and target.id == "sender"
                            for target in (node.targets if isinstance(node, ast.Assign) else [node.target]))]
        self.assertEqual([ast.unparse(node) for node in bindings], [SENDER_BINDING])
        # Nor is `sender` bound any other way there: a loop, a `with ... as`, an argument.
        other = [node for node in ast.walk(dispatch)
                 if (isinstance(node, (ast.For, ast.comprehension)) and "sender" in ast.unparse(node.target))
                 or (isinstance(node, ast.withitem) and node.optional_vars is not None
                     and "sender" in ast.unparse(node.optional_vars))
                 or (isinstance(node, ast.arg) and node.arg == "sender")]
        self.assertEqual(other, [])

    def test_the_one_send_is_handed_to_a_worker_only_from_the_dispatch(self):
        """P12 (v0.6.15-beta): a send's receipt may be waited for on a worker. The send handed there is still the
        one, bound in the dispatch: exactly one reference to `sender.send` that is not a call, in the whole package,
        and it is an argument of the dispatch's one hand-over (`self._launched`), after the claim and the look."""
        innermost = {}
        for path, tree in srcscan.package_asts().items():
            where = srcscan.relative(path)
            for name, scope in scopes(tree).items():
                called = {id(node.func) for node in ast.walk(scope) if isinstance(node, ast.Call)}
                for node in ast.walk(scope):
                    if (isinstance(node, ast.Attribute) and node.attr == "send" and id(node) not in called
                            and isinstance(node.ctx, ast.Load)):
                        # Each reference once, under the innermost scope that holds it.
                        known = innermost.get(id(node))
                        if known is None or len(name) > len(known[1]):
                            innermost[id(node)] = (where, name, ast.unparse(node))
        found = sorted(innermost.values())
        self.assertEqual(found, [("antigravity_auto_resume/engine/dispatch.py", "DispatchMixin.dispatch", "sender.send")])
        path = srcscan.modules()["antigravity_auto_resume.engine.dispatch"]
        dispatch = scopes(srcscan.package_asts()[path])["DispatchMixin.dispatch"]
        handed = [node for node in ast.walk(dispatch) if isinstance(node, ast.Call)
                  and any(isinstance(argument, ast.Attribute) and ast.unparse(argument) == "sender.send"
                          for argument in node.args)]
        self.assertEqual([ast.unparse(node.func) for node in handed], ["self._launched"])

    def test_the_launch_pool_calls_only_what_it_is_handed(self):
        """engine/launches.py waits for receipts on workers, which never ask the plug, log, announce, move a record or
        use the engine's store: it names none of them, and of the store it opens, only the launch guard and close."""
        path = srcscan.modules()["antigravity_auto_resume.engine.launches"]
        tree = srcscan.package_asts()[path]
        names = {node.id for node in ast.walk(tree) if isinstance(node, ast.Name)}
        attributes = {node.attr for node in ast.walk(tree) if isinstance(node, ast.Attribute)}
        for word in ("plug", "log", "announce", "moved", "transition"):
            with self.subTest(word):
                self.assertNotIn(word, names)
                self.assertNotIn(word, attributes)
        on_store = sorted({node.attr for node in ast.walk(tree) if isinstance(node, ast.Attribute)
                           and isinstance(node.value, ast.Name) and node.value.id == "store"})
        self.assertEqual(on_store, ["close", "submission_guard"])
        self.assertNotIn("self.store", ast.unparse(tree))
        imported = sorted({alias.name for node in ast.walk(tree) if isinstance(node, (ast.Import, ast.ImportFrom))
                           for alias in node.names})
        self.assertEqual(imported, ["annotations", "threading", "time"])

    def test_the_plugs_sender_is_asked_once_in_the_whole_package(self):
        """A second question to the plug about the sender would be a second way for a channel to
        reach a send. The one there is, is the binding above."""
        asked = calls(lambda node: isinstance(node.func, ast.Attribute) and node.func.attr == "sender")
        self.assertEqual([(where, name, ast.unparse(node)) for where, name, node in asked],
                         [("antigravity_auto_resume/engine/dispatch.py", "DispatchMixin.dispatch",
                           SENDER_BINDING.split(" = ", 1)[1])])

    def test_a_route_for_a_conversation_not_held_is_asked_once_and_carried_out_once(self):
        """P16 (v0.6.11 stage 3b): the route a plug names where core would wait for the app is
        asked in one place and called in one place - after the one claim and the pre-send look,
        inside the launch guard - and core's own backend is never handed one. From v0.6.15-beta it is asked
        in one more place, the watch, only whether a continuation queued for opening stays queued: there it is
        compared with QUEUE_FOR_OPEN, and nothing it answers is ever called."""
        asked = calls(lambda node: isinstance(node.func, ast.Attribute) and node.func.attr == "unloaded")
        self.assertEqual([(where, name) for where, name, _ in asked],
                         [("antigravity_auto_resume/engine/foropen.py", "ForOpenMixin._open_reason"),
                          ("antigravity_auto_resume/engine/routes.py", "RoutesMixin._unloaded"),
                          ("antigravity_auto_resume/engine/routes.py", "RoutesMixin._unheld"),
                          # v0.6.16-beta.4: P16 for a conversation another Codex session holds (TO_SESSION).
                          ("antigravity_auto_resume/engine/tosession.py", "ToSessionMixin._session")])
        resumed = calls(lambda node: isinstance(node.func, ast.Attribute) and node.func.attr == "resume")
        self.assertEqual([(where, name) for where, name, _ in resumed],
                         [("antigravity_auto_resume/engine/routes.py", "RoutesMixin._resume_unloaded")])
        self.assertEqual(ast.unparse(resumed[0][2].func.value), "route")

    def test_nothing_injects_items_into_a_conversation(self):
        """v0.6.15-beta: Codex's thread/inject_items writes items into a conversation - a subagent's among them - and
        neither edition ever calls it: a parent hears of its subagents in its own continuation (the advanced
        engine/subagent.py), and nothing is ever written to a subagent. No source file of either names it."""
        root = Path(__file__).resolve().parents[1]
        named = sorted(str(path.relative_to(root)) for folder in (root / "src", root / "advanced" / "src")
                       for path in folder.rglob("*") if path.suffix in (".py", ".ps1", ".js", ".cs")
                       and "inject_items" in path.read_text(encoding="utf-8", errors="replace"))
        self.assertEqual(named, [])

    def test_no_place_spawns_the_queue_process(self):
        """`codex queue` was started with a message in one function (codex/transport.py's Backend.send) and asked
        for `--help` in one more. Both left the standard edition with the Codex adapter in step 7 of the runtime
        switch (the advanced edition's codex/legacy/transport.py, held by its own tests), so no process here names
        `queue` at all."""
        spawns = calls(lambda node: getattr(node.func, "attr", getattr(node.func, "id", None)) in SPAWNERS
                       and "queue" in constants(node))
        self.assertEqual([(where, name) for where, name, _ in spawns], [])

    def test_every_function_that_starts_a_process_and_names_the_queue_is_known(self):
        """The spawn above, found by its literal, is only the shape it has today. An argv built
        in a variable first, or a whole command line in one string, has no `"queue"` inside
        the call; so every function that starts a process is read whole, and the ones that
        spell `queue` anywhere - a token, a command line, an f-string - are exactly these: none, since the Codex
        adapter's send, help probe and queue withdrawal left the standard edition (step 7)."""
        found = set()
        for path, tree in srcscan.package_asts().items():
            names, texts = srcscan.qualnames(tree), spelled(tree)
            for scope in {names[node] for node in ast.walk(tree) if starts_a_process(node)}:
                node = scopes(tree)[scope]
                inside = {id(child) for child in ast.walk(node)} if scope else {
                    id(child) for child in ast.walk(tree) if names[child] == ""}
                if any(id(text_node) in inside and QUEUE_WORD.search(text) for text_node, text in texts):
                    found.add((srcscan.relative(path), scope))
        self.assertEqual(found, set())

    def test_the_message_argument_is_spelled_only_where_the_queue_is_run(self):
        """However the argv reaches the process - built here, in a helper, in a constant -
        it spells `--message`. The two places that did - the Codex send and the flags its help probe required -
        left the standard edition with the Codex adapter (step 7)."""
        found = set()
        for path, tree in srcscan.package_asts().items():
            names = srcscan.qualnames(tree)
            found |= {(srcscan.relative(path), names[node]) for node, text in spelled(tree)
                      if MESSAGE_ARGUMENT.search(text)}
        self.assertEqual(found, set())

    def test_last_is_named_only_to_be_refused(self):
        """Exact conversation identity, never `--last`: the only place the package spells it is
        the sentence that refuses anything but a canonical UUID."""
        found = []
        for path, tree in srcscan.package_asts().items():
            names = srcscan.qualnames(tree)
            raised = {id(child) for node in ast.walk(tree) if isinstance(node, ast.Raise)
                      for child in ast.walk(node)}
            found += [(srcscan.relative(path), names[node], id(node) in raised)
                      for node, value in srcscan.string_constants(tree) if "--last" in value]
        # Where the command line checks a thread id, which is commands/base.py since cli.py's
        # command bodies became commands/ in v0.6.10-alpha. Still one place, still refusing.
        self.assertEqual(found, [("antigravity_auto_resume/commands/base.py", "canonical_thread_id", True)])


class ProcessTests(unittest.TestCase):
    # Every module that imports subprocess, and why. An adapter that runs something, or a
    # module that only names its exception type. A module leaving this list is a deletion to
    # make here; a module joining it is a new way to start a process, and needs a reason.
    SUBPROCESS = {
        # v0.6.10-alpha: windows.py was these and codex/pairing.py, and the platform under them, in one file; the
        # pairing's process inventory left subprocess in v0.6.24 final for one Toolhelp snapshot (win/kernel.py).
        "antigravity_auto_resume/antigravity/quota.py": "the Antigravity adapter: `agy usage --json`, a finite "
                                                        "hidden read of the quota that starts no turn",
        "antigravity_auto_resume/pwsh.py": "the one place PowerShell is run",
        "antigravity_auto_resume/control/watcher.py": "starts the watcher, detached (a lazy import in start_watcher)",
        "antigravity_auto_resume/win/apart.py": "starts the watcher from a script that then ends, so that Antigravity's "
                                          "quit does not take it along (run as a file of its own)",
        "antigravity_auto_resume/startup.py": "starts an entry point once more with remote debugging off, where Windows "
                                        "started it with it on (a lazy import in again_without_remote_debug)",
        "antigravity_auto_resume/ui/tray/dashboard.py": "opens the settings window from the icon",
        "antigravity_auto_resume/notify.py": "catches SubprocessError from pwsh.run",
        "antigravity_auto_resume/codex_link.py": "since v0.6.16 hands a Codex conversation link to explorer.exe "
                                           "(open_in_codex; in notify.py until v0.6.18)",
        "antigravity_auto_resume/shortcut.py": "catches SubprocessError from pwsh.run",
        # The Diagnostics page's refresh of the Antigravity Desktop compatibility data (the maintainer, 2026-12-14):
        # this installation's own bootstrap with -Compatibility, hidden, as v0.6.26's compat/evaluator.py ran it.
        "antigravity_auto_resume/compat/desktopdata.py": "runs this installation's bootstrap -Compatibility, hidden "
                                                         "(refresh_from_main)",
    }

    def test_subprocess_is_imported_only_by_the_adapters_listed(self):
        importers = {srcscan.relative(path) for path in srcscan.package_files()
                     if any(entry.target == "subprocess" or entry.target.startswith("subprocess.")
                            for entry in srcscan.imports(path))}
        self.assertEqual(importers, set(self.SUBPROCESS))


class EntryPointTests(unittest.TestCase):
    """Names another program calls. Moving one is a change to that program too."""

    ENTRY_POINTS = (
        # (module, name, a file that calls it by that name, the text it calls it with)
        ("antigravity_auto_resume.cli", "main", "src/auto_resume.py", "from antigravity_auto_resume.cli import main"),
        ("antigravity_auto_resume.cli", "main", "scripts/plugin_setup.py", "from antigravity_auto_resume.cli import main"),
        ("antigravity_auto_resume.controlcli", "main", "gui/SettingsApp.cs", "from antigravity_auto_resume.controlcli import main;"),
        ("antigravity_auto_resume.controlcli", "main", "gui/Dashboard.cs", "from antigravity_auto_resume.controlcli import main;"),
        ("antigravity_auto_resume.controlcli", "serve", "gui/Dashboard.cs", " serve\";"),
        ("antigravity_auto_resume.mcpserver", "main", "gui/McpLauncher.cs", "from antigravity_auto_resume.mcpserver import main;"),
        ("antigravity_auto_resume.app", "App", "scripts/plugin_setup.py", "from antigravity_auto_resume.app import App"),
        ("antigravity_auto_resume.config", "Paths", "scripts/plugin_setup.py", "config.Paths("),
        ("antigravity_auto_resume.control", "Control", "scripts/plugin_setup.py", "control.Control("),
    )

    def test_every_entry_point_is_where_its_callers_look(self):
        for module, name, caller, spelled in self.ENTRY_POINTS:
            with self.subTest(module=module, name=name, caller=caller):
                self.assertIn(spelled, (ROOT / caller).read_text(encoding="utf-8"),
                              "the caller no longer names it this way; update this table with it")
                self.assertTrue(callable(getattr(importlib.import_module(module), name, None)))

    def test_the_messages_shim_answers_the_older_setup_scripts(self):
        """Every release up to v0.6.4 ships a scripts/plugin_setup.py that imports
        `antigravity_auto_resume.messages` and calls `messages.text(key)`, and the uninstaller's
        tests run v0.5.3's against this package. The sentences live in l10n now; `messages`
        is a one-line shim, and nothing in the package imports it."""
        from antigravity_auto_resume import l10n, messages
        self.assertIs(messages.text, l10n.message)
        importers = {srcscan.relative(path) for path in srcscan.package_files()
                     if any(entry.target == "antigravity_auto_resume.messages" for entry in srcscan.imports(path))}
        self.assertEqual(importers, set())

    def test_the_bridge_still_answers_to_serve(self):
        """The window starts the bridge as `... controlcli main serve` and talks to it for as
        long as it is open."""
        from antigravity_auto_resume import controlcli
        self.assertEqual(controlcli.build_parser().parse_args(["serve"]).command, "serve")


class PinnedPathTests(unittest.TestCase):
    """Paths that are contracts with something outside the package."""

    def test_the_paths_the_launcher_requires_are_files(self):
        """`scripts/watcher_launcher.py` accepts a directory as an installation only if these
        two exist. Its copy is installed into the user's home and is not replaced when the
        application is: an OLDER installed launcher reads these paths from a NEWER
        installation. Turning either into a package, or moving it, makes that launcher refuse
        to start the watcher at the next sign-in - for every existing installation."""
        tree = ast.parse((ROOT / "scripts" / "watcher_launcher.py").read_text(encoding="utf-8"))
        usable = next(node for node in ast.walk(tree) if isinstance(node, ast.FunctionDef) and node.name == "_usable")
        required = []
        for node in ast.walk(usable):
            if isinstance(node, ast.Call) and getattr(node.func, "attr", None) == "is_file":
                parts, value = [], node.func.value
                while isinstance(value, ast.BinOp) and isinstance(value.op, ast.Div):
                    parts.insert(0, value.right.value)
                    value = value.left
                required.append("/".join(parts))
        self.assertEqual(sorted(required), sorted(["src/auto_resume.py", "src/antigravity_auto_resume/cli.py"]))
        tracked = set(srcscan.tracked())
        for relative in required:
            with self.subTest(relative):
                self.assertTrue((ROOT / relative).is_file(), relative)
                self.assertIn(relative, tracked)

    def test_the_entry_script_and_the_cli_stay_files(self):
        """In users' HKCU Run values (the entry script) and in installed launchers (both)."""
        self.assertTrue((ROOT / "src" / "auto_resume.py").is_file())
        self.assertFalse((ROOT / "src" / "auto_resume").exists())
        self.assertEqual(srcscan.files_of("antigravity_auto_resume.cli"),
                         [srcscan.modules()["antigravity_auto_resume.cli"]])
        self.assertEqual(srcscan.relative(srcscan.modules()["antigravity_auto_resume.cli"]), "antigravity_auto_resume/cli.py")

    def test_files_other_programs_name_are_where_they_look(self):
        """The release and the bootstrap check the archive for mcpserver.py; the bootstrap asks
        whether an installation exists by controlcli.py; the settings window keys its
        strings cache on five files by name, and hashes "-" for one that is missing -
        silently serving a stale language."""
        names = {
            ".github/workflows/release.yml": ["payload/app/src/antigravity_auto_resume/mcpserver.py"],
            "scripts/bootstrap.ps1": ["payload/app/src/antigravity_auto_resume/mcpserver.py",
                                      "antigravity_auto_resume\\controlcli.py"],
        }
        for consumer, spelled in names.items():
            text = (ROOT / consumer).read_text(encoding="utf-8")
            for name in spelled:
                with self.subTest(consumer=consumer, name=name):
                    self.assertIn(name, text)
                    self.assertTrue((ROOT / "src" / name.replace("payload/app/src/", "").replace("\\", "/")).is_file())
        stamp = re.search(r'foreach \(string name in new\[\] \{([^}]*)\}\)',
                          guiscan.settings())
        stamped = re.findall(r'"([^"]+)"', stamp.group(1))
        self.assertEqual(stamped, ["interface.py", "l10n.py", "settings.py", "config.py", "controlcli.py"])
        for name in stamped:
            self.assertTrue((ROOT / "src" / "antigravity_auto_resume" / name).is_file(), name)


# Step 7 of the runtime switch: the standard edition carries no Codex code. Each rule below is over every tracked
# module, so a Codex adapter brought back anywhere - under any name, by a lazy import too - is seen.
CODEX_PACKAGE = re.compile(r"^antigravity_auto_resume\.codex(\.|$)")
# TODO(port): the Codex reader (LocalSource and what it reads) stays under codex/ only because the engine tests drive
# the engine through the simulated Codex home; no product module imports it (the first rule), and it goes when those
# tests move to the Desktop's fakes.
READER = "antigravity_auto_resume/codex/"
# What still names Codex's home, and why. Both wait for the maintainer's decision on the extra Codex homes (Settings'
# homes card, homes.py, homefind.py, win/userenv.py); config.py's LEGACY_PROFILE_DIRS also refuses `.codex` and
# `.codex-auto-resume` as this product's home on purpose, so it never writes into Codex's folder or Codex Auto
# Resume's.
CODEX_HOME_HOLDERS = {"antigravity_auto_resume/config.py": "codex_home() and the profile folders refused as a home",
                      "antigravity_auto_resume/win/userenv.py": "the account's CODEX_HOME, read for the extra homes"}


def _code_strings(tree):
    """Every string constant of the code, docstrings left out: a sentence about Codex is history, not a read."""
    docstrings = set()
    for node in ast.walk(tree):
        if isinstance(node, (ast.Module, ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)) and node.body:
            first = node.body[0]
            if isinstance(first, ast.Expr) and isinstance(first.value, ast.Constant):
                docstrings.add(id(first.value))
    return [value for node, value in srcscan.string_constants(tree) if id(node) not in docstrings]


def _names_codex_home(value):
    return "CODEX_HOME" in value or re.search(r"(^|[\\/])\.codex$", value) is not None


class NoCodexTests(unittest.TestCase):
    def test_no_standard_module_imports_a_codex_package(self):
        found = sorted({(srcscan.relative(path), entry.target) for path in srcscan.package_files()
                        for entry in srcscan.imports(path)
                        if CODEX_PACKAGE.match(entry.target) and not srcscan.relative(path).startswith(READER)})
        self.assertEqual(found, [], "a standard module imports the Codex package")

    def test_no_standard_module_names_codex_exe(self):
        found = sorted(srcscan.relative(path) for path, tree in srcscan.package_asts().items()
                       if not srcscan.relative(path).startswith(READER)
                       and any("codex.exe" in value.lower() for value in _code_strings(tree)))
        self.assertEqual(found, [], "a standard module names codex.exe in its code")

    def test_only_the_extra_homes_read_codex_home(self):
        found = {srcscan.relative(path) for path, tree in srcscan.package_asts().items()
                 if not srcscan.relative(path).startswith(READER)
                 and any(_names_codex_home(value) for value in _code_strings(tree))}
        self.assertEqual(found, set(CODEX_HOME_HOLDERS), "CODEX_HOME or ~/.codex is read somewhere new, or "
                                                          "left a holder this list still names")

    def test_each_rule_sees_what_it_forbids(self):
        """Not vacuous: each rule, given a module that breaks it, finds it."""
        tree = ast.parse('"""A docstring naming codex.exe and CODEX_HOME is history."""\n'
                         'import os\nPATH = os.environ.get("CODEX_HOME")\nEXE = "Codex.exe"\nHOME = "~/.codex"\n')
        strings = _code_strings(tree)
        self.assertNotIn("A docstring naming codex.exe and CODEX_HOME is history.", strings)
        self.assertTrue(any("codex.exe" in value.lower() for value in strings))
        self.assertEqual(sorted(value for value in strings if _names_codex_home(value)), ["CODEX_HOME", "~/.codex"])
        self.assertFalse(_names_codex_home("~/.codex-auto-resume"))
        for target in ("antigravity_auto_resume.codex", "antigravity_auto_resume.codex.transport"):
            self.assertTrue(CODEX_PACKAGE.match(target), target)
        for target in ("antigravity_auto_resume.codex_link", "antigravity_auto_resume.compat"):
            self.assertFalse(CODEX_PACKAGE.match(target), target)


if __name__ == "__main__":
    unittest.main()
