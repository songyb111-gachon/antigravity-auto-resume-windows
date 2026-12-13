"""The scanner every structural test reads the product's source through (`tests/srcscan.py`).

The structural tests assert absences - no second sender, no automation, no network, nothing
in the popup that can submit - and an absence is only as good as the list of files it was
looked for in. These hold that list to the package as it is on disk: every module, at any
depth, tracked; and they keep the suite from growing a new test that names one file again.
"""
from __future__ import annotations

import ast
import inspect
from pathlib import Path
import pkgutil
import sys
import unittest

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)        # srcscan lives next to this file

import srcscan  # noqa: E402
import antigravity_auto_resume  # noqa: E402
from antigravity_auto_resume import engine  # noqa: E402
# Not `windows`: it is a front since v0.6.10-alpha and defines nothing, so as a sample it
# would prove nothing. The adapter's class and its methods are in antigravity/transport.py (codex/transport.py's
# until the Codex adapters left the standard edition).
from antigravity_auto_resume.antigravity import transport  # noqa: E402
from antigravity_auto_resume.ui import tray
from antigravity_auto_resume.ui import popup as tray_popup
from antigravity_auto_resume.ui.popup import model as popup_model, window as popup_window  # noqa: E402


class ListingTests(unittest.TestCase):
    def test_every_python_file_under_src_is_tracked(self):
        """The scans list the package with `git ls-files`, so a module that exists but was
        never added is invisible to every one of them - to the privacy scan, the
        no-automation scan and the popup's envelope alike - while the suite, which imports
        from disk, runs it as if nothing were wrong. `git add` it, or delete it."""
        tracked = {path.resolve() for path in srcscan.package_files()}
        untracked = [srcscan.relative(path) for path in srcscan.on_disk() if path.resolve() not in tracked]
        self.assertEqual(untracked, [], "on disk under src/ but not tracked, so no structural test reads it")

    def test_the_listing_is_every_file_at_every_depth(self):
        listed = {srcscan.relative(path) for path in srcscan.package_files()}
        self.assertEqual(listed, {srcscan.relative(path) for path in srcscan.on_disk()})
        self.assertIn("auto_resume.py", listed)
        self.assertIn("antigravity_auto_resume/__init__.py", listed)
        self.assertGreater(len(listed), 30, "the listing itself looks wrong")

    def test_every_module_python_can_import_is_listed(self):
        importable = {srcscan.PACKAGE} | {
            info.name for info in pkgutil.walk_packages(antigravity_auto_resume.__path__, srcscan.PACKAGE + ".")}
        self.assertEqual(importable - set(srcscan.modules()), set())

    def test_the_listing_is_the_one_python_imports(self):
        """The scans read the tree the tests import, not some other copy on the path."""
        self.assertEqual(Path(antigravity_auto_resume.__file__).resolve(),
                         srcscan.modules()[srcscan.PACKAGE].resolve())
        self.assertEqual(srcscan.module_name(srcscan.SRC / "antigravity_auto_resume" / "cli.py"), "antigravity_auto_resume.cli")
        self.assertEqual(srcscan.files_of("antigravity_auto_resume.machine"),
                         [srcscan.modules()["antigravity_auto_resume.machine"]])
        # A package gives every file in it: since v0.6.10-alpha the popup is thirteen - fourteen
        # since v0.6.10 took the window's messages out of window.py, fifteen since v0.6.11 told a
        # screen reader what is in it, seventeen since v0.6.20 drew the icon's right-click menu there,
        # nineteen with `__init__` since v0.6.24 made its window the card (layers.py), twenty with the light (light.py) -
        # and a rule written about `tray_popup` covers all of them without naming one.
        self.assertEqual(len(srcscan.files_of("antigravity_auto_resume.ui.popup")), 20)
        self.assertIn(srcscan.modules()["antigravity_auto_resume.ui.popup.window"],
                      srcscan.files_of("antigravity_auto_resume.ui.popup"))


