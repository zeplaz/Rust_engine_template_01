import json
import unittest

from score_dump import _DEFAULT_MATRIX, score, score_multi


class SceneScoringTests(unittest.TestCase):
    def test_studio_skips_world_scenario_requirements(self):
        matrix = json.loads(_DEFAULT_MATRIX.read_text(encoding="utf-8"))
        dump = {"proof_grade": "sim_dump", "launch": {"test_scene": "StudioPlot"}}
        studio = {row["id"]: row for row in score(dump, matrix)["rows"]}
        excluded = {
            row_id for row_id, row in studio.items()
            if row["note"] == "not applicable to StudioPlot"
        }
        self.assertEqual(len(excluded), 23)
        self.assertTrue(all(studio[row_id]["status"] == "skip" for row_id in excluded))
        for row_id in ("world.generated", "construction.operational", "economy.produced"):
            self.assertEqual(studio[row_id]["status"], "fail")

        for launch in ({}, {"test_scene": "PlayQuad"}):
            with self.subTest(launch=launch):
                result = score({**dump, "launch": launch}, matrix)
                statuses = {row["id"]: row["status"] for row in result["rows"]}
                self.assertTrue(all(statuses[row_id] == "fail" for row_id in excluded))

    def test_multi_pass_rate_uses_only_applicable_verdicts(self):
        matrix = {"rows": [{
            "id": "water.has_open", "path": "open_water", "op": "gt", "expect": 0,
            "unless_scene": ["StudioPlot"],
        }]}
        dumps = [
            {"proof_grade": "sim_dump", "open_water": 20},
            {"proof_grade": "sim_dump", "open_water": 0},
            {"proof_grade": "sim_dump"},
            {"proof_grade": "sim_dump", "open_water": 100, "launch": {"test_scene": "StudioPlot"}},
        ]
        metric = score_multi(dumps, matrix)["metrics"]["water.has_open"]
        self.assertEqual(metric["n"], 2)
        self.assertEqual(metric["mean"], 10)
        self.assertAlmostEqual(metric["pass_rate"], 1 / 3)
