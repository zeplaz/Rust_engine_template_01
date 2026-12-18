"""B2.5–B2.6 browser filters, cards, ghost and instance inspector edits."""
from dataclasses import replace

import pytest

from rust_engine_mcp import study_equipment as se
from rust_engine_mcp import study_equipment_browser as eb
from rust_engine_mcp.study_instances import instances, row_of
from rust_engine_mcp.study_plan import catalog_building

REFINERY = "industrial_fuel_refinery"


def draft():
    _, base, _ = catalog_building(REFINERY)
    s = replace(base, edits=tuple((x, y, 0) for y in range(5, base.depth) for x in range(base.width)))
    s = se.place(s, 3, 7, "cdu_column")
    return se.place(s, 0, 7, "fired_heater")


def ids(s):
    return {row[2]: iid for iid, row in instances(s)}


def test_filters_search_and_grouping():
    s = draft()
    required = [c for _, cards in eb.browse(s, filter="Required") for c in cards]
    assert required and all(c["role"] == "Required" for c in required)
    installed = {c["piece_id"] for _, cards in eb.browse(s, filter="Installed") for c in cards}
    assert installed == {"cdu_column", "fired_heater"}
    optional = [c for _, cards in eb.browse(s, filter="Optional") for c in cards]
    assert optional and all(c["role"] == "Optional" for c in optional)
    by_slot = dict(eb.browse(s, filter="Required", group="Recipe slot"))
    assert "Required · flare" in by_slot
    assert [c["piece_id"] for _, cs in eb.browse(s, search="flare", family="refinery") for c in cs] == ["flare_stack"]
    assert eb.browse(s, search="refinery pipe")  # kit + function words
    with pytest.raises(ValueError):
        eb.browse(s, filter="Nope")


def test_requirement_filter_lands_on_missing_stage():
    spec = eb.requirement_filter("flare")
    hits = [c["piece_id"] for _, cs in eb.browse(draft(), **spec) for c in cs]
    assert "flare_stack" in hits


def test_card_units_and_unknowns_are_named_not_zero():
    c = eb.card(draft(), "flare_stack")
    assert c["dims_m"][0] == c["footprint_bays"][0] * 4
    assert c["capacity"] is None and "capacity" in c["capacity_note"].lower()
    assert c["clearance_m"] == 12
    assert c["scale"].startswith("1 bay = 4 m")
    assert c["mount"] and c["geometry"]


def test_optional_piece_lists_missing_required_dependencies():
    deps = eb.missing_dependencies(draft(), "vdu_column")
    assert any("required stage flare" == d for d in deps)


def test_ghost_shows_cells_ports_and_verdict():
    g = eb.ghost(draft(), "vdu_column", 6, 9, 0)
    assert g["cells"] and g["problem"] is None
    blocked = eb.ghost(draft(), "flare_stack", 3, 7, 0)
    assert "overlaps" in blocked["problem"]


def test_instance_connections_lost_before_swap_and_attachments_hidden():
    s = draft()
    cdu = ids(s)["cdu_column"]
    assert {c["kind"] for c in eb.connections(s, cdu)} == {"Pipe"}
    portless = [p for p, piece in se.library()[1].items() if not piece.get("ports")]
    if portless:
        assert eb.lost_connections(s, cdu, portless[0])
    found, reason = eb.attachments(s, cdu)
    assert found == [] and "attachments" in reason
    card = eb.instance_card(s, cdu)
    assert card["instance"] == cdu and card["bay"] == (3, 7)


def test_edit_reset_remove_keep_identity_and_label_change_kind():
    s = draft()
    cdu = ids(s)["cdu_column"]
    finish = se.finish_choices()[0]
    painted, same = eb.edit_instance(s, cdu, finish=finish)
    assert same == cdu and eb.change_kind(s, painted)[0] == "Cosmetic"
    moved, _ = eb.edit_instance(painted, cdu, x=4, y=9, turn=1)
    assert row_of(moved, cdu) == (4, 9, "cdu_column", 1)
    assert eb.change_kind(painted, moved)[0] == "Simulation"
    reset, _ = eb.reset_instance(moved, cdu)
    assert row_of(reset, cdu)[3] == 0 and eb.instance_card(reset, cdu)["finish"] is None
    gone = eb.remove_instance(reset, cdu)
    assert cdu not in {r[0] for r in gone.equipment_ids}