class TreeTests(unittest.TestCase):
    def test_qualified_names_are_the_ones_python_gives(self):
        for module in (engine, transport, popup_window):
            with self.subTest(module.__name__):
                tree = srcscan.package_asts()[srcscan.modules()[module.__name__]]
                found = {name for node, name in srcscan.qualnames(tree).items()
                         if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef))}
                defined = set()
                for _, value in inspect.getmembers(module):
                    if getattr(value, "__module__", None) != module.__name__:
                        continue
                    if inspect.isfunction(value):
                        defined.add(value.__qualname__)
                    elif inspect.isclass(value):
                        defined.add(value.__qualname__)
                        defined.update(member.__qualname__ for _, member in inspect.getmembers(value, inspect.isfunction)
                                       if member.__module__ == module.__name__)
                self.assertTrue(defined)
                self.assertLessEqual(defined, found)
                if module is engine:
                    # Not vacuous: a method inside a class is found. Since v0.6.10-alpha the
                    # engine is a package whose own file holds the loop, and `dispatch` lives
                    # in the mixin it moved to - so both are asked for, where each now is.
                    self.assertIn("Engine.tick", found)
                    inside = srcscan.package_asts()[srcscan.modules()[engine.__name__ + ".dispatch"]]
                    self.assertIn("DispatchMixin.dispatch",
                                  {name for node, name in srcscan.qualnames(inside).items()
                                   if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef,
                                                        ast.ClassDef))})

    def test_a_node_belongs_to_the_function_around_it(self):
        tree = ast.parse("def outer():\n    def inner():\n        call()\n    return inner\n"
                         "class C:\n    def m(self):\n        other()\n")
        names = srcscan.qualnames(tree)
        calls = {node.func.id: names[node] for node in ast.walk(tree)
                 if isinstance(node, ast.Call) and isinstance(node.func, ast.Name)}
        self.assertEqual(calls, {"call": "outer.<locals>.inner", "other": "C.m"})

    def test_imports_resolve_to_modules_and_say_when_they_run(self):
        # Until v0.6.10-alpha the countdown was imported from `.tray` - the import that made
        # the popup load the icon to draw a clock, and half of a cycle. It is `ui.words` now,
        # and since the split it is asked for by the one file that writes a line of text.
        popup = {(entry.target, entry.lazy) for entry in srcscan.imports(srcscan.modules()[popup_model.__name__])}
        self.assertIn(("antigravity_auto_resume.ui.words", False), popup)
        window = {(entry.target, entry.lazy) for entry in srcscan.imports(srcscan.modules()[popup_window.__name__])}
        self.assertIn(("antigravity_auto_resume.brand", False), window)        # from .. import brand
        self.assertIn(("ctypes", False), window)
        # The package's own file holds no code: it is what `tray_popup.<name>` still reads as,
        # and every import in it names a file beside it.
        top = {entry.target for entry in srcscan.imports(srcscan.modules()[tray_popup.__name__])}
        self.assertTrue(top)
        self.assertEqual({name for name in top if not name.startswith(tray_popup.__name__ + ".")},
                         {"__future__"})
        # Since v0.6.10-alpha the icon is a package too, and the popup is reached from the four
        # files that need it rather than from one - always inside a function, because building
        # a popup is what a click costs and the icon must not pay it to start.
        icon = {(entry.target, entry.lazy)
                for name in ("ui.tray.animation", "ui.tray.cards", "ui.tray.clicks",
                             "ui.tray.menu")
                for entry in srcscan.imports(srcscan.modules()["antigravity_auto_resume." + name])}
        self.assertIn(("antigravity_auto_resume.ui.popup", True), icon)      # inside a function
        self.assertNotIn(("antigravity_auto_resume", False), icon, "`from .. import x` names x, not the package")
        self.assertIn("antigravity_auto_resume.cli", srcscan.import_graph()["auto_resume"])
        self.assertIn("antigravity_auto_resume.ui.popup", srcscan.closure("antigravity_auto_resume.ui.tray"))
        self.assertNotIn("antigravity_auto_resume.ui.popup", srcscan.closure("antigravity_auto_resume.ui.tray", lazy=False))

    def test_an_import_loads_the_packages_above_what_it_names(self):
        """Importing `ui.popup.layout` runs `ui/__init__.py` first, whatever the statement
        spells, so what that file imports is reached as well - except by a module already
        inside `ui/`, for which it has run before."""
        known = {"p", "p.tray_popup", "p.ui", "p.ui.popup", "p.ui.popup.layout", "p.ui.card", "p.ui.card.view"}
        for importer, loaded in (("p.tray_popup", ["p.ui", "p.ui.popup"]),
                                 ("p.ui.card.view", ["p.ui.popup"]),
                                 ("p.ui", ["p.ui.popup"]),
                                 ("p.ui.popup", []),
                                 ("outside", ["p", "p.ui", "p.ui.popup"])):
            with self.subTest(importer):
                self.assertEqual(srcscan.implied_packages("p.ui.popup.layout", importer, known), loaded)
        self.assertEqual(srcscan.implied_packages("p.tray_popup", "p.ui.card.view", known), [])
        self.assertEqual(srcscan.ancestors("p.ui.popup.layout", {"p", "p.ui.popup"}), ["p", "p.ui.popup"])
        # On the tree as it is: the entry script is the one module outside the package, and
        # the package's own __init__.py is what it loads without naming it; and a module
        # outside `domain/` that imports from it loads `domain/__init__.py` with it.
        implied = {(srcscan.module_name(path), entry.target, entry.lazy, entry.internal)
                   for path in srcscan.package_files() for entry in srcscan.imports(path) if entry.implied}
        # Every subpackage, not one of them: v0.6.10-alpha made several, and the rule is the
        # same for each - a module outside it that imports from it loads its __init__ too.
        modules = srcscan.modules()
        packages = {name for name in modules
                    if any(other.startswith(name + ".") for other in modules)} - {srcscan.PACKAGE}
        self.assertIn(srcscan.PACKAGE + ".domain", packages, "domain/ is a package")
        expected = {("auto_resume", srcscan.PACKAGE, False, True)}
        for package in packages:
            for module, path in modules.items():
                # `module.startswith(package)` would be wrong, and was until v0.6.10-alpha made
                # a package whose name is a prefix of a module's: `mcpserver` is not inside
                # `mcp/`, and the day it was treated as though it were, this test asked for the
                # one implied import it should have asked for.
                if module == package or module.startswith(package + "."):
                    continue
                named = [entry for entry in srcscan.imports(path) if not entry.implied]
                direct_lines = {entry.line for entry in named if entry.target == package}
                for entry in named:
                    # Naming the package and a member together counts as one explicit
                    # import. A separate statement still implies loading the package.
                    if entry.target.startswith(package + ".") and entry.line not in direct_lines:
                        expected.add((module, package, entry.lazy, True))
        self.assertEqual(implied, expected)
        domain = srcscan.PACKAGE + ".domain"
        # Not vacuous: the module that reads identifiers through domain/ is store.validate
        # since the store became a package, and it does load domain/ with it.
        self.assertIn(srcscan.PACKAGE, srcscan.import_graph()["auto_resume"])
        self.assertIn(domain, srcscan.import_graph()[srcscan.PACKAGE + ".store.validate"])


