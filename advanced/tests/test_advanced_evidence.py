"""Atomic writes and the observations a completed PASS must agree with."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from antigravity_auto_resume_advanced import evidence
from antigravity_auto_resume_advanced.vocabulary import Measurement, NoteCode, Verdict


class EvidenceTests(unittest.TestCase):
    def setUp(self):
        self.directory = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def blocked(self, measurement, observed):
        version = ({"target_version": "1.5.28"} if measurement == "am8"
                   else {"codex_version": "0.155.0"})
        record = evidence.build(measurement, Verdict.BLOCKED, observed, **version,
                                product_version="0.1.0", windows_build="10.0.26200",
                                recorded_at="2026-12-10T09:00Z", note="step not reached")
        path = evidence.write(record, directory=self.directory)
        return record, path, dict(version, recorded_at="2026-12-10T09:05Z", directory=self.directory)

    def test_failed_replace_leaves_the_previous_bytes_for_either_writer(self):
        record, path, options = self.blocked(Measurement.M1, {"loaded_listed": True, "queue_listed": True})
        before = path.read_bytes()

        def refuse_replace(source, target):
            self.assertEqual(Path(target), path)
            self.assertEqual(Path(source).parent, path.parent)
            self.assertNotEqual(Path(source), path)
            self.assertNotEqual(Path(source).read_bytes(), before)
            raise OSError("replace failed")

        actions = {
            "write": lambda: evidence.write(dict(record, note="run again"), directory=self.directory),
            "complete": lambda: evidence.complete(Measurement.M1, Verdict.FAIL, NoteCode.NOT_AS_EXPECTED, **options),
        }
        for name, action in actions.items():
            with self.subTest(writer=name):
                with patch("os.replace", side_effect=refuse_replace) as replace, patch("os.fsync") as fsync:
                    with self.assertRaisesRegex(OSError, "replace failed"):
                        action()
                    replace.assert_called_once()
                    fsync.assert_called_once()
                self.assertEqual(path.read_bytes(), before)
                self.assertEqual(list(self.directory.iterdir()), [path])

    def test_both_read_and_write_reject_conflicting_passes_for_each_prerequisite(self):
        for measurement in Measurement:
            requirements = dict(evidence.prerequisites(measurement))
            if not requirements:
                continue
            with self.subTest(measurement=measurement, case="consistent"):
                record, path, options = self.blocked(measurement, requirements)
                self.assertFalse(evidence.contradicts_pass(measurement, record))
                completed = evidence.complete(measurement, Verdict.PASS, NoteCode.AS_EXPECTED, **options)
                self.assertEqual(evidence.outcome(json.loads(completed.read_bytes()))[0], Verdict.PASS)
            for key, wanted in requirements.items():
                for case in ("missing", "wrong type", "opposite"):
                    with self.subTest(measurement=measurement, key=key, case=case):
                        observed = dict(requirements)
                        if case == "missing":
                            del observed[key]
                        else:
                            observed[key] = int(wanted) if case == "wrong type" else not wanted
                        record, path, options = self.blocked(measurement, observed)
                        before = path.read_bytes()
                        self.assertTrue(evidence.contradicts_pass(measurement, record))
                        with self.assertRaisesRegex(evidence.EvidenceError, "observations contradict a pass"):
                            evidence.complete(measurement, Verdict.PASS, NoteCode.AS_EXPECTED, **options)
                        self.assertEqual(path.read_bytes(), before)
                        old_pass = dict(record, completion={"verdict": "pass", "note": "as_expected"})
                        self.assertIsNone(evidence.outcome(old_pass))
                        completed = evidence.complete(measurement, Verdict.FAIL, NoteCode.NOT_AS_EXPECTED, **options)
                        self.assertEqual(evidence.outcome(json.loads(completed.read_bytes()))[0], Verdict.FAIL)

    def test_routes_with_no_prerequisites_can_still_be_completed(self):
        self.assertEqual(evidence.prerequisites(Measurement.MP2), ())
        record, _, options = self.blocked(Measurement.MP2, {"session_opened": False})
        self.assertFalse(evidence.contradicts_pass(Measurement.MP2, record))
        completed = evidence.complete(Measurement.MP2, Verdict.PASS, NoteCode.AS_EXPECTED, **options)
        self.assertEqual(evidence.outcome(json.loads(completed.read_bytes())), (Verdict.PASS, "0.155.0"))

    def test_goal_and_wmi_prerequisites_use_the_probe_observations(self):
        self.assertEqual(dict(evidence.prerequisites(Measurement.M2B)), dict.fromkeys((
            "goal_found", "goal_set_active", "queue_add_accepted", "queued_turn_taken", "goal_active_after",
        ), True))
        self.assertEqual(dict(evidence.prerequisites(Measurement.MW)), {
            "wmi_started": True, "kill_on_close": True, "survived_codex_close": True, "job_kills_on_close": False,
        })
