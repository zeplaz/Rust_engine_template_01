"""Semantic ports: opt-in metadata survives kit publication without changing source IDs."""
import copy
import json
import shutil

import pytest

from rust_engine_mcp import equipment_variants as variants
from rust_engine_mcp import process_kits as pk
from rust_engine_mcp import study_equipment_browser as browser
from rust_engine_mcp.paths import repo_root


def _source():
    kits = pk.load_kits()
    return next(p for p in kits["refinery"]["pieces"] if p["piece_id"] == "cdu_column")


def test_typed_port_pair_is_ordered_and_legacy_is_visual_only():
    old = dict(id="feed", kind="Pipe", facing="West", local_m=[0, 2, 2])
    src = dict(old, direction="output", resource_id="oil", capacity_per_tick=5.0)
    dst = dict(old, direction="input", resource_id="oil", clearance_m=0.25)
    assert pk.port_pair_problem(src, dst) is None
    assert "direction" in pk.port_pair_problem(dst, src)
    assert pk.port_pair_problem(dst, src, ordered=False) is None
    assert "resources" in pk.port_pair_problem(src, dict(dst, resource_id="water"))
    assert "kinds" in pk.port_pair_problem(src, dict(dst, kind="Rail"))
    assert pk.port_pair_problem(src, old) is None
    assert "direction" not in old
    assert browser._missing_port_kinds({"ports": [src]}, [dict(dst, resource_id="water")]) == ["Pipe"]


@pytest.mark.parametrize("change, words", [
    ({"direction": "sideways"}, "direction"),
    ({"resource_id": ""}, "resource_id"),
    ({"capacity_per_tick": True}, "capacity"),
    ({"capacity_per_tick": float("nan")}, "capacity"),
    ({"clearance_m": -0.01}, "clearance"),
    ({"local_m": [999, 0, 0]}, "outside"),
    ({"local_m": [0, 1]}, "local_m"),
])
def test_port_draft_refuses_invalid_metadata(change, words):
    source = _source()
    port_id = source["ports"][0]["id"]
    with pytest.raises(ValueError, match=words):
        variants.draft(source, 2, 2, port_edits={port_id: change})


def test_port_edit_round_trip_retains_old_consumer_and_undo(tmp_path):
    source = _source()
    before = copy.deepcopy(source)
    port_id = source["ports"][0]["id"]
    change = {"direction": "input", "resource_id": "crude",
              "capacity_per_tick": 2.5, "clearance_m": 0.0}
    state = variants.EditorState(2, 2, 0, True)
    state.edit(port_edits={port_id: change})
    assert state.undo() and not state.port_edits
    assert state.redo() and state.port_edits[port_id] == change
    kit_dir = tmp_path / pk.KIT_DIR
    kit_dir.mkdir(parents=True)
    shutil.copy(repo_root() / pk.KIT_DIR / "refinery.ron", kit_dir)
    new_id = variants.save(source["piece_id"], "typed", 2, 2, root=tmp_path,
                           port_edits=state.port_edits)
    file = kit_dir / f"zz_variant_{new_id}.ron"
    ron = pk.parse_ron(file.read_text(encoding="utf-8"))
    assert ron == json.loads(file.with_suffix(".json").read_text(encoding="utf-8"))
    port = next(p for p in ron["pieces"][0]["ports"] if p["id"] == port_id)
    assert all(port[k] == v for k, v in change.items())
    original = next(p for p in pk.load_kits(tmp_path)["refinery"]["pieces"] if p["piece_id"] == source["piece_id"])
    assert original == before == source
    text = file.read_text(encoding="utf-8")
    assert "direction: input" in text and "capacity_per_tick: Some(2.5)" in text
