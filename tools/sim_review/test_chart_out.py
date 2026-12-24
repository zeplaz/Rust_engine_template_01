"""Layout helpers of chart_out: labels that would cover each other are moved apart."""

import sys
import unittest
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt

sys.path.insert(0, str(Path(__file__).resolve().parent))
from chart_out import layout_issues, spread_texts


class SpreadTextsTests(unittest.TestCase):
    def test_stacked_labels_move_apart_and_the_first_stays(self):
        fig, ax = plt.subplots()
        first = ax.text(0.5, 0.5, "10 to 2: 1.1 km")
        others = [
            ax.text(0.5, 0.5, "2 to 10: 1.1 km"),
            ax.annotate("Player HQ", (0.5, 0.5), xytext=(6, 6), textcoords="offset points"),
            ax.annotate("2.7", (0.5, 0.5)),
        ]
        self.assertTrue(layout_issues(fig))
        before = first.get_window_extent().bounds
        spread_texts(fig, [first, *others])
        self.assertEqual(layout_issues(fig), [])
        self.assertEqual(first.get_window_extent().bounds, before)
        plt.close(fig)


if __name__ == "__main__":
    unittest.main()
