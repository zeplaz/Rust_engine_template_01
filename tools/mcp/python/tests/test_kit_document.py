"""STU-KIT-DOC: kit editing, drafts and publishing without touching the source kit."""

import json
import shutil

import pytest

from rust_engine_mcp import equipment_variants as variants
from rust_engine_mcp import kit_document as kd
from rust_engine_mcp import process_kits as pk
from rust_engine_mcp.paths import repo_root


@pytest.fixture
def kits():
    return pk.load_kits()


@pytest.fixture
def root(tmp_path):
    (tmp_path / pk.KIT_DIR).mkdir(parents=True)
    for path in pk.kit_files():
        if not path.name.startswith("zz_"):
            for source in (path, path.with_suffix(".json")):
                shutil.copy(source, tmp_path / pk.KIT_DIR)
    return tmp_path


def texts(doc, kits):
    return [p.text for p in doc.problems(kits)]


def test_every_library_kit_opens_clean_and_blank_kits_are_valid(kits):
    for kit in kits.values():
        for piece in kit["pieces"]:
            doc = kd.KitDocument.from_kit(kits, piece["piece_id"])
            assert texts(doc, kits) == [], piece["piece_id"]
            assert not doc.dirty and doc.changes() == []
    assert texts(kd.KitDocument.new("refinery"), kits) == []


def test_edits_undo_one_step_each_and_a_drag_is_one_step(kits):
    doc = kd.KitDocument.from_kit(kits, "cdu_column")
    start = json.dumps(doc.piece)
    index = doc.add("parts", "Cone")
    for step in range(5):
        doc.move("parts", index, 4 + step / 10, 4, merge="drag")
    doc.seal()
    port = doc.add("ports", "Power")
    doc.edit_row("ports", port, {"direction": "input", "resource_id": "power"})
    doc.edit_row("ports", port, {"resource_id": None})
    assert "resource_id" not in doc.piece["ports"][port]
    doc.duplicate("ports", port)
    assert len({p["id"] for p in doc.piece["ports"]}) == len(doc.piece["ports"])
    doc.remove("ports", port)
    steps = 0
    while doc.undo():
        steps += 1
    assert steps == 7 and json.dumps(doc.piece) == start and not doc.dirty
    while doc.redo():
        pass
    assert len(doc.parts()) == 3


def test_problems_name_the_row_and_never_crash_on_half_typed_values(kits):
    doc = kd.KitDocument.from_kit(kits, "cdu_column")
    doc.edit_row("parts", 0, {"size": {"d": 0}})
    doc.edit_row("parts", 1, {"size": {"l": float("nan")}})
    assert [(p.group, p.index) for p in doc.problems(kits)] == [("parts", 0), ("parts", 1)]
    doc.undo(), doc.undo()
    doc.move("parts", 1, 40, 4)
    found = doc.problems(kits)
    assert [(p.group, p.index) for p in found] == [("parts", 1)], found
    doc.undo()
    doc.set_field("game_height_m", 121.0)
    assert "at most 120 m" in texts(doc, kits)[0]
    with pytest.raises(ValueError, match="at least one part"):
        kd.KitDocument.new("refinery").remove("parts", 0)


def test_successor_publishes_beside_an_untouched_source(root):
    before = {p.name: p.read_bytes() for p in (root / pk.KIT_DIR).iterdir()}
    doc = kd.KitDocument.from_kit(pk.load_kits(root), "flare_stack")
    top = doc.parts()[0]
    shape = next(iter(top["shape"]))
    doc.edit_row("parts", 0, {"size": {"h": next(iter(top["shape"].values()))["h"] + 10}})
    doc.match_height()
    doc.add("lights", "Beacon")
    assert any(line.startswith("Height") for line in doc.changes()), shape
    pid = doc.publish("tall", root=root)
    assert pid == "flare_stack__tall"
    kits = pk.load_kits(root)
    published = next(p for k in kits.values() for p in k["pieces"] if p["piece_id"] == pid)
    assert published["studio_variant_of"] == published["studio_predecessor_id"] == "flare_stack"
    assert published["primitive"] == doc.piece["primitive"] and pk.validate(kits) == []
    assert pk.stale_mirrors(root) == []
    assert all((root / pk.KIT_DIR / name).read_bytes() == data for name, data in before.items())
    with pytest.raises(ValueError, match="already exists"):
        doc.publish("tall", root=root)
    second = kd.KitDocument.from_kit(kits, pid)
    second.set_field("workers_required", 3)
    assert second.publish("tall_b", root=root) == "flare_stack__tall_b"


def test_blank_kit_publishes_as_an_original_and_stale_sources_are_refused(root):
    doc = kd.KitDocument.new("refinery")
    assert doc.publish("pump_skid", root=root) == "pump_skid"
    piece = next(p for p in pk.load_kits(root)["refinery"]["pieces"] if p["piece_id"] == "pump_skid")
    assert "studio_variant_of" not in piece
    changed = kd.KitDocument.from_kit(pk.load_kits(root), "pump_skid")
    changed.base["game_height_m"] = 9.0
    changed.set_field("mount", "Roof")
    with pytest.raises(ValueError, match="source kit changed"):
        changed.publish("roof", root=root)


def test_clearance_below_a_recipe_rule_is_reported(kits):
    doc = kd.KitDocument.from_kit(kits, "flare_stack")
    assert doc.clearance_conflicts(kits) == []
    doc.set_field(variants.CLEARANCE_OVERRIDE, 1)
    assert any("keeps 3 bays clear, this kit sets 1" in line for line in doc.clearance_conflicts(kits))
    doc.set_field(variants.CLEARANCE_OVERRIDE, 3)
    assert doc.clearance_conflicts(kits) == []


def test_drafts_reopen_unfinished_work_exactly(kits, tmp_path, monkeypatch):
    monkeypatch.setattr(kd, "repo_root", lambda: tmp_path)
    doc = kd.KitDocument.from_kit(kits, "cdu_column")
    doc.edit_row("parts", 0, {"size": {"d": 0}})
    assert doc.dirty
    path = doc.save_draft("Tall column")
    assert not doc.dirty and doc.save_draft("Tall column") == path
    again = kd.open_draft(path)
    assert (again.piece, again.base, again.family, again.name) == (doc.piece, doc.base, doc.family, "Tall column")
    broken = kd.drafts_root() / "broken" / "kit.json"
    broken.parent.mkdir()
    broken.write_text("{", encoding="utf-8")
    rows, unreadable = kd.list_drafts()
    assert [(row[0], row[2]) for row in rows] == [("Tall column", path)] and unreadable == ["broken"]
    assert repo_root() != tmp_path
