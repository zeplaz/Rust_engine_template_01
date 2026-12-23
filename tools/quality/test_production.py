import subprocess
import unittest
from unittest.mock import patch

from production import main
from python_clones import functions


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


if __name__ == "__main__":
    unittest.main()
