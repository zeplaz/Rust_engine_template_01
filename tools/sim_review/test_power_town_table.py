"""Pure diagnostic compatibility and service-denominator checks."""
import unittest
from unittest.mock import patch
import json

from power_town_table import eligible_share, main, ordered_stages, rows, service_evidence, site_lines


class PowerEvidenceTests(unittest.TestCase):
    def test_recovery_lists_served_site_even_if_disconnected_at_end(self):
        load = dict(eligible=True, site_id=22, owner_slot=1, demand_mw=17.5, served_mw=17.5)
        recovery = dict(stage="P4AiRecover", tick=10, loads=[load])
        final = dict(loads=[dict(load, served_mw=0, service_status="disconnected")])
        dump = dict(power_stages=dict(stages=[recovery]), power_flow=final)
        with patch("pathlib.Path.read_text", return_value=json.dumps(dump)), patch("builtins.print") as output:
            main()
        lines = [call.args[0] for call in output.call_args_list if "eligible site:22 " in call.args[0]]
        self.assertEqual([line.split("cause:")[-1] for line in lines], ["served", "disconnected"])

    def test_disconnected_terminal_does_not_change_dispatch_denominator(self):
        snap = dict(served_mw=9, demand_mw=9, eligible_served_mw=9,
                    eligible_demand_mw=26.5, disconnected_demand_mw=17.5,
                    load_rows_complete=True, loads=[dict(
                        eligible=True, site_id=5, owner_entity=42, demand_mw=17.5,
                        served_mw=0, service_status="disconnected", attach_node_ids=[],
                        island=None, pending=None)])
        text = service_evidence(snap)
        self.assertIn("dispatch=9/9MW eligible=9/26.5MW", text)
        self.assertIn("site:5 owner_entity:42 status:disconnected nodes:[]", text)
        self.assertIn("pending:unknown", text)

    def test_open_line_works_show_as_pending_service(self):
        snap = dict(eligible_demand_mw=2, eligible_served_mw=0, load_rows_complete=True,
                    pending_service=[dict(link_id=3, owner_slot=1, voltage="Low",
                                          stage="Cable", delivered_ratio=0.25)],
                    loads=[dict(eligible=True, site_id=5, demand_mw=2, served_mw=0, pending=[3])])
        text = service_evidence(snap)
        self.assertIn("pending_service=link:3(owner_slot:1 Low Cable delivered:0.25)", text)
        self.assertIn("pending:link:3 ", text)
        self.assertIn("pending_service=no_open_line_works",
                      service_evidence(dict(snap, pending_service=[])))

    def test_legacy_dump_does_not_claim_complete_service(self):
        self.assertIn("eligible=unavailable", service_evidence(dict(served_mw=9, demand_mw=9)))
        self.assertTrue(rows({}))

    def test_repeated_stages_are_preserved_in_tick_order(self):
        stages = [dict(stage="S5", tick=30), dict(stage="S1", tick=10), dict(stage="S5", tick=20)]
        result = ordered_stages(dict(power_stages=dict(stages=stages)))
        self.assertEqual([s["tick"] for s in result], [10, 20, 30])
        self.assertEqual([s["stage"] for s in result], ["S1", "S5", "S5"])

    def test_missing_rows_cannot_claim_no_unserved_site(self):
        self.assertIn("first_unserved=unknown", service_evidence(dict(eligible_demand_mw=17.5)))

    def test_zero_demand_does_not_claim_intentional_idle(self):
        text = service_evidence(dict(eligible_demand_mw=0, eligible_served_mw=0,
                                    load_rows_complete=True, loads=[dict(
                                        eligible=True, demand_mw=0, served_mw=0,
                                        service_status="no_demand", intentional_idle=None)]))
        self.assertIn("first_unserved=none", text)
        self.assertIn("intentional_idle=unknown", text)

    def test_reported_zero_is_distinct_from_missing_service(self):
        missing = dict(demand_mw=9, eligible_demand_mw=26.5)
        self.assertIn("dispatch=unknown/9MW eligible=unavailable", service_evidence(missing))
        self.assertIn("first_unserved=unknown", service_evidence(missing))
        partial = dict(missing, eligible_served_mw=9, load_rows_complete=False,
                       loads=[dict(site_id=5, eligible=True, demand_mw=17.5, served_mw=0)])
        self.assertIn("first_observed_unserved=site:5", service_evidence(partial))
        partial["loads"][0]["served_mw"] = None
        self.assertIn("first_unserved=unknown", service_evidence(partial))

    def test_trip_recovery_sequence_and_pending_are_not_inferred(self):
        def snapshot(tick, served, status, trips, idle=None):
            return dict(stage="P4AiRecover", tick=tick, demand_mw=26.5, served_mw=served,
                        eligible_demand_mw=26.5, eligible_served_mw=served,
                        disconnected_demand_mw=0, load_rows_complete=True,
                        trips_total=trips, intentional_idle_load_count=idle,
                        loads=[dict(eligible=True, site_id=1, owner_entity=41,
                                    attach_node_ids=[13], island=1, demand_mw=9,
                                    served_mw=9, service_status="served", pending=None),
                               dict(eligible=True, site_id=5, owner_entity=42,
                                    attach_node_ids=[14], island=1, demand_mw=17.5,
                                    served_mw=served-9, service_status=status, pending=None)])
        before=snapshot(10,26.5,"served",0)
        tripped=snapshot(20,9,"unserved",1)
        recovered=snapshot(30,26.5,"served",1,0)
        stages=ordered_stages(dict(power_stages=dict(stages=[recovered,before,tripped])))
        self.assertEqual([s["tick"] for s in stages],[10,20,30])
        a,b,c=map(service_evidence,stages)
        self.assertIn("first_unserved=none",a)
        self.assertIn("site:5 owner_entity:42 status:unserved nodes:[14] island:1 pending:unknown",b)
        self.assertIn("trips_total=1",b)
        self.assertIn("first_unserved=none",c)
        self.assertIn("intentional_idle=0",c)
        self.assertIn("intentional_idle=unknown",a)
        self.assertIn("trips_total=1",c)

    def test_legacy_rows_expose_observed_deficit_without_fabricating_denominator(self):
        text=service_evidence(dict(served_mw=9, demand_mw=9,
                                   loads=[dict(island=None,demand_mw=17.5,served_mw=0)]))
        self.assertIn("dispatch=9/9MW eligible=unavailable",text)
        self.assertIn("observed_no_island_demand=17.5MW (reported rows only)",text)

    def test_recovery_cannot_pass_on_dispatch_only(self):
        legacy = dict(stage="P4AiRecover", demand_mw=9, served_mw=9)
        missed = dict(legacy, eligible_demand_mw=26.5, eligible_served_mw=9)
        restored = dict(missed, eligible_served_mw=26.5)
        self.assertIsNone(eligible_share(legacy))
        self.assertLess(eligible_share(missed), 0.8)
        self.assertAlmostEqual(eligible_share(restored), 1.0)
        for sample, verdict in [(legacy, "skip"), (missed, "FAIL"), (restored, "pass")]:
            result = next(row for row in rows(dict(power_stages=dict(stages=[sample]))) if row[0] == "PG-20")
            self.assertEqual(result[2], verdict)

    def test_every_eligible_site_is_listed_with_owner_and_cause(self):
        def load(site, served, status, **extra):
            return dict(eligible=True, site_id=site, owner_entity=4294965766, demand_mw=2.0,
                        served_mw=served, service_status=status, **extra)
        snap = dict(loads=[load(4, 0.0, "unserved"), load(1, 0.0, "disconnected", island=None),
                           load(2, 0.0, "shed", owner_slot=1), load(3, 0.0, "unserved", intentional_idle=True),
                           load(5, 2.0, "served")])
        lines = site_lines(snap)
        self.assertEqual([line.split()[0] for line in lines], ["site:1", "site:2", "site:3", "site:4"])
        self.assertEqual([line.rsplit("cause:", 1)[1] for line in lines],
                         ["disconnected", "shed", "intentionally_idle", "unknown"])
        self.assertIn("owner_entity:4294965766", lines[0])
        self.assertIn("island:none", lines[0])
        self.assertIn("owner_slot:1", lines[1])
        self.assertIn("owner_slot:unknown", lines[0])
        self.assertEqual(len(site_lines(snap, include_served=True)), 5)

    def test_trip_and_opened_switch_are_told_apart(self):
        def load(site, isolated_by):
            return dict(eligible=True, site_id=site, demand_mw=2.0, served_mw=0.0,
                        service_status="unserved", isolated_by=isolated_by)
        lines = site_lines(dict(loads=[load(1, "protection_trip"), load(2, "open_switch"), load(3, None)]))
        self.assertEqual([line.rsplit("cause:", 1)[1] for line in lines],
                         ["tripped", "switch_open", "unknown"])


if __name__ == "__main__":
    unittest.main()
