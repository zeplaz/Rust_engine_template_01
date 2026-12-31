"""GRID-FREQ dump compatibility and visual regression checks."""
import math
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from power_frequency_chart import draw, traces
from power_history_chart import _rows


class FrequencyHistory(unittest.TestCase):
    def test_split_loss_and_rejoin(self):
        rows = []
        for tick, hz in enumerate([50, 49.7, 49.2, 49.8, 50]):
            islands = [dict(id=int(tick >= 2), anchor_node="10", frequency_hz=hz, reserve_mw=4 + tick)]
            if tick in (1, 2, 3):
                islands.append(dict(id=2, anchor_node="20", frequency_hz=0 if tick == 2 else 50, reserve_mw=0))
            rows.append(dict(tick=tick, grid_islands=islands))
        series = traces(_rows({"sections": {"chain_history": {"rows": rows}}}))
        self.assertEqual(series["10"], (1, [50, 49.7, 49.2, 49.8, 50], [4, 5, 6, 7, 8]))
        self.assertTrue(math.isnan(series["20"][1][0]))
        self.assertEqual(series["20"][1][2], 0)
        self.assertTrue(math.isnan(series["20"][1][-1]))
        self.assertEqual(traces([{"tick": 2, "islands": 3}]), {})
        with TemporaryDirectory() as folder:
            path = Path(folder) / "frequency.png"
            draw(rows, "Synthetic split and recovery", path)
            self.assertTrue(path.exists())
            self.assertTrue(path.with_suffix(".json").exists())
