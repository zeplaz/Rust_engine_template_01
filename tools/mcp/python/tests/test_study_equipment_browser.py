"""B2.5–B2.6 browser filters, cards, ghost, instance inspector edits and variant publish."""
from dataclasses import replace
import json
import os
import shutil
from pathlib import Path

import pytest

from rust_engine_mcp import equipment_variants as variants
from rust_engine_mcp import process_kits as pk
from rust_engine_mcp import study_equipment as se
from rust_engine_mcp import study_equipment_browser as eb
from rust_engine_mcp.paths import repo_root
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


def _workspace_tmp_dir() -> Path:
    """A scratch directory inside the workspace.

    The DSH sandbox denies reading the system temp and refuses subdirectories inside
    ``tempfile.mkdtemp`` dirs, so allocate a top-level dir under the repo root instead.
    """
    for n in range(10000):
        candidate = repo_root() / f".art_kit_tmp_{os.getpid()}_{n}"
        try:
            candidate.mkdir()
        except FileExistsError:
            continue
        return candidate
    raise RuntimeError("Could not allocate a scratch directory.")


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
    flare = [c for _, cs in eb.browse(s, search="flare", family="refinery") for c in cs]
    assert "flare_stack" in {c["piece_id"] for c in flare}
    assert {c["root_id"] for c in flare} == {"flare_stack", "flare_tall"}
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
    assert c["clearance_m"] == 4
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


# ------------------------------------------------------------------ footprint modifier + publish

def test_editor_state_undo_redo_reset_and_cancel_preserve_source():
    base = se.library()[1]["cdu_column"]
    original = dict(base)
    state = variants.EditorState(width=2, depth=2, radius=0, inherit=True, capacity="", workers="")
    assert not state.changed()
    state.edit(width=3, depth=4)
    assert state.changed() and (state.width, state.depth) == (3, 4)
    state.edit(radius=2, inherit=False)
    state.undo()
    assert (state.radius, state.inherit) == (0, True)
    state.undo()
    assert (state.width, state.depth) == (2, 2) and not state.changed()
    state.redo()
    state.redo()
    assert (state.width, state.depth) == (3, 4) and state.radius == 2 and state.inherit is False
    state.reset()
    assert (state.width, state.depth) == (2, 2) and not state.changed()
    # "Cancel" discards the draft: building one never mutates the source piece.
    trial = variants.draft(base, 3, 4, clearance_bays=1, rated_capacity_per_tick=9.0, workers_required=3)
    assert trial["piece_id"] == "cdu_column" and trial["footprint_bays"] == [3, 4]
    assert base == original


def test_resize_centres_and_invalid_shrink_is_refused():
    kits = se.library()[0]
    base = se.library()[1]["cdu_column"]  # 2 x 2 bays
    enlarged = variants.draft(base, 3, 4)
    assert enlarged["footprint_bays"] == [3, 4]
    assert variants.geometry_fit(enlarged) is None
    # Shrinking to 1 x 1 leaves the column and drum outside the footprint.
    assert variants.geometry_fit(variants.draft(base, 1, 1)) is not None
    problems = variants.publish_problems(kits, "refinery", "cdu_column", 1, 1, slug="tiny")
    assert any("beyond" in p or "spills" in p for p in problems)
    # Fixed-module pieces refuse to be resized at all.
    with pytest.raises(ValueError, match="fixed module"):
        variants.resize(se.library()[1]["prop_vent"], 2, 2)


