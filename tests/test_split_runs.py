"""The suite in parts is the suite: scripts/test_parts.py, and the workflows that run it.

The owner asked for the suite to run in parts wherever it runs (2026-09-28), on one condition: the same
result a whole run gives. What is held here:

* DiscoveredSuiteTests - for every suite and every part count a workflow uses, the parts together are
  exactly the tests `unittest discover` finds, each once, and a part loads its files in discover's order.
  Loaded in fresh interpreters: importing every test module into this one would put other files' import
  side effects into whichever part runs this test, which is the kind of sharing the split must not have.
* DealTests - the deal is a partition, the same every time, and balanced by the recorded durations.
* LaneDurationsTests - each lane is dealt by its own seconds, then by the figure for every lane, then
  round-robin; a recorded run writes its own lane; and each lane's parts come out about even.
* SecondsFileTests - --seconds writes a run's seconds to a file of their own and leaves the durations as
  they are; --merge-seconds takes such files, a folder of them as `gh run download` leaves one, into the
  durations exactly as --record-durations takes the same seconds, and refuses what is not one.
* WorkerTests - a real worker on a small suite records each test id's outcome as unittest reports it, and
  the whole run - `unittest discover` itself, the run the parts are compared with - records the same.
* PartTests - every suite of a part runs, and the part fails after the last if any of them failed.
* CompareTests - a part run alone is held to a whole run on its own files, and a difference in parts run
  at once names its part and the run that checks it alone.
* LaneTests - what each lane runs, and with what on the path.
* WorkflowPartsTests - test.yml and release.yml run every part of every lane, and what a lane checks
  once still runs once.
* MainTreeTests - test.yml's main-tree job runs the release's lane on dev's tree with every Korean
  source taken off, as main and the release will hold it.
* WorkflowSecondsTests - every job of test.yml that runs a part keeps that part's seconds as an artifact,
  failed or not, under a name no other job of the run has, with the read access the workflow has.

The comparison of a whole run with a parallel one, test id by test id, is in CONTRIBUTING.md; it takes
as long as the suite, so it is a command rather than a test. It was made on both editions' lanes.
tests/data/durations.json holds each lane's seconds on GitHub's runners; its `about` names the runs they
came from. They were read from CI's job logs, where a test with a docstring was credited to the file after
it; every part CI runs now keeps its own seconds, as the runner measured them, for --merge-seconds.
"""
from __future__ import annotations

import ast
import importlib.util
import itertools
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))

import languages  # noqa: E402

WORKFLOWS = ROOT / ".github" / "workflows"
DISABLED_WORKFLOWS = ROOT / ".github" / "workflows-disabled"
RUNNER = ROOT / "scripts" / "test_parts.py"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def _runner():
    spec = importlib.util.spec_from_file_location("test_parts_under_test", RUNNER)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


parts = _runner()


def workflow(name: str) -> str:
    path = WORKFLOWS / name
    if not path.is_file():
        path = DISABLED_WORKFLOWS / name
    return path.read_text(encoding="utf-8")


def job(source: str, name: str) -> str:
    start = re.search(r"(?m)^  %s:\s*$" % re.escape(name), source)
    if not start:
        raise AssertionError("job %s not found" % name)
    rest = source[start.end():]
    end = re.search(r"(?m)^  [A-Za-z0-9_-]+:\s*$", rest)
    return rest[:end.start()] if end else rest


def step(source: str, name: str) -> str:
    start = source.index("- name: %s\n" % name)
    end = source.find("\n      - name:", start)
    return source[start:] if end < 0 else source[start:end]


def excluded_parts(text: str) -> dict[str, set[int]]:
    """The parts the matrix's `exclude` drops for each edition. The expression has two answers, the one for a
    quick run and the one for the others, and both must drop the same parts: a quick run is no reason to
    run a part the whole matrix leaves out."""
    found = re.search(r"(?m)^\s*exclude: '(.+)'\s*$", text)
    if not found:
        return {}
    answers = []
    for answer in found.group(1).split("||"):
        dropped: dict[str, set[int]] = {}
        for edition, part in re.findall(r'\{"edition":"(\w+)","part":(\d+)\}', answer):
            dropped.setdefault(edition, set()).add(int(part))
        answers.append(dropped)
    if any(answer != answers[0] for answer in answers):
        raise AssertionError("a quick run and a whole one exclude different parts: %s" % answers)
    return answers[0]


def declared_parts(text: str, edition: str | None = None) -> int:
    """PARTS in a job, and the matrix's part list, which must be 1..PARTS. A job whose PARTS is one number
    is a whole job's; test.yml's test job gives each edition its own (`matrix.edition == 'x' && 'N' || 'M'`),
    so it is asked for an edition, and the matrix's list, less the parts excluded for that edition, must be
    1..that edition's PARTS."""
    listed = re.search(r"(?m)^\s*part: \[([0-9, ]+)\]\s*$", text)
    count = re.search(r"(?m)^\s*PARTS: (.+?)\s*$", text)
    if not (listed and count):
        raise AssertionError("no part list or no PARTS")
    plain = re.fullmatch(r'"(\d+)"', count.group(1))
    if plain:
        if edition is not None or excluded_parts(text):
            raise AssertionError("one PARTS for every edition, but an edition is named or a part excluded")
        wanted = int(plain.group(1))
    else:
        by_edition = re.fullmatch(r"\$\{\{ matrix\.edition == '(\w+)' && '(\d+)' \|\| '(\d+)' \}\}", count.group(1))
        if not by_edition or edition is None:
            raise AssertionError("PARTS %s is not a number nor one per edition" % count.group(1))
        wanted = int(by_edition.group(2) if edition == by_edition.group(1) else by_edition.group(3))
    numbers = [int(value) for value in listed.group(1).split(",")
               if int(value) not in excluded_parts(text).get(edition, set())]
    if numbers != list(range(1, wanted + 1)):
        raise AssertionError("the part list %s, less the parts excluded, is not 1..PARTS=%s%s"
                             % (numbers, wanted, " for %s" % edition if edition else ""))
    return wanted


def edition_parts(text: str) -> dict[str, int]:
    """Each edition's part count in test.yml's test job."""
    editions = re.search(r"(?m)^        edition: \[([^\]]+)\]\s*$", text).group(1)
    return {name.strip(): declared_parts(text, name.strip()) for name in editions.split(",")}


def documented_counts() -> set[int]:
    """The part counts CONTRIBUTING.md tells a contributor to run on their own machine."""
    text = (ROOT / "docs" / "CONTRIBUTING.md").read_text(encoding="utf-8")
    return {int(value) for value in re.findall(r"test_parts\.py[^\n`]*?--(?:parallel |part \d+/|parts )(\d+)", text)}


def counts_used() -> list[int]:
    """Every part count a workflow uses, every count CONTRIBUTING.md shows, and 1: the whole suite as
    one part."""
    tests = workflow("test.yml")
    return sorted({1, *edition_parts(job(tests, "test")).values(), declared_parts(job(tests, "main-tree")),
                   declared_parts(job(workflow("release.yml"), "test")),
                   declared_parts(job(workflow("sync-ko.yml"), "test"))} | documented_counts())


