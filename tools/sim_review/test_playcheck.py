import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

import playcheck


class CaptureOutcomeTests(unittest.TestCase):
    def test_previous_screenshots_and_frame_are_not_reported_as_current(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            meta = root / "capture_meta_live.json"
            meta.write_text('{"frame_in_simulation":4600}', encoding="utf-8")
            (root / "window_live.png").touch()
            with patch.object(playcheck, "_CAPTURES", root), patch.object(playcheck, "_CAP_META", meta):
                stale = "\n".join(playcheck.capture_notes(time.time() + 10))
                self.assertIn("window: (stale, ignored)", stale)
                self.assertNotIn("frame_in_simulation=", stale)
                self.assertIn("meta.frame_in_simulation=4600", "\n".join(playcheck.capture_notes(0)))

    def run_main(self, outcome, seeds=1):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            exe = root / "game.exe"
            exe.touch()
            args = ["playcheck", "--exe", str(exe), "--seeds", str(seeds)]
            with (patch.object(sys, "argv", args),
                  patch.object(playcheck, "_OUT", root),
                  patch.object(playcheck, "_DUMP", root / "dump.json"),
                  patch.object(playcheck, "subprocess") as subprocess,
                  patch.object(playcheck, "run_game", return_value=([], outcome)) as game,
                  patch.object(playcheck, "score", return_value=["no evidence"]),
                  patch.object(playcheck, "capture_notes", return_value=[])):
                subprocess.run.return_value.returncode = 0
                if outcome == "complete":
                    playcheck.main()
                else:
                    with self.assertRaises(SystemExit) as error:
                        playcheck.main()
                    self.assertEqual(error.exception.code, 1)
                self.assertEqual(game.call_count, 1)
                self.assertIn(f"capture outcome: {outcome}",
                              (root / "playcheck_summary.md").read_text(encoding="utf-8"))

    def test_guard_is_failure_and_keeps_summary(self):
        self.run_main("memory guard: game_private=8.72GB > 8")

    def test_multi_seed_stops_before_aggregation_on_timeout(self):
        self.run_main("time limit reached before capture requirements", seeds=3)

    def test_completed_capture_succeeds(self):
        self.run_main("complete")

    def test_bare_studio_scene_seeds_the_shipped_refinery_plot(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            env = {}
            with patch.object(playcheck, "_OUT", root):
                playcheck.ensure_studio_plot(env, "studio")
            request = Path(env["RUST_ENGINE_STUDIO_PLOT"])
            self.assertTrue(request.is_file())
            self.assertTrue((request.parent / "building_bays.json").is_file())
            self.assertTrue((request.parent / "albedo.png").is_file())
            self.assertTrue((request.parent / "emission_powered.png").is_file())
            plot = __import__("json").loads(request.read_text(encoding="utf-8"))
            self.assertEqual(plot["catalog_id"], "industrial_fuel_refinery.pk7_twin_hc_successor")
            self.assertEqual(plot["footprint"], [6, 6])
            self.assertIn("Oil", plot["stock"])
            self.assertTrue(Path(env["RUST_ENGINE_STUDIO_MASSING"]).is_file())
            focus = env["VFX_CAPTURE_FOCUS"].split(",")
            self.assertEqual(len(focus), 3)
            self.assertAlmostEqual(float(focus[0]), 32.0, places=1)
            self.assertAlmostEqual(float(focus[1]), 31.5, places=1)

    def test_studio_plot_keeps_an_existing_studio_request(self):
        env = {"RUST_ENGINE_STUDIO_PLOT": "already.json"}
        playcheck.ensure_studio_plot(env, "studio")
        self.assertEqual(env["RUST_ENGINE_STUDIO_PLOT"], "already.json")
        self.assertNotIn("VFX_CAPTURE_FOCUS", env)

    def test_fresh_capture_requires_a_valid_dump_even_at_tick_zero(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            capture, dump = root / "capture.png", root / "dump.json"
            started = time.time() - 2
            capture.touch()
            with patch.object(playcheck, "_DUMP", dump):
                self.assertFalse(playcheck.capture_ready(capture, started, 0, 0))
                dump.write_text("{}", encoding="utf-8")
                self.assertFalse(playcheck.capture_ready(capture, started, 0, 0))
                dump.write_text('{"tick": 0}', encoding="utf-8")
                self.assertTrue(playcheck.capture_ready(capture, started, 0, 0))
                self.assertFalse(playcheck.capture_ready(capture, started, 1, 0))
                self.assertFalse(playcheck.capture_ready(capture, started, 0, 100))


if __name__ == "__main__":
    unittest.main()
