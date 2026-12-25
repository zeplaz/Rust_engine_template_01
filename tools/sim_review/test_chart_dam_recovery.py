import unittest

from chart_dam_recovery import breach_tick, column_counts, waiting_reasons
from chart_trucks import phase_spans


class DamRecoveryTest(unittest.TestCase):
    def test_cells_split_by_state_and_breach_is_first_broken(self):
        rows = [{"tick": 1, "dam_cols": []},
                {"tick": 2, "dam_cols": [[0, 0, 1.0, 0], [1, 0, 0.75, 0]]},
                {"tick": 3, "dam_cols": [[0, 0, 1.0, 0], [1, 0, 0.0, 0]]}]
        self.assertEqual(column_counts(rows), [(2, 1, 1, 0), (3, 1, 0, 1)])
        self.assertEqual(breach_tick(rows), 3)

    def test_working_states_are_not_waiting(self):
        d = {"truck_standing": {"0": {"open_orders": {"active": 4, "waiting: no route": 2}, "standing": {}}},
             "truck_stuck": {"held": [{"reason": "Occupied span closed"}]}}
        self.assertEqual(waiting_reasons(d), [("side 0 order: waiting: no route", 2),
                                              ("truck held on route: Occupied span closed", 1)])

    def test_parked_truck_stays_idle_until_its_next_sample(self):
        def row(tick, phase):
            return [tick, 0, 0, 0, 0, 0, 0, 0, phase]

        spans = phase_spans([row(0, "idle"), row(900, "hauling"), row(902, "hauling"), row(2000, "hauling")])
        self.assertEqual(spans, [("idle", 0, 900), ("hauling", 900, 902), ("hauling", 2000, 2000)])


if __name__ == "__main__":
    unittest.main()