class DiscoveredSuiteTests(unittest.TestCase):
    def test_every_count_used_splits_every_suite_into_exactly_the_discovered_tests(self):
        counts = counts_used()
        self.assertGreater(max(counts), 1)
        self.assertTrue(documented_counts() - {1}, "the counts CONTRIBUTING.md shows are no longer read")
        done = subprocess.run([sys.executable, str(RUNNER), "--check", "--counts", ",".join(map(str, counts))],
                              cwd=str(ROOT), capture_output=True, stdin=subprocess.DEVNULL, timeout=900,
                              creationflags=NO_WINDOW)
        answer = json.loads(done.stdout.decode("utf-8").strip().splitlines()[-1])
        suites = {entry["suite"]: entry for entry in answer["suites"]}
        self.assertEqual(sorted(suites), ["advanced/tests", "tests"], answer)
        for suite, entry in suites.items():
            with self.subTest(suite):
                self.assertNotIn("error", entry, entry.get("error"))
                self.assertGreater(entry["tests"], 100 if suite == "tests" else 10)
                self.assertTrue(entry["unique"], "discover finds one id twice in %s" % suite)
                self.assertTrue(entry["same_order"], "the files loaded one by one are not what discover finds")
                self.assertEqual(entry["wrong"], [])
        self.assertEqual(done.returncode, 0, answer)

    def test_the_files_dealt_are_the_files_discover_imports(self):
        for suite in ("tests", "advanced/tests"):
            with self.subTest(suite):
                listed = sorted(path.name for path in (ROOT / suite).glob("test*.py"))
                self.assertEqual(parts.suite_files(suite), listed)
                self.assertIn("test_split_runs.py", parts.suite_files("tests"))