class NoOneFileScanTests(unittest.TestCase):
    """A structural test that names one file stops checking the day the code in it moves, and
    passes while it does. New ones go through srcscan."""

    def suite_modules(self):
        """Every test module beside this one, parsed. Not named test*, so it is not collected."""
        for path in sorted(Path(_HERE).glob("test_*.py")):
            yield path, ast.parse(path.read_text(encoding="utf-8"))

    def test_no_test_reads_a_package_module_through_its_file(self):
        """`Path(control.__file__).read_text()` is the shape that reads an `__init__.py` holding
        nothing once `control` is a package. Comparing a module's path is fine; reading one
        module's text, or its whole source, to assert something about the code is not."""
        offenders = []
        for path, tree in self.suite_modules():
            modules = set()          # names bound to a module of the package
            for node in ast.walk(tree):
                if isinstance(node, ast.ImportFrom) and node.module == srcscan.PACKAGE:
                    modules.update(alias.asname or alias.name for alias in node.names)
                elif isinstance(node, ast.Import):
                    modules.update(alias.asname for alias in node.names
                                   if alias.asname and alias.name.startswith(srcscan.PACKAGE + "."))
            for node in ast.walk(tree):
                if not isinstance(node, ast.Call):
                    continue
                reader = getattr(node.func, "attr", getattr(node.func, "id", None))
                if reader in ("read_text", "read_bytes", "open"):
                    inside = list(ast.walk(node.func)) + [part for arg in node.args for part in ast.walk(arg)]
                    if any(isinstance(part, ast.Attribute) and part.attr == "__file__"
                           and isinstance(part.value, ast.Name) and part.value.id in modules for part in inside):
                        offenders.append("%s:%d reads a module by its __file__" % (path.name, node.lineno))
                elif reader in ("getsource", "getsourcelines") and node.args \
                        and isinstance(node.args[0], ast.Name) and node.args[0].id in modules:
                    offenders.append("%s:%d reads %s's whole source" % (path.name, node.lineno, node.args[0].id))
        self.assertEqual(offenders, [], "read the package through srcscan instead")

    def test_no_test_globs_the_package_one_directory_deep(self):
        offenders = []
        for path, tree in self.suite_modules():
            text = path.read_text(encoding="utf-8")
            for node in ast.walk(tree):
                if (isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute)
                        and node.func.attr in ("glob", "iterdir", "listdir")
                        and srcscan.PACKAGE in (ast.get_source_segment(text, node.func.value) or "")):
                    offenders.append("%s:%d" % (path.name, node.lineno))
        self.assertEqual(offenders, [], "a module in a subpackage would escape this scan without failing it")


if __name__ == "__main__":
    unittest.main()
