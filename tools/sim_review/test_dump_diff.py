import json
import tempfile
import unittest
from pathlib import Path

from dump_diff import diff_dumps, main


class DumpDiffTests(unittest.TestCase):
    def test_equal_dumps(self):
        dump = {"tick": 800, "counts": {"trucks": 3}}
        self.assertEqual(diff_dumps(dump, dump), [])

    def test_one_changed_count(self):
        a = {"tick": 800, "counts": {"trucks": 3}}
        b = {"tick": 800, "counts": {"trucks": 4}}
        self.assertEqual(diff_dumps(a, b), [("counts.trucks", 3, 4)])

    def test_missing_section(self):
        a = {"tick": 800, "counts": {"trucks": 3}}
        b = {"tick": 800}
        self.assertEqual(diff_dumps(a, b), [("counts.trucks", 3, "<missing>")])

    def test_ignored_field_does_not_differ(self):
        a = {"tick": 800, "run_id": "1", "perf": {"avg_ms": 4.0}, "system_ms": {"a": 1.0}, "system_span_ms": {"a": 2.0}}
        b = {"tick": 800, "run_id": "2", "perf": {"avg_ms": 9.0}, "system_ms": {"a": 8.0}, "system_span_ms": {"a": 9.0}}
        self.assertEqual(diff_dumps(a, b), [])

    def test_cli_exit_codes(self):
        with tempfile.TemporaryDirectory() as tmp:
            left = Path(tmp) / "a.json"
            right = Path(tmp) / "b.json"
            left.write_text(json.dumps({"tick": 1, "counts": {"n": 1}}), encoding="utf-8")
            right.write_text(json.dumps({"tick": 1, "counts": {"n": 1}}), encoding="utf-8")
            self.assertEqual(main([str(left), str(right)]), 0)
            right.write_text(json.dumps({"tick": 1, "counts": {"n": 2}}), encoding="utf-8")
            self.assertEqual(main([str(left), str(right)]), 1)


if __name__ == "__main__":
    unittest.main()