class DealTests(unittest.TestCase):
    FILES = ["tests/test_%s.py" % letter for letter in "abcdefghij"]

    def test_every_lane_in_every_count_used_is_a_partition(self):
        for lane in parts.LANES:
            files, seconds = parts.lane_files(lane), parts.load_durations(lane)
            for count in counts_used():
                with self.subTest(lane=lane, count=count):
                    dealt = parts.deal(files, count, seconds)
                    self.assertEqual(len(dealt), count)
                    self.assertTrue(all(dealt), "a part with nothing in it")
                    together = [name for part in dealt for name in part]
                    self.assertEqual(sorted(together), sorted(files))
                    self.assertEqual(len(set(together)), len(together))
                    for part in dealt:
                        self.assertEqual(part, [name for name in files if name in part], "a part out of order")

    def test_no_two_suites_of_a_lane_hold_one_test_id(self):
        """A part that runs both refuses itself ("ran in two suites of one part"), so two files of one name with one test
        in common stay green only while the deal keeps them apart: main-tree (5) went red on 2026-12-19 for a file nobody
        had touched, when a new one moved the deal."""
        def written(suite):
            found = set()
            for name in parts.suite_files(suite):
                tree = ast.parse((ROOT / suite / name).read_text(encoding="utf-8"))
                found |= {"%s.%s.%s" % (name[:-3], group.name, test.name)
                          for group in tree.body if isinstance(group, ast.ClassDef)
                          for test in group.body if isinstance(test, ast.FunctionDef) and test.name.startswith("test")}
            return found
        held = {suite: written(suite) for suite in {suite for lane in parts.LANES.values() for suite, _ in lane}}
        self.assertGreater(min(map(len, held.values())), 500)            # the scan reads what it was written for
        for lane, suites in parts.LANES.items():
            for (first, _), (second, _) in itertools.combinations(suites, 2):
                self.assertEqual(sorted(held[first] & held[second]), [], lane)

    def test_the_same_files_and_durations_deal_the_same_way(self):
        seconds = {name: float(len(name) % 7) for name in self.FILES}
        first = parts.deal(self.FILES, 3, seconds)
        again = parts.deal(list(reversed(self.FILES)), 3, dict(reversed(list(seconds.items()))))
        self.assertEqual([sorted(part) for part in first], [sorted(part) for part in again])

    def test_the_longest_go_first_to_the_part_with_least(self):
        seconds = {"tests/test_a.py": 10, "tests/test_b.py": 9, "tests/test_c.py": 2, "tests/test_d.py": 1}
        self.assertEqual(parts.deal(sorted(seconds), 2, seconds),
                         [["tests/test_a.py", "tests/test_d.py"], ["tests/test_b.py", "tests/test_c.py"]])

    def test_files_never_measured_count_as_the_median_and_go_to_the_lightest_part(self):
        """Until v0.6.22 they went round-robin from part 1 after the measured ones, whatever each part held."""
        seconds = {"tests/test_a.py": 5}
        self.assertEqual(parts.deal(self.FILES[:5], 2, seconds),
                         [["tests/test_a.py", "tests/test_c.py", "tests/test_e.py"],
                          ["tests/test_b.py", "tests/test_d.py"]])
        # A heavy part 1 gets none of the new files; the median (10) weighs each of them.
        seconds = {"tests/test_a.py": 100, "tests/test_b.py": 10, "tests/test_c.py": 1}
        self.assertEqual(parts.deal(self.FILES[:6], 2, seconds),
                         [["tests/test_a.py"],
                          ["tests/test_b.py", "tests/test_c.py", "tests/test_d.py", "tests/test_e.py",
                           "tests/test_f.py"]])

    def test_no_part_may_be_empty_or_count_below_one(self):
        with self.assertRaises(SystemExit):
            parts.deal(self.FILES[:2], 3, {})
        with self.assertRaises(SystemExit):
            parts.deal(self.FILES, 0, {})

    def test_the_recorded_durations_name_only_files_that_are_there(self):
        document = json.loads(parts.DURATIONS.read_text(encoding="utf-8"))
        present = {name for lane in parts.LANES for name in parts.lane_files(lane)}
        self.assertLessEqual(set(document["seconds"]), present)
        self.assertGreater(len(document["seconds"]), len(present) // 2, "most files were never measured")
        self.assertEqual(sorted(document["lanes"]), sorted(parts.LANES), "a lane with no table of its own")
        for lane, table in document["lanes"].items():
            with self.subTest(lane):
                self.assertLessEqual(set(table), set(parts.lane_files(lane)), "a file the lane does not run")
                self.assertGreater(len(table), len(parts.lane_files(lane)) // 2, "most files were never measured")
                self.assertEqual(parts.seconds_table(table), table, "an entry that is not a number of seconds")

    def test_a_part_is_read_as_k_of_n(self):
        self.assertEqual(parts.parse_part("2/8"), (2, 8))
        for wrong in ("0/4", "5/4", "2", "a/b", ""):
            with self.subTest(wrong), self.assertRaises(Exception):
                parts.parse_part(wrong)


class LaneDurationsTests(unittest.TestCase):
    """Each lane is dealt by its own seconds. One table for every lane - the medians over all of them - left
    the advanced lane's four parts 21 to 41 minutes long on GitHub's runners (dev's CI run 37056482710),
    where the standard lane's took 19 to 29: a file can take one lane far longer than another, as
    tests/test_neutral_plug.py takes 1305 s with the advanced package beside core and 841 s without it."""

    # The longest part of a lane, at most parts.SPREAD times its shortest, by the lane's own table. Dealt by
    # the one table for every lane, the parts today's lane tables predict are 1.21 times apart in the
    # standard lane, 1.24 in the advanced one and 1.45 in the release one; dealt by each lane's own, under
    # 1.01 in all three. These are the tables' figures: measured, the one table's release deal came out
    # 1.30 times apart on dev's CI run 37056482710 and 1.12 in v0.6.12-alpha's release run 37061200703.
    # --refresh-seconds refuses a table by the same check (parts.uneven_lanes).

    def durations(self, document) -> Path:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        path = Path(folder.name, "durations.json")
        path.write_text(json.dumps(document), encoding="utf-8")
        return path

    def test_a_lane_takes_its_own_table_then_the_figure_for_every_lane(self):
        path = self.durations({
            "seconds": {"tests/test_a.py": 1, "tests/test_b.py": 9, "tests/test_c.py": -1},
            "lanes": {"advanced": {"tests/test_a.py": 10, "tests/test_c.py": 2, "tests/test_d.py": True,
                                   "tests/test_e.py": "5", "tests/test_f.py": -3},
                      "release": [1, 2], "nowhere": {"tests/test_a.py": 99}}})
        self.assertEqual(parts.load_durations("advanced", path),
                         {"tests/test_a.py": 10.0, "tests/test_b.py": 9.0, "tests/test_c.py": 2.0})
        for lane in ("standard", "release", None):
            with self.subTest(lane):
                self.assertEqual(parts.load_durations(lane, path), {"tests/test_a.py": 1.0, "tests/test_b.py": 9.0})
        self.assertEqual(parts.read_durations(path)[1], {"advanced": {"tests/test_a.py": 10.0, "tests/test_c.py": 2.0},
                                                         "release": {}})
        # The file of v0.6.12-alpha, with one table for every lane, is read as it was.
        self.assertEqual(parts.load_durations("advanced", self.durations({"seconds": {"tests/test_a.py": 4}})),
                         {"tests/test_a.py": 4.0})
        for wrong in ([1, 2], {"seconds": "no"}, "not json"):
            with self.subTest(wrong=wrong):
                broken = self.durations(wrong)
                if wrong == "not json":
                    broken.write_text("{", encoding="utf-8")
                self.assertEqual(parts.load_durations("advanced", broken), {})
        self.assertEqual(parts.read_durations(path.with_name("absent.json")), ({}, {}))

    def test_the_runner_deals_each_lane_by_its_own_table(self):
        """One file as long as all the rest together goes alone into part 1 of 2: a different file in each
        lane's table, and the figure for every lane where a lane has no table."""
        files = parts.lane_files("advanced")
        first, last = parts.lane_files("standard")[0], files[-1]
        self.assertEqual(set(files), set(parts.lane_files("standard")) | set(parts.lane_files("release")))
        path = self.durations({"seconds": dict({name: 1 for name in files}, **{first: 1000}),
                               "lanes": {"advanced": {last: 1000, first: 1}}})
        worker = lambda suite, names, env, verbose: (0, b"", {"ok": True, "outcomes": {}, "counts": {"run": 1}})

        class Child:
            def __init__(self, argv, **options):
                Path(argv[argv.index("--report") + 1]).write_text(
                    json.dumps({"ok": True, "outcomes": {}, "counts": {"run": 1}}), encoding="utf-8")
                self.returncode = 0

            def poll(self):
                return 0

        said = []
        with mock.patch.object(parts, "DURATIONS", path), mock.patch.object(parts, "say", said.append):
            for lane, alone in (("advanced", last), ("standard", first), ("release", first)):
                with self.subTest(lane):
                    self.assertEqual(parts.run_part(lane, 1, 2, worker=worker)["files"], [alone])
                    with mock.patch.object(parts.subprocess, "Popen", Child):
                        self.assertEqual(parts.run_parallel(lane, 2)[0]["deal"][0], [alone])
            self.assertEqual(parts.main(["--list", "--lane", "advanced", "--parts", "2"]), 0)
        self.assertIn("part 1 of 2, lane advanced: 1 files, 1000 s measured, 0 not measured", said)
        self.assertIn("  %s  1000.0 s" % last, said)

    def test_a_recorded_run_writes_its_own_lane_and_keeps_the_rest(self):
        a, b, c = parts.lane_files("standard")[:3]
        gone = "tests/test_no_such_file_any_more.py"
        path = self.durations({"seconds": {a: 1.0, gone: 5.0},
                               "lanes": {"standard": {a: 2.0, b: 3.0, gone: 4.0}, "release": {a: 7.0}}})

        def record(lane, seconds):
            merged = {"ok": True, "outcomes": {}, "counts": {"run": 1}, "seconds": seconds}
            with mock.patch.object(parts, "DURATIONS", path), mock.patch.object(parts, "say"), \
                    mock.patch.object(parts, "run_part", return_value=merged) as ran:
                self.assertEqual(parts.main(["--lane", lane, "--part", "1/4", "--record-durations"]), 0)
            self.assertEqual(ran.call_args[0][:3], (lane, 1, 4))
            return json.loads(path.read_text(encoding="utf-8"))

        # A lane with no table yet gets one; the figures for every lane take what they lacked, and keep
        # what they had; a file no lane runs is dropped from every table.
        document = record("advanced", {b: 30.04, c: 40.0})
        self.assertEqual(document["lanes"], {"advanced": {b: 30.0, c: 40.0}, "release": {a: 7.0},
                                             "standard": {a: 2.0, b: 3.0}})
        self.assertEqual(document["seconds"], {a: 1.0, b: 30.0, c: 40.0})
        self.assertIn("The advanced lane's table", document["about"])
        # A lane's table keeps the files the run did not include.
        document = record("standard", {a: 9.0})
        self.assertEqual(document["lanes"]["standard"], {a: 9.0, b: 3.0})
        self.assertEqual(document["lanes"]["advanced"], {b: 30.0, c: 40.0})
        self.assertEqual(document["seconds"], {a: 1.0, b: 30.0, c: 40.0})

    def test_each_lanes_parts_take_about_as_long_as_each_other(self):
        """At every count a workflow deals a lane into, by the lane's own seconds."""
        tests = workflow("test.yml")
        editions = edition_parts(job(tests, "test"))
        counts = {"standard": sorted({editions["standard"], declared_parts(job(workflow("sync-ko.yml"), "test"))}),
                  "advanced": [editions["advanced"]],
                  "release": sorted({declared_parts(job(tests, "main-tree")),
                                     declared_parts(job(workflow("release.yml"), "test"))})}
        self.assertEqual(sorted(counts), sorted(parts.LANES), "a lane no workflow deals")
        self.assertEqual(parts.SPREAD, 1.2)
        self.assertEqual(parts.uneven_lanes(counts), [])


class SecondsFileTests(unittest.TestCase):
    """--seconds writes a run's seconds per file - what --record-durations would record - to a file of their
    own and leaves the durations alone. CI keeps one for each part, `gh run download <run> -p 'seconds-*'
    -D <folder>` leaves a folder for each, and --merge-seconds takes them into the durations by
    --record-durations' rules. Read from the job logs instead, a test with a docstring was credited to the
    file after it."""

    RUN = "37056482710"

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.a, self.b, self.c, self.d = parts.lane_files("standard")[:4]
        self.gone = "tests/test_no_such_file_any_more.py"
        self.before = {"seconds": {self.a: 1.0, self.gone: 5.0},
                       "lanes": {"standard": {self.a: 2.0, self.b: 3.0, self.gone: 4.0}, "release": {self.a: 7.0}}}

    def durations(self, name: str) -> Path:
        path = self.folder / name
        path.write_text(json.dumps(self.before), encoding="utf-8")
        return path

    def finish(self, argv, seconds, path, part="1/4", ok=True, run=RUN):
        """main() as a part's run ends, `seconds` what the part measured, `run` GitHub's run id if any."""
        merged = {"ok": ok, "outcomes": {}, "counts": {"run": 1}, "seconds": dict(seconds), "part": part}
        with mock.patch.object(parts, "DURATIONS", path), mock.patch.object(parts, "say"), \
                mock.patch.object(parts, "run_part", return_value=merged), mock.patch.dict(os.environ):
            os.environ.pop("GITHUB_RUN_ID", None)
            if run:
                os.environ["GITHUB_RUN_ID"] = run
            return parts.main(argv)

    def keep(self, lane, python, part, seconds, run=RUN) -> Path:
        """One part's seconds file where `gh run download` puts it: in a folder named for its artifact."""
        out = self.folder / "downloaded" / ("seconds-%s-%s-%s" % (lane, python, part)) / "seconds.json"
        self.finish(["--lane", lane, "--part", "%s/4" % part, "--seconds", str(out)], seconds,
                    self.folder / "untouched.json", part="%s/4" % part, run=run)
        return out

    def merge(self, path, *given):
        said = []
        with mock.patch.object(parts, "DURATIONS", path), mock.patch.object(parts, "say", said.append):
            code = parts.main(["--merge-seconds"] + [str(name) for name in given])
        return code, said

    @staticmethod
    def tables(path: Path) -> dict:
        document = json.loads(path.read_text(encoding="utf-8"))
        return {key: document[key] for key in ("seconds", "lanes")}

    def test_a_run_writes_its_seconds_and_leaves_the_durations_as_they_are(self):
        path = self.durations("durations.json")
        before = path.read_bytes()
        out = self.folder / "artifact" / "seconds.json"
        self.assertEqual(self.finish(["--lane", "advanced", "--part", "2/4", "--seconds", str(out)],
                                     {self.b: 30.04, self.c: 40.0}, path, part="2/4"), 0)
        self.assertEqual(path.read_bytes(), before)
        self.assertEqual(json.loads(out.read_text(encoding="utf-8")), {
            "lane": "advanced", "parts": 4, "part": "2/4", "python": sys.version.split()[0], "run": self.RUN,
            "seconds": {self.b: 30.04, self.c: 40.0}})
        # A failed part timed its files too; off GitHub's runners there is no run to name.
        self.assertEqual(self.finish(["--lane", "standard", "--part", "1/4", "--seconds", str(out)], {self.a: 2.5},
                                     path, ok=False, run=None), 1)
        document = json.loads(out.read_text(encoding="utf-8"))
        self.assertEqual((document["lane"], document["seconds"]), ("standard", {self.a: 2.5}))
        self.assertNotIn("run", document)
        self.assertEqual(path.read_bytes(), before)

    def test_merging_a_runs_parts_writes_what_record_durations_writes(self):
        recorded, merged = self.durations("recorded.json"), self.durations("merged.json")
        self.assertEqual(self.finish(["--lane", "advanced", "--part", "1/4", "--record-durations"],
                                     {self.b: 30.04, self.c: 40.0, self.d: 0.5}, recorded), 0)
        self.keep("advanced", "3.13", 1, {self.b: 30.04})
        self.keep("advanced", "3.13", 2, {self.c: 40.0, self.d: 0.5})
        code, said = self.merge(merged, self.folder / "downloaded")
        self.assertEqual(code, 0)
        self.assertIn("lane advanced: 3 files timed, written into its table", said)
        self.assertEqual(self.tables(merged), self.tables(recorded))
        self.assertEqual(self.tables(merged)["lanes"], {"advanced": {self.b: 30.0, self.c: 40.0, self.d: 0.5},
                                                        "release": {self.a: 7.0}, "standard": {self.a: 2.0, self.b: 3.0}})
        self.assertIn("The advanced lane's table was last written by --merge-seconds from 2 seconds files of CI run "
                      "%s," % self.RUN, json.loads(merged.read_text(encoding="utf-8"))["about"])

    def test_several_jobs_and_lanes_are_each_lanes_median_by_the_same_rules(self):
        """A file timed by a job for each Python takes their median in its lane, and the lanes are taken in
        LANES' order, as --record-durations would take them one after the other: the figure for every lane
        that a file lacked is the first lane's."""
        for python, figure in (("3.13", 60.0), ("3.14", 20.0), ("3.15", 10.0)):
            self.keep("standard", python, 1, dict({self.a: figure}, **({self.b: 3.33} if python == "3.13" else {})))
        for python, figure in (("3.13", 6.0), ("3.15", 4.0)):
            self.keep("advanced", python, 3, {self.c: figure, self.b: 99.0, self.gone: 1.0})
        alone = self.folder / "release.json"
        alone.write_text(json.dumps({"lane": "release", "run": "37046753377", "seconds": {
            self.d: 8.0, self.a: -1, self.b: True, self.c: "5"}}), encoding="utf-8")
        merged = self.durations("merged.json")
        code, said = self.merge(merged, self.folder / "downloaded", alone)
        self.assertEqual(code, 0, said)
        self.assertEqual(self.tables(merged), {
            "seconds": {self.a: 1.0, self.b: 3.3, self.c: 5.0, self.d: 8.0},
            "lanes": {"advanced": {self.b: 99.0, self.c: 5.0}, "release": {self.a: 7.0, self.d: 8.0},
                      "standard": {self.a: 20.0, self.b: 3.3}}})
        self.assertIn("The standard, advanced and release lanes' tables were last written by --merge-seconds from 6 "
                      "seconds files of CI runs 37046753377, %s," % self.RUN,
                      json.loads(merged.read_text(encoding="utf-8"))["about"])
        recorded = self.durations("recorded.json")
        for lane, seconds in (("standard", {self.a: 20.0, self.b: 3.33}), ("advanced", {self.c: 5.0, self.b: 99.0}),
                              ("release", {self.d: 8.0})):
            parts.record_durations(seconds, lane, recorded)
        self.assertEqual(self.tables(merged), self.tables(recorded))

    def test_what_is_not_a_seconds_file_refuses_the_merge_and_nothing_is_written(self):
        good = self.keep("standard", "3.13", 1, {self.a: 9.0})
        merged = self.durations("merged.json")
        before = merged.read_bytes()
        for name, text in (("list.json", "[1, 2]"), ("broken.json", "{"),
                           ("nowhere.json", '{"lane": "nowhere", "seconds": {}}'),
                           ("no-seconds.json", '{"lane": "standard"}'),
                           ("untimed.json", '{"lane": "standard", "seconds": {"tests/test_x.py": -1}}'),
                           ("more.json", '{"lane": "standard", "seconds": {"tests/test_x.py": 1}, "counts": {}}')):
            with self.subTest(name):
                wrong = self.folder / name
                wrong.write_text(text, encoding="utf-8")
                with self.assertRaises(SystemExit) as refused:
                    self.merge(merged, wrong) if name == "untimed.json" else self.merge(merged, good, wrong)
                self.assertIn("seconds file", str(refused.exception))
                self.assertEqual(merged.read_bytes(), before)
                wrong.unlink()
        # An --outcomes file has a lane and seconds too, and is still not what --seconds writes.
        outcomes = self.folder / "outcomes.json"
        self.assertEqual(self.finish(["--lane", "standard", "--part", "1/4", "--outcomes", str(outcomes)],
                                     {self.a: 9.0}, self.folder / "untouched.json"), 0)
        self.assertEqual(json.loads(outcomes.read_text(encoding="utf-8"))["seconds"], {self.a: 9.0})
        for given in ((outcomes,), (good, outcomes)):
            with self.subTest("outcomes", given=len(given)), self.assertRaises(SystemExit) as refused:
                self.merge(merged, *given)
            self.assertIn("is not a seconds file: it also holds counts, outcomes", str(refused.exception))
            self.assertEqual(merged.read_bytes(), before)
        empty = self.folder / "empty"
        empty.mkdir()
        for absent in (empty, self.folder / "absent.json"):
            with self.subTest(absent.name), self.assertRaises(SystemExit):
                self.merge(merged, absent)
            self.assertEqual(merged.read_bytes(), before)

    def test_a_file_named_twice_counts_once_in_its_median(self):
        """A folder and a file in it, or one file spelled two ways, is one job's figure, not two."""
        files = {python: self.keep("standard", python, 1, {self.a: figure})
                 for python, figure in (("3.13", 60.0), ("3.14", 20.0), ("3.15", 10.0))}
        once = self.durations("once.json")
        self.assertEqual(self.merge(once, self.folder / "downloaded")[0], 0)
        self.assertEqual(self.tables(once)["lanes"]["standard"][self.a], 20.0)
        twice = self.durations("twice.json")
        again = self.folder / "downloaded" / ".." / "downloaded" / files["3.15"].parent.name / "seconds.json"
        code, said = self.merge(twice, self.folder / "downloaded", files["3.13"], again, files["3.13"])
        self.assertEqual(code, 0, said)
        self.assertEqual(self.tables(twice), self.tables(once))
        self.assertIn("from 3 seconds files", json.loads(twice.read_text(encoding="utf-8"))["about"])

    def test_the_runner_says_how_ci_keeps_them_and_how_they_come_in(self):
        for said in ("--seconds FILE", "--merge-seconds <folder>", "gh run download <run> -p 'seconds-*' -D <folder>",
                     "seconds-<lane>-<python>-<part>", "seconds-release-main-tree-<part>"):
            self.assertIn(said, parts.__doc__)


class WorkerTests(unittest.TestCase):
    """A real worker, on a suite made for it, records what unittest reports."""

    FILES = {
        "test_one.py": '''
import unittest

class One(unittest.TestCase):
    def test_passes(self):
        pass

    def test_fails(self):
        self.assertEqual(1, 2)

    def test_errs(self):
        raise RuntimeError("no")

    @unittest.skip("not here")
    def test_skipped(self):
        pass

    def test_a_subtest_fails(self):
        for value in (1, 2):
            with self.subTest(value=value):
                self.assertEqual(value, 1)

    @unittest.expectedFailure
    def test_expected(self):
        self.assertTrue(False)
''',
        "test_two.py": '''
import unittest

class Broken(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        raise RuntimeError("the class cannot be set up")

    def test_never(self):
        pass
''',
        "test_three.py": "import a_module_that_is_not_there\n",
        "helper.py": "raise RuntimeError('not a test file, never imported')\n",
    }

    OUTCOMES = {
        "test_one.One.test_passes": "pass",
        "test_one.One.test_fails": "fail",
        "test_one.One.test_errs": "error",
        "test_one.One.test_skipped": "skip",
        "test_one.One.test_a_subtest_fails": "fail",
        "test_one.One.test_a_subtest_fails (value=2)": "fail",
        "test_one.One.test_expected": "expected-failure",
        "setUpClass (test_two.Broken)": "error",
        "unittest.loader._FailedTest.test_three": "error",
    }

    def run_in(self, names):
        """The worker on the suite above: its files by name, or all of it as discover finds it."""
        with tempfile.TemporaryDirectory() as folder:
            for name, text in self.FILES.items():
                Path(folder, name).write_text(text.lstrip(), encoding="utf-8")
            self.assertEqual(parts.suite_files(folder), ["test_one.py", "test_three.py", "test_two.py"])
            with mock.patch.object(parts, "write_out"):
                code, output, record = parts.run_worker(folder, parts.suite_files(folder) if names else [],
                                                        {}, False)
        self.assertEqual(code, 1, output)
        self.assertFalse(record["ok"])
        # A file's seconds are its tests' and their fixtures'; test_two's never started, and test_three is
        # the loader's stand-in for a module that could not be imported.
        self.assertEqual(sorted(record["seconds"]), ["%s/test_one.py" % folder])
        return record

    def test_the_whole_suite_is_discover_itself_and_comes_out_as_its_files_do(self):
        whole = self.run_in(names=False)
        self.assertEqual(whole["outcomes"], self.OUTCOMES)
        self.assertEqual(whole["counts"], self.run_in(names=True)["counts"])

    def test_the_whole_suite_is_run_by_unittest_main_as_python_m_unittest_runs_it(self):
        source = RUNNER.read_text(encoding="utf-8")
        self.assertIn("unittest.main(module=None, argv=list(sys.argv), testRunner=Runner, exit=False)", source)
        self.assertIn("part, count = options.part or (None, 1)", source)

    def test_the_outcomes_are_unittests(self):
        record = self.run_in(names=True)
        self.assertEqual(record["outcomes"], self.OUTCOMES)
        self.assertEqual(record["counts"], {"run": 7, "failures": 2, "errors": 3, "skipped": 1,
                                            "expected failures": 1, "unexpected successes": 0})


class PartTests(unittest.TestCase):
    def test_every_suite_runs_and_the_part_fails_after_the_last(self):
        ran = []

        def worker(suite, names, env, verbose):
            ran.append((suite, dict(env)))
            if suite == "tests":
                return 1, b"FAIL: test_x (test_a.A.test_x)\nTraceback: it broke :: here\n", \
                    {"ok": False, "outcomes": {"test_a.A.test_x": "fail"}, "counts": {"run": 1, "failures": 1}}
            return 0, b"", {"ok": True, "outcomes": {"test_b.B.test_y": "pass"}, "counts": {"run": 1}}

        said = []
        with mock.patch.object(parts, "say", said.append):
            merged = parts.run_part("advanced", 1, 1, annotate=True, worker=worker)
        self.assertEqual([suite for suite, _ in ran], ["tests", "advanced/tests"])
        self.assertFalse(merged["ok"])
        self.assertEqual(merged["outcomes"], {"test_a.A.test_x": "fail", "test_b.B.test_y": "pass"})
        self.assertEqual(merged["counts"], {"run": 2, "failures": 1})
        annotations = [line for line in said if line.startswith("::error")]
        self.assertEqual(len(annotations), 1)
        self.assertTrue(annotations[0].startswith("::error title=test suite failed (tests, part 1 of 1)::FAIL:"))
        self.assertNotIn("::", annotations[0].split("::", 2)[2], "a '::' in the text would end the command")

    def test_the_whole_lane_leaves_finding_its_files_to_discover(self):
        seen = []

        def worker(suite, names, env, verbose):
            seen.append((suite, list(names)))
            return 0, b"", {"ok": True, "outcomes": {"%s.T.test" % suite: "pass"}, "counts": {"run": 1}}

        with mock.patch.object(parts, "say"):
            merged = parts.run_part("advanced", None, 1, worker=worker)
        self.assertEqual(seen, [("tests", []), ("advanced/tests", [])])
        self.assertTrue(merged["ok"])

    def test_a_worker_that_died_fails_its_part(self):
        with mock.patch.object(parts, "say"):
            merged = parts.run_part("standard", 1, 1, worker=lambda *arguments: (3, b"", {}))
        self.assertFalse(merged["ok"])


class CompareTests(unittest.TestCase):
    """--compare holds two --outcomes files to each other test id by test id. Parts run at once on one
    machine contend with each other, so a test that differs there is checked by running its part alone and
    holding that part to the whole run - on the part's own files, the only ones it ran."""

    WHOLE = {"lane": "standard", "parts": 1, "files": ["tests/test_a.py", "tests/test_b.py"],
             "outcomes": {"test_a.A.test_x": "pass", "test_b.B.test_y": "pass", "test_b.B.test_z": "skip"}}

    def compare(self, first, second):
        said = []
        with tempfile.TemporaryDirectory() as folder:
            names = []
            for index, document in enumerate((first, second)):
                Path(folder, "%d.json" % index).write_text(json.dumps(document), encoding="utf-8")
                names.append(str(Path(folder, "%d.json" % index)))
            with mock.patch.object(parts, "say", said.append):
                code = parts.compare(*names)
        return code, said

    def test_a_part_alone_is_held_to_the_whole_run_on_its_own_files(self):
        alone = {"lane": "standard", "parts": 2, "part": "2/2", "files": ["tests/test_b.py"],
                 "outcomes": {"test_b.B.test_y": "pass", "test_b.B.test_z": "skip"}}
        code, said = self.compare(self.WHOLE, alone)
        self.assertEqual(code, 0, said)
        self.assertFalse([line for line in said if line.startswith("test_a.")], said)
        # A class whose fixture failed in the part leaves its tests absent there, and that still differs;
        # so does a file the part could not import.
        alone["outcomes"] = {"setUpClass (test_b.B)": "error", "unittest.loader._FailedTest.test_b": "error"}
        code, said = self.compare(self.WHOLE, alone)
        self.assertEqual(code, 1)
        for line in ("setUpClass (test_b.B): absent / error", "test_b.B.test_y: pass / absent",
                     "unittest.loader._FailedTest.test_b: absent / error"):
            self.assertIn(line, said)
        self.assertFalse([line for line in said if line.startswith("test_a.")], said)

    def test_runs_of_the_same_files_and_files_that_do_not_say_are_held_whole(self):
        at_once = dict(self.WHOLE, parts=2, outcomes={"test_b.B.test_y": "pass", "test_b.B.test_z": "skip"})
        self.assertIn("test_a.A.test_x: pass / absent", self.compare(self.WHOLE, at_once)[1])
        unsaid = {"outcomes": {"test_b.B.test_y": "pass"}}
        self.assertIn("test_a.A.test_x: pass / absent", self.compare(self.WHOLE, unsaid)[1])

    def test_a_difference_in_parts_run_at_once_names_its_part_and_the_run_that_checks_it(self):
        at_once = dict(self.WHOLE, parts=2, deal=[["tests/test_a.py"], ["tests/test_b.py"]],
                       outcomes={"test_a.A.test_x": "pass", "test_b.B.test_y": "fail", "test_b.B.test_z": "skip"})
        code, said = self.compare(self.WHOLE, at_once)
        self.assertEqual(code, 1)
        self.assertIn("test_b.B.test_y: pass / fail (part 2 of 2)", said)
        self.assertTrue([line for line in said if "--lane standard --part 2/2 --outcomes" in line], said)
        self.assertFalse([line for line in said if "--part 1/2" in line], said)

    def test_the_outcomes_say_which_files_the_run_ran(self):
        worker = lambda suite, names, env, verbose: (0, b"", {"ok": True, "outcomes": {}, "counts": {"run": 1}})
        with mock.patch.object(parts, "say"):
            merged = parts.run_part("release", 2, 3, worker=worker)
        dealt = parts.deal(parts.lane_files("release"), 3, parts.load_durations("release"))
        self.assertEqual(merged["files"], dealt[1])
        self.assertEqual(merged["part"], "2/3")
        with tempfile.TemporaryDirectory() as folder:
            parts.write_outcomes(str(Path(folder, "o.json")), "release", 3, merged)
            document = json.loads(Path(folder, "o.json").read_text(encoding="utf-8"))
        self.assertEqual((document["files"], document["part"]), (dealt[1], "2/3"))

    def test_parts_run_at_once_record_the_deal(self):
        class Child:
            def __init__(self, argv, **options):
                report = argv[argv.index("--report") + 1]
                Path(report).write_text(json.dumps({"ok": True, "outcomes": {}, "counts": {"run": 1}}),
                                        encoding="utf-8")
                self.returncode = 0

            def poll(self):
                return 0

        with mock.patch.object(parts.subprocess, "Popen", Child), mock.patch.object(parts, "say"):
            merged, _ = parts.run_parallel("standard", 3)
        self.assertEqual(merged["deal"], parts.deal(parts.lane_files("standard"), 3, parts.load_durations("standard")))
        self.assertEqual(merged["files"], parts.lane_files("standard"))


class LaneTests(unittest.TestCase):
    def test_each_lane_runs_its_suites_with_its_path(self):
        advanced_path = os.pathsep.join(("src", "advanced/src"))
        self.assertEqual({lane: [(suite, env["PYTHONPATH"], env["ANTIGRAVITY_AR_EDITION"]) for suite, env in suites]
                          for lane, suites in parts.LANES.items()}, {
            "standard": [("tests", "src", "standard")],
            "advanced": [("tests", advanced_path, "advanced"), ("advanced/tests", advanced_path, "advanced")],
            "release": [("tests", "src", "standard"), ("advanced/tests", advanced_path, "advanced")],
        })

    def test_the_runner_starts_every_child_with_no_window_and_never_pythonw(self):
        source = RUNNER.read_text(encoding="utf-8")
        self.assertEqual(source.count("subprocess.Popen(") + source.count("subprocess.run("),
                         source.count("creationflags=NO_WINDOW"))
        with mock.patch.object(parts.sys, "executable", r"C:\Python\pythonw.exe"), \
                mock.patch.object(parts.Path, "is_file", return_value=True):
            self.assertEqual(Path(parts.interpreter()).name, "python.exe")

    def test_each_part_of_a_parallel_run_has_its_own_temporary_directory(self):
        source = RUNNER.read_text(encoding="utf-8")
        self.assertIn("env = dict(os.environ, TEMP=str(folder), TMP=str(folder))", source)


class WorkflowPartsTests(unittest.TestCase):
    def setUp(self):
        self.tests = job(workflow("test.yml"), "test")
        self.matrix = self.tests[self.tests.index("\n    strategy:"):self.tests.index("\n    steps:")]

    def test_every_lane_runs_in_parts_and_each_part_names_its_lane(self):
        counts = edition_parts(self.tests)
        self.assertEqual(counts, {"standard": 4, "advanced": 6}, "the lanes' own counts (2026-10-24)")
        self.assertEqual(declared_parts(job(workflow("test.yml"), "main-tree")), 6, "the release lane's count")
        self.assertEqual(declared_parts(job(workflow("release.yml"), "test")), 6, "the same one in the release")
        self.assertGreater(min(counts.values()), 1)
        run = step(self.tests, "Run the automated test suite")
        self.assertIn('run: python scripts/test_parts.py --lane $env:ANTIGRAVITY_AR_EDITION --part "$env:PART/$env:PARTS"'
                      " -v --annotate", run)
        self.assertIn("PART: ${{ matrix.part }}", run)
        self.assertIn("fail-fast: false", self.matrix)

    def test_a_dev_run_takes_at_most_37_jobs(self):
        """GitHub runs at most 40 jobs at once for this account, and the owner keeps a run to 37 so a dev run and
        part of another fit (2026-10-24: Python 3.12 dropped, its jobs dealt into more parts - 35 now)."""
        versions = re.search(r'(?m)^        python-version: \[([^\]]+)\]\s*$', self.matrix).group(1).split(",")
        lanes = sum(edition_parts(self.tests).values())
        future = len(re.findall(r"(?m)^          - \{python-version: ", self.matrix))
        main_tree = declared_parts(job(workflow("test.yml"), "main-tree"))
        # 2026-10-31: 3.15 blocks (it was the 10 advisory jobs), and no next Python has a lane for now.
        self.assertEqual((len(versions), lanes, future, main_tree), (3, 10, 0, 6))
        self.assertLessEqual(len(versions) * lanes + future + main_tree, 37)
        self.assertEqual(len(versions) * lanes + future + main_tree, 36)

    def test_the_future_python_runs_every_part_of_each_edition(self):
        """When python_support.json names a next Python its lane is every part of each edition; while it is
        null (2026-10-31) the matrix has no `include` at all."""
        future = json.loads((ROOT / "scripts" / "python_support.json").read_text(encoding="utf-8"))["future_prerelease"]
        if future is None:
            self.assertNotIn("include:", self.matrix)
            return
        include = self.matrix[self.matrix.index("include:"):]
        entries = re.findall(r'(?m)^          - \{python-version: "([\d.]+)", experimental: true, '
                             r'edition: (\w+), part: (\d+)\}\s*$', include)
        self.assertEqual(len(entries), len(re.findall(r"(?m)^          - ", include)), "an entry of another shape")
        self.assertEqual(len({python for python, _, _ in entries}), 1)
        editions = re.search(r"(?m)^        edition: \[([^\]]+)\]\s*$", self.matrix).group(1)
        expected = {(edition.strip(), str(part)) for edition in editions.split(",")
                    for part in range(1, declared_parts(self.tests, edition.strip()) + 1)}
        self.assertEqual(sorted((edition, part) for _, edition, part in entries), sorted(expected))

    def test_what_a_lane_checks_once_runs_in_its_first_part_only(self):
        for name in ("Compile all sources", "CLI smoke test in an isolated home"):
            with self.subTest(name):
                self.assertIn("if: matrix.part == 1", step(self.tests, name))
        self.assertEqual(self.tests.count("if: matrix.part == 1"), 2)
        # The seconds are kept in every part, whatever the suite did (WorkflowSecondsTests).
        self.assertEqual(sorted(re.findall(r"(?m)^\s+if: (.+?)\s*$", self.tests)),
                         ["always()", "matrix.part == 1", "matrix.part == 1"], "no other step is left out of a part")

    def test_the_release_builds_only_after_every_part_passed(self):
        release = workflow("release.yml")
        test, build = job(release, "test"), job(release, "build")
        self.assertGreater(declared_parts(test), 1)
        self.assertIn('run: python scripts/test_parts.py --lane release --part "$env:PART/$env:PARTS" -v --annotate',
                      test)
        self.assertIn("fail-fast: false", test)
        self.assertRegex(build, r"(?m)^    needs: test\s*$")
        self.assertNotIn("unittest", build, "the suite runs in the test job, once")
        self.assertNotIn("test_parts.py", build)
        self.assertLess(release.index("\n  test:"), release.index("\n  build:"))

    def test_the_ko_sync_splits_with_the_runner_when_the_commit_has_it(self):
        test = job(workflow("sync-ko.yml"), "test")
        self.assertGreater(declared_parts(test), 1)
        self.assertIn('if [ -f scripts/test_parts.py ]; then\n'
                      '            exec python scripts/test_parts.py --lane standard --part "$PART/$PARTS"\n'
                      '          fi', test)


class MainTreeTests(unittest.TestCase):
    """dev holds every document in English and Korean, and a promotion deletes every *.ko.md before main
    and the release see the tree (scripts/promote.py). A test that read a Korean source without asking
    tests/languages.py whether this checkout holds one passed dev's CI and failed main's and the release
    on 2026-10-02. test.yml's main-tree job runs the release's lane on dev's tree with the Korean taken
    off, and tells the branch check which tree it is."""

    STRIP = "Take every Korean source off, as a promotion to main does"
    SUITE = "Run the release lane on main's tree, this part"

    def setUp(self):
        self.source = workflow("test.yml")
        self.main = job(self.source, "main-tree")
        self.release = job(workflow("release.yml"), "test")

    def test_it_is_the_releases_lane_in_the_releases_parts_on_the_releases_python(self):
        self.assertEqual(declared_parts(self.main), declared_parts(self.release))
        # The release's own Python, to the patch (the owner, 2026-10-31: main the same as the release; the test job's
        # lanes take the newest of their lines).
        patch = r'python-version: "(3\.\d+\.\d+)"'
        self.assertEqual(set(re.findall(patch, self.main)), set(re.findall(patch, self.release)))
        self.assertTrue(re.findall(patch, self.main))
        suite = step(self.main, self.SUITE)
        self.assertIn('run: python scripts/test_parts.py --lane release --part "$env:PART/$env:PARTS" -v --annotate',
                      suite)
        self.assertIn("PART: ${{ matrix.part }}", suite)
        self.assertIn("fail-fast: false", self.main)
        self.assertNotIn("continue-on-error", self.main, "a Korean read on main must fail the run")

    def test_it_takes_every_korean_source_off_the_index_before_the_suite_runs(self):
        strip = step(self.main, self.STRIP)
        self.assertIn("git rm -q --ignore-unmatch -- '*.ko.md'", strip)
        self.assertIn("test -z \"$(git ls-files -- '*.ko.md')\"", strip)
        self.assertLess(self.main.index("- name: " + self.STRIP), self.main.index("- name: " + self.SUITE))

    def test_the_pathspec_takes_off_what_a_promotion_takes_off(self):
        """scripts/promote.py deletes every tracked path ending in .ko.md, at any depth; the job's pathspec
        must name the same files, README.ko.md at the root among them."""
        def listed(*pathspec):
            done = subprocess.run(["git", "-C", str(ROOT), "ls-files", "-z", "--", *pathspec],
                                  capture_output=True, stdin=subprocess.DEVNULL, creationflags=NO_WINDOW)
            self.assertEqual(done.returncode, 0, done.stderr.decode("utf-8", "replace"))
            return sorted(name for name in done.stdout.decode("utf-8").split("\0") if name)
        korean = listed("*.ko.md")
        self.assertEqual(korean, [name for name in listed() if name.endswith(".ko.md")])
        if languages.both_languages():
            for name in ("README.ko.md", "docs/GUIDE.ko.md"):
                self.assertIn(name, korean)

    def test_the_suite_is_told_the_tree_is_mains_and_only_there(self):
        self.assertIn("%s: main" % languages.TREE, step(self.main, self.SUITE))
        self.assertEqual(languages.RULES["main"], "english")
        self.assertNotIn(languages.TREE, job(self.source, "test"))

    def test_it_runs_wherever_the_tree_is_not_already_mains(self):
        self.assertRegex(self.main, r"(?m)^    if: github\.ref != 'refs/heads/main' && github\.base_ref != 'main'\s*$")
        guards = re.findall(r"(?m)^\s+if: (.+?)\s*$", self.main)
        self.assertEqual([guard for guard in guards if guard != "always()"], [guards[0]], "every step runs in every part")


class WorkflowSecondsTests(unittest.TestCase):
    """Every job of test.yml that runs a part of a lane writes that part's seconds (--seconds) and keeps them
    as an artifact, failed or not, under a name no other job of the run has, so tests/data/durations.json is
    refreshed from a run without reading its logs; pinned as the other workflows pin it, and with nothing
    more than the read access the workflow has."""

    KEEP = "Keep this part's seconds per file"
    PIN = "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2"
    JOBS = {"test": ("Run the automated test suite",
                     "seconds-${{ matrix.edition }}-${{ matrix.python-version }}-${{ matrix.part }}"),
            "main-tree": ("Run the release lane on main's tree, this part", "seconds-release-main-tree-${{ matrix.part }}")}

    def setUp(self):
        self.source = workflow("test.yml")

    def test_every_part_writes_its_seconds_and_keeps_them_whatever_the_suite_did(self):
        for name, (suite, artifact) in self.JOBS.items():
            with self.subTest(name):
                body = job(self.source, name)
                self.assertRegex(step(body, suite), r'(?m)^        run: python scripts/test_parts\.py --lane .+ '
                                                    r'--seconds "\$env:RUNNER_TEMP\\seconds\.json"\s*$')
                keep = step(body, self.KEEP)
                self.assertLess(body.index("- name: " + suite), body.index("- name: " + self.KEEP))
                self.assertEqual(body.count("- name: " + self.KEEP), 1)
                for line in ("if: always()", "uses: " + self.PIN):
                    self.assertIn("\n        %s\n" % line, keep)
                for line in ("name: " + artifact, "path: ${{ runner.temp }}/seconds.json", "retention-days: 30",
                             "overwrite: true"):
                    self.assertIn("\n          %s\n" % line, keep + "\n")
        self.assertIn(self.PIN, workflow("release.yml"), "pinned as the release pins it")

    def test_no_two_jobs_of_a_run_keep_their_seconds_under_one_name(self):
        test = job(self.source, "test")
        matrix = test[test.index("\n    strategy:"):test.index("\n    steps:")]

        def axis(key):
            listed = re.search(r"(?m)^        %s: \[([^\]]+)\]\s*$" % re.escape(key), matrix).group(1)
            return [value.strip().strip('"') for value in listed.split(",")]

        dropped = excluded_parts(matrix)
        jobs = [{"python-version": python, "edition": edition, "part": part} for python in axis("python-version")
                for edition in axis("edition") for part in axis("part") if int(part) not in dropped.get(edition, ())]
        jobs += [{"python-version": python, "edition": edition, "part": part} for python, edition, part in re.findall(
            r'(?m)^          - \{python-version: "([\d.]+)", experimental: true, edition: (\w+), part: (\d+)\}\s*$', matrix)]

        def render(template, values):
            return re.sub(r"\$\{\{ matrix\.([a-z-]+) \}\}", lambda found: values[found.group(1)], template)

        names = [render(self.JOBS["test"][1], values) for values in jobs]
        names += [render(self.JOBS["main-tree"][1], {"part": str(part)})
                  for part in range(1, declared_parts(job(self.source, "main-tree")) + 1)]
        extra = 1 if "include:" in matrix else 0   # the next Python, while python_support.json names one
        self.assertEqual(len(jobs), (len(axis("python-version")) + extra) * sum(edition_parts(test).values()))
        self.assertEqual(len(set(names)), len(names), sorted(names))
        self.assertNotIn("release", axis("edition"), "the main-tree job's names are the release lane's alone")

    def test_keeping_them_asks_for_nothing_more_than_reading(self):
        self.assertRegex(self.source, r"(?m)^permissions:\n  contents: read\n")
        self.assertEqual(re.findall(r"(?m)^ *permissions:", self.source), ["permissions:"], "a job asking for more")
        for wanted in (": write", "write-all", "secrets.", "GITHUB_TOKEN", "download-artifact"):
            self.assertNotIn(wanted, self.source)
        self.assertEqual(self.source.count("actions/upload-artifact@"), len(self.JOBS))


if __name__ == "__main__":
    unittest.main()