def test_publish_to_temporary_kit_dir_loads_ron_and_json_and_preserves_source():
    tmp = _workspace_tmp_dir()
    try:
        kit_dir = tmp / "assets" / "configs" / "buildings" / "process_kits"
        kit_dir.mkdir(parents=True)
        shutil.copy(repo_root() / pk.KIT_DIR / "refinery.ron", kit_dir / "refinery.ron")
        new_id = variants.save("cdu_column", "small", 3, 4, rated_capacity_per_tick=6.0,
                               workers_required=8, root=tmp)
        assert new_id == "cdu_column__small"
        ron_path = kit_dir / f"zz_variant_{new_id}.ron"
        json_path = ron_path.with_suffix(".json")
        assert ron_path.exists() and json_path.exists()
        ron_data = pk.parse_ron(ron_path.read_text(encoding="utf-8"))
        json_data = json.loads(json_path.read_text(encoding="utf-8"))
        assert ron_data == json_data
        assert ron_data["family"] == "refinery"
        piece = ron_data["pieces"][0]
        assert piece["piece_id"] == new_id and piece["footprint_bays"] == [3, 4]
        # The repository library keeps the old id and dimensions untouched.
        base = se.library()[1]["cdu_column"]
        assert base["piece_id"] == "cdu_column" and base["footprint_bays"] == [2, 2]
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def test_publish_preview_reports_source_target_and_problems():
    s = draft()
    preview = eb.publish_preview(s, "cdu_column", slug="wide", width=4, depth=4, clearance_bays=1,
                                 rated_capacity_per_tick=5.0, workers_required=4,
                                 recipe=se.recipe_for(s.catalog_id) if s.catalog_id else None)
    assert preview["problems"] == []
    assert preview["base_id"] == "cdu_column" and preview["target_id"] == "cdu_column__wide"
    assert preview["dims"]["old"] == (2, 2) and preview["dims"]["new"] == (4, 4)
    assert preview["clearance"]["bays"] == 1
    assert preview["root_id"] == preview["predecessor_id"] == "cdu_column"
    assert preview["comparison"]["after"]["rated_capacity_per_tick"] == 5.0
    assert preview["impact"]["kit_references"]
    bad = eb.publish_preview(s, "cdu_column", slug="wide", width=1, depth=1)
    assert bad["problems"]


def test_replace_with_variant_is_atomic_and_keeps_old_id():
    s = draft()
    cdu = ids(s)["cdu_column"]
    updated, same = eb.replace_with_variant(s, cdu, "vdu_column")
    assert same == cdu and row_of(updated, cdu) == (3, 7, "vdu_column", 0)
    assert (0, 7, "fired_heater", 0) in updated.equipment  # other instance untouched
    assert "cdu_column" in se.library()[1]  # old kit id remains a live piece


def test_successor_preview_and_reassign_only_the_selected_recipient(tmp_path, monkeypatch):
    kit_dir = tmp_path / pk.KIT_DIR
    kit_dir.mkdir(parents=True)
    shutil.copy(repo_root() / pk.KIT_DIR / "refinery.ron", kit_dir / "refinery.ron")
    first = variants.save("cdu_column", "first", 2, 2, root=tmp_path, rated_capacity_per_tick=6.0)
    second = variants.save(first, "second", 2, 2, root=tmp_path, rated_capacity_per_tick=9.0)
    kits, pieces = se.library()
    revisions = [piece for piece in pk.load_kits(tmp_path)["refinery"]["pieces"] if piece["piece_id"] in (first, second)]
    refinery = kits["refinery"]
    test_kits = {**kits, "refinery": dict(refinery, pieces=[*refinery["pieces"], *revisions])}
    test_pieces = {**pieces, **{piece["piece_id"]: piece for piece in revisions}}
    monkeypatch.setattr(se, "library", lambda: (test_kits, test_pieces))
    s = draft()
    recipient = ids(s)["cdu_column"]
    s, _ = eb.replace_with_variant(s, recipient, first, expected_piece_id="cdu_column")
    x, y = next((x, y) for y in range(s.depth) for x in range(s.width)
                if se.placement_problem(s, x, y, first, 0) is None)
    s = se.place(s, x, y, first)
    old_consumer = next(iid for iid, row in instances(s) if row[:2] == (x, y))

    preview = eb.publish_preview(s, first, slug="third", width=2, depth=2,
                                 rated_capacity_per_tick=10.0, iid=recipient)
    assert preview["root_id"] == "cdu_column" and preview["predecessor_id"] == first
    assert preview["comparison"]["before"]["rated_capacity_per_tick"] == 6.0
    assert preview["comparison"]["after"]["rated_capacity_per_tick"] == 10.0
    assert set(preview["impact"]["source_instances"]) == {recipient, old_consumer}
    assert preview["impact"]["recipient_piece_id"] == first
    assert preview["impact"]["kit_references"] == [f"{second} lineage"]
    assert row_of(s, recipient)[2] == first

    with pytest.raises(ValueError, match="selected instance changed"):
        eb.replace_with_variant(s, recipient, second, expected_piece_id="cdu_column")
    with pytest.raises(ValueError, match="Publish it before replacing"):
        eb.replace_with_variant(s, recipient, preview["target_id"], expected_piece_id=first)
    updated, same = eb.replace_with_variant(s, recipient, second, expected_piece_id=first)
    assert same == recipient and row_of(updated, recipient)[2] == second
    assert row_of(updated, old_consumer) == row_of(s, old_consumer)
    assert row_of(s, recipient)[2] == first
