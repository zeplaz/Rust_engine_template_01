"""The one search: a hit of each kind from a temp root, the shared matching rule, and no rebuild per key."""

import json
from unittest.mock import Mock

import pytest

from art_pipeline_suite import studio_search
from rust_engine_mcp import kit_document, studio_projects, vehicle_document
from rust_engine_mcp.design_study import Study


@pytest.fixture
def temp_lists(tmp_path, monkeypatch):
    monkeypatch.setattr(studio_projects, "projects_root", lambda: tmp_path / "designs")
    monkeypatch.setattr(kit_document, "drafts_root", lambda: tmp_path / "kits")
    monkeypatch.setattr(vehicle_document, "grammar_dir", lambda: tmp_path / "vehicles")
    (tmp_path / "vehicles").mkdir()
    (tmp_path / "vehicles" / "bus_01.ron").write_text("()", encoding="utf-8")
    studio_projects.new_project("Building", "Harbour depot", Study())
    doc = kit_document.KitDocument.new("refinery")
    doc.save_draft("Spare flare")
    return tmp_path


def test_one_hit_of_each_kind(temp_lists):
    index = studio_search.build()
    assert not index.unreadable
    assert {e.kind for e in index.entries} == {"design", "kit", "kit_draft", "material", "vehicle", "vehicle_role", "lamp", "role"}
    assert [r.kind for _, rows, _ in index.query("harbour depot") for r in rows] == ["design"]
    assert [title for title, _, _ in index.query("spare flare")] == ["Equipment kits"]
    assert [r.key for _, rows, _ in index.query("vehicle bus") for r in rows] == ["bus_01", "passenger"]
    assert [r.key for _, rows, _ in index.query("lamp MOTORWAY fallen") for r in rows] == ["motorway/fallen"]


def test_designs_match_like_the_designs_page(temp_lists):
    index, records = studio_search.build(), studio_projects.design_records()
    for words in ("harbour", "depot draft", "building harbour", "harbour nothing"):
        page = [r["path"] for r in studio_projects.filter_designs(records, words)]
        assert [e.key for e in index.entries if e.kind == "design" and all(w in e.words for w in words.split())] == page


def test_groups_are_capped_and_a_broken_list_is_named():
    def many():
        return [studio_search.Entry("material", str(i), f"Material {i}", f"material {i}") for i in range(20)]

    index = studio_search.build((("Materials", many), ("Vehicles", Mock(side_effect=OSError("gone")))))
    ((title, rows, matches),) = index.query("material")
    assert (title, len(rows), matches, index.unreadable) == ("Materials", 8, 20, ("Vehicles",))
    assert index.query("   ") == []
