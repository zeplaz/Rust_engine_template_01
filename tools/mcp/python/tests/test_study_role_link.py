"""B2.1–B2.4 Role & Game Link model: compare, apply preserves plan, template is a new draft."""
from dataclasses import replace

from rust_engine_mcp import study_equipment as se
from rust_engine_mcp import study_role_link as link
from rust_engine_mcp.study_plan import catalog_building

REFINERY = "industrial_fuel_refinery"


def draft(catalog_id=""):
    _, base, _ = catalog_building(REFINERY)
    s = replace(base, catalog_id=catalog_id,
                edits=tuple((x, y, 0) for y in range(5, base.depth) for x in range(base.width)))
    return se.place(s, 3, 7, "cdu_column")


def test_compare_never_mutates_and_lists_profile_deltas():
    s = draft()
    result = link.compare(s, REFINERY)
    assert result["current"]["name"] == link.UNLINKED
    assert result["candidate"]["inputs"] and result["candidate"]["outputs"] == ["Gasoline", "Diesel", "JetFuel", "Residue"]
    keys = [r["key"] for r in result["rows"]]
    assert keys == ["power_mw", "workers", "buffer"]
    power = result["rows"][0]
    assert power["current"] is None and power["recomputed"] > 0   # unknown is never 0
    assert "unknown" in power["text"]
    assert result["missing_stages"] and "distillation" not in result["missing_stages"]


def test_draft_tags_recompute_against_inherited_catalogue_values():
    s = draft(REFINERY)
    tagged = replace(s, zones=tuple((x, y, "Workshop") for x, y in s.heights()))
    rows = {r["key"]: r for r in link.compare(tagged, REFINERY)["rows"]}
    assert rows["workers"]["inherited"] == 4 and rows["workers"]["recomputed"] == 12
    assert rows["workers"]["source"] == "recomputed" and rows["workers"]["delta_tags"] == 8


def test_plan_facts_and_spatial_discrepancies():
    s = draft()
    result = link.compare(s, REFINERY)
    plan = result["plan"]
    assert plan["envelope_tiles"] == (3, 3)
    assert plan["occupied_m2"] == len(s.heights()) * 16
    assert plan["sockets"]
    missing = [d for d in result["discrepancies"] if d["kind"] == "missing"]
    assert missing and all(d["action"][0] == "equipment" and not d["cells"] for d in missing)
    wide = replace(s, width=16)  # 4 tiles across against a 3-tile role
    clash = [d for d in link.discrepancies(wide, REFINERY) if d["kind"] == "footprint"]
    assert not clash


def test_apply_preserves_all_plan_work_and_unlink_keeps_draft():
    s = draft()
    linked = link.apply_role(s, REFINERY)
    assert replace(linked, catalog_id="") == s
    assert link.unlink(linked) == s


def test_template_is_a_new_draft():
    s = draft()
    name, fresh, _ = link.template_draft(REFINERY)
    assert fresh is not s and fresh.catalog_id == REFINERY and fresh.equipment == ()
    assert s.equipment  # open draft untouched


def test_export_block_only_for_game_export_and_summary():
    assert "Unlinked" in link.export_block_reason(draft())
    assert "street face" in link.export_block_reason(draft(REFINERY))
    _, clear, _ = catalog_building(REFINERY)
    assert link.export_block_reason(replace(clear, width=16)) == ""
    assert "missing" in link.link_summary(draft(REFINERY))
    assert link.link_summary(draft()) == "Role · " + link.UNLINKED


def test_candidate_construction_cost_uses_authored_floor_volume():
    from rust_engine_mcp.study_role import construction_cost
    s = draft()
    from math import ceil
    assert construction_cost(s) == ceil(sum(s.heights().values()) * 100 / 16)
    assert construction_cost(s, {"construction_cost_per_tile_floor": 37}) == ceil(sum(s.heights().values()) * 37 / 16)


def test_role_compatibility_uses_plan_stages_and_export_limits():
    from rust_engine_mcp.study_export_extent import study_limits
    s = draft()
    review = link.compare(s, REFINERY)
    assert review["candidate"]["fits"] == study_limits(replace(s, catalog_id=REFINERY))["ok"]
    assert review["compatibility"]["production"] is False
    assert review["compatibility"]["missing_stages"] == review["missing_stages"]
    assert not any(issue["kind"] == "footprint" for issue in review["discrepancies"])
