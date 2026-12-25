import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from score_dump import _DEFAULT_MATRIX, _html, _perf_section, inventory_diff, score, score_multi


class SceneScoringTests(unittest.TestCase):
    def test_inventory_diff_reports_changes_and_missing_section(self):
        def dump(n):
            return {"drone_inventory": {"by_role": {"FpvStrike": n},
                                        "by_catalog": {"fpv_g1": {"role": "FpvStrike", "count": n}}}}
        self.assertEqual(inventory_diff(dump(2), dump(2)), [])
        self.assertEqual(inventory_diff(dump(2), dump(1)),
                         ["catalog fpv_g1: 2 -> 1", "role FpvStrike: 2 -> 1"])
        self.assertIsNone(inventory_diff(dump(2), {}))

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

    def test_trucks_and_yards_are_listed_and_old_dumps_still_render(self):
        page = self.page(
            yard_occupancy=[{"owner": 1, "bays": 26, "parked": 15, "hidden": 0, "waiting": 7}],
            truck_standing={"1": {"trucks": 9, "waiting_for_bay": 7,
                                  "standing": {"waiting: source empty": 4}, "open_orders": {}}},
            ai_lot_requests={"total": 1, "rows": [{"tick": 450, "owner": 1, "lo": [2, 3], "hi": [4, 5]}]},
        )
        for text in ("<td>26</td><td>15</td><td>0</td><td>7</td>", "waiting: source empty: 4",
                     "<td>450</td><td>1</td><td>[2, 3] to [4, 5]</td>"):
            self.assertIn(text, page)
        old = self.page()
        for text in ("Yards unavailable", "Standing trucks unavailable", "AI yard requests unavailable"):
            self.assertIn(text, old)

    def test_minimap_flood_peak_is_listed_and_old_dumps_still_render(self):
        page = self.page(minimap_water_peak={"tick": 22500, "wet_cells": 4321, "blocks_missed": 17,
                                             "blocks_drawn_wet_dry": 5})
        for text in ("Minimap water at the flood peak", "blocks_missed", "4321"):
            self.assertIn(text, page)
        self.assertIn("Minimap water at the flood peak", self.page())

    def test_older_window_snapshot_without_counters_still_renders(self):
        frame = {"frame": 7, "wall_ms": 1200.0}
        html = _perf_section({"samples": 5, "performance_windows": {
            "windows": [{"first_frame": 1, "last_frame": 300}],
            "worst_window": {"first_frame": 1, "last_frame": 300},
            "worst_stall": {"preceding": [], "stall": frame},
        }})
        self.assertIn("Frames 1-300", html)
        self.assertIn("Frame 7, simulation tick unavailable", html)
        self.assertIn("1 retained completed windows; no partial window", html)
        self.assertNotIn("accepted samples", html)
        self.assertIn("Retained overlapping scopes", html)

    def test_worst_stall_stages_show_unattributed_and_tolerate_old_dumps(self):
        stall = {"stall": {"frame": 3, "wall_ms": 1500.0}, "preceding": []}
        perf = {"samples": 5, "performance_windows": {"worst_stall": stall}}
        self.assertIn("dump has no stage attribution", _perf_section(perf))
        stall["attribution"] = {
            "stall": {"frames": 1, "wall_ms": 1500.0, "stages": [{"label": "upd_b", "ms": 300.0}],
                      "unattributed_ms": 1200.0, "gpu_gap_ms": None},
            "preceding": {"frames": 0, "wall_ms": 0.0, "stages": [], "unattributed_ms": 0.0},
        }
        html = _perf_section(perf)
        self.assertIn("<th scope='row'>upd_b</th><td>300.0</td><td>unavailable</td>", html)
        self.assertIn("unattributed (at least)</th><td>1200.0</td>", html)
        self.assertIn("GPU gap (not additive)</th><td>unavailable</td>", html)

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


class Cp1252ConsoleTests(unittest.TestCase):
    """A Windows console cannot encode every character the script prints."""

    def run_script(self, *args):
        script = Path(__file__).with_name("score_dump.py")
        return subprocess.run([sys.executable, str(script), *args], capture_output=True,
                              env={**os.environ, "PYTHONIOENCODING": "cp1252", "PYTHONUTF8": "0"})

    def test_help_prints_on_a_cp1252_console(self):
        done = self.run_script("--help")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn(b"matrix_multi.json", done.stdout)

    def test_multi_prints_on_a_cp1252_console(self):
        with tempfile.TemporaryDirectory() as tmp:
            dump = {"proof_grade": "sim_dump", "open_water": 3}
            (Path(tmp) / "dump_1.json").write_text(json.dumps(dump), encoding="utf-8")
            done = self.run_script("--multi", tmp, "--out", str(Path(tmp) / "out"))
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertIn(b"matrix_multi.json", done.stdout)
