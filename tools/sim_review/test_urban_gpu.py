"""Offline checks for the architectural occlusion benchmark."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

if __package__:
    from . import urban_gpu as urban
else:
    import urban_gpu as urban


class UrbanFixtureTests(unittest.TestCase):
    def test_profile_and_matched_plot_exports(self):
        heights = urban.district().heights()
        self.assertEqual(set(heights.values()), set(range(6, 13)))
        self.assertEqual(len(heights), 25 * 6 * 6)
        self.assertTrue(all(x % 8 in range(1, 7) and y % 8 in range(1, 7)
                            for x, y in heights))
        with tempfile.TemporaryDirectory() as tmp, patch.object(
                urban.gt, "run_dir", side_effect=lambda name: Path(tmp) / name):
            base = urban.prepare("close", False)
            probe = urban.prepare("close", True)
            for name in ("building_bays.json", "capture_focus.txt", "studio_plot.json"):
                self.assertEqual((base / name).read_bytes(), (probe / name).read_bytes())
            self.assertEqual((base / "capture_focus.txt").read_text(), "32.0,25.0,64")

    def test_missing_geometry_or_wrong_mode_cannot_pass(self):
        world = dict(site_occlusion_cull=True, site_instances_submitted=0,
                     site_instances_occluded=0, site_live_chunks=4)
        dump = dict(pixel_world=world, perf=dict(avg_ms=10, p95_ms=12, samples=10))
        with self.assertRaisesRegex(ValueError, "Insufficient"):
            urban.report(dump, True)
        world.update(site_instances_submitted=1100, site_instances_occluded=120)
        with self.assertRaisesRegex(ValueError, "mode"):
            urban.report(dump, False)
        self.assertEqual(urban.report(dump, True)["candidates"], 1220)


if __name__ == "__main__":
    unittest.main()
