import json
import unittest

from score_dump import _DEFAULT_MATRIX, _html, _perf_section, score, score_multi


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


class DashboardHtmlTests(unittest.TestCase):
    MATRIX = {"rows": [
        {"id": "perf.avg_ms", "path": "perf.avg_ms", "op": "lt", "expect": 50},
        {"id": "trees.on_land", "rule": "veg_not_only_water"},
    ]}

    def page(self, **extra):
        dump = {"proof_grade": "sim_dump", **extra}
        return _html(score(dump, self.MATRIX), dump, self.MATRIX)

    def test_failure_summary_says_what_where_when_and_how_to_replay(self):
        page = self.page(
            build="debug", tick=900, seed=77, run_id="r1", written_at_epoch_secs=0,
            launch={"test_scene": "DamFlood", "presentation": "PixelWorld3D"},
            perf={"avg_ms": 135.0, "samples": 10},
        )
        summary = page[page.index("What failed (2)"):page.index("All checks</h2>")]
        for text in ("perf.avg_ms", "observed 135 ms; required below 50 ms", "scene DamFlood",
                     "simulation tick 900", "1970-01-01 00:00:00 UTC",
                     "playcheck.py --scene dam --seed 77 --ticks 900 --view voxel"):
            self.assertIn(text, summary)
        self.assertIn('name="viewport"', page)
        self.assertIn("@media (max-width: 600px)", page)
        self.assertIn(":focus-visible", page)
        self.assertIn("<th scope='col'>observed</th>", page)
        self.assertIn("<details><summary>Raw result JSON</summary>", page)

    def test_missing_fields_are_unavailable_never_zero_or_invented(self):
        page = self.page(history=[{"tick": 1}, {"tick": 2}], perf={"samples": 0, "avg_ms": 0.0, "hitches": 0})
        self.assertIn("<td data-label='observed'>unavailable (no measured frames)</td>", page)
        self.assertNotIn(">0 ms<", page)
        absent = self.page()
        self.assertIn("observed unavailable; required below 50 ms", absent)
        self.assertIn("unavailable (dump lacks counts.veg_live_cells", page)
        self.assertIn("No replay command", page)
        self.assertNotIn("playcheck.py --scene", page)
        self.assertIn("<th scope='row'>average</th><td>unavailable (no measured frames)", page)
        self.assertNotIn("min 0 ", page)
        hitch = _perf_section({"worst_hitches": [{"frame": 3}]})
        self.assertNotIn("0.0", hitch)
        self.assertIn("<td>unavailable</td>", hitch)

    def test_three_performance_window_states_are_distinct(self):
        label = "<b>Window retention:</b> "
        states = {
            "off": _perf_section({"performance_windows_enabled": False}),
            "legacy": _perf_section({"samples": 5}),
            "no snapshot": _perf_section({"performance_windows_enabled": True, "performance_windows": None}),
        }
        texts = {name: html.split(label)[1].split("</p>")[0] for name, html in states.items()}
        self.assertIn("disabled by RUST_ENGINE_PERF_WINDOWS=0", texts["off"])
        self.assertIn("legacy dump", texts["legacy"])
        self.assertIn("no window snapshot yet", texts["no snapshot"])
        self.assertEqual(len(set(texts.values())), 3)
