import subprocess
import unittest
from unittest.mock import patch

from production import main
from python_clones import functions
from collect_coverage import test_objects
import json


class QualityTests(unittest.TestCase):
    def test_renamed_arguments_and_locals(self):
        def signature(arg, local, operator):
            source = f"def f({arg}):\n" + f"    {local} = {arg} {operator} 1\n" * 20
            return next(functions(source, "example.py"))[0]

        self.assertEqual(signature("a", "b", "+"), signature("x", "y", "+"))
        self.assertNotEqual(signature("a", "b", "+"), signature("x", "y", "-"))

    @patch.dict("os.environ", {"QUALITY_MUTATION_BATCH": "2"})
    @patch("production.subprocess.run")
    def test_serial_batch(self, run):
        run.return_value = subprocess.CompletedProcess([], 0)
        self.assertEqual(main(), 0)
        commands = [call.args[0] for call in run.call_args_list]
        self.assertEqual([cmd[-1] for cmd in commands[:4]], [
            "tools/quality/clones.mjs", "tools/quality/python_clones.py", "round", "prepare"
        ])
        self.assertEqual(commands[4][-2:], ["mutate", "2"])

    @patch("production.subprocess.run")
    def test_stops_at_failed_harness(self, run):
        run.side_effect = [subprocess.CompletedProcess([], code) for code in (0, 0, 1)]
        self.assertEqual(main(), 1)
        self.assertEqual(run.call_count, 3)

    @patch.dict("os.environ", {"QUALITY_MUTATION_BATCH": "2"}, clear=True)
    @patch("production.subprocess.run")
    def test_failed_mutation_refreshes_pqi_without_passing_gate(self, run):
        run.side_effect = [subprocess.CompletedProcess([], code) for code in (0, 0, 0, 0, 1, 0, 0)]
        self.assertEqual(main(), 1)
        commands = [call.args[0] for call in run.call_args_list]
        self.assertEqual(commands[-2], ["node", "tools/quality/sweep.mjs", "status"])
        self.assertEqual(commands[-1], ["node", "tools/quality/pqi.mjs"])

    @patch.dict("os.environ", {"QUALITY_COVERAGE_PACKAGE": "studio_package", "QUALITY_COVERAGE": "old.json"}, clear=True)
    @patch("production.subprocess.run")
    def test_coverage_precedes_prepare_and_pqi(self, run):
        run.return_value = subprocess.CompletedProcess([], 0)
        self.assertEqual(main(), 0)
        calls = run.call_args_list
        self.assertNotIn("QUALITY_COVERAGE", calls[2].kwargs["env"])
        self.assertEqual(calls[3].args[0][-2:], ["tools/quality/collect_coverage.py", "studio_package"])
        self.assertEqual(calls[4].kwargs["env"]["QUALITY_COVERAGE"], "debug_runs/quality/coverage.json")
        self.assertEqual(calls[5].args[0][-2:], ["--coverage", "debug_runs/quality/coverage.json"])

    def test_test_objects_only_current_package_unique(self):
        row = {"reason": "compiler-artifact", "package_id": "p", "profile": {"test": True}, "executable": "b"}
        rows = [row, row, dict(row, package_id="other"), dict(row, profile={"test": False}), dict(row, executable="a")]
        self.assertEqual(test_objects("\n".join(map(json.dumps, rows)) + "\nordinary output", "p"), ["a", "b"])


if __name__ == "__main__":
    unittest.main()
