"""CAT-5: the Designs page publishes, searches, and reports where a design appears.

Pure helpers (no Tk) cover the search/status derivation and the role menu-placement display
and refusal; a stub-based test covers the Publish button wiring into CAT-4's ``publish``.
"""
import json
from dataclasses import asdict

import pytest

from rust_engine_mcp import studio_promote, studio_projects
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.studio_projects import (design_records, filter_designs, placement_for,
                                             project_design_id)


def _repo(tmp_path, monkeypatch):
    monkeypatch.setattr(studio_projects, "repo_root", lambda: tmp_path)
    monkeypatch.setattr(studio_promote, "repo_root", lambda: tmp_path)
    return tmp_path


def _taxonomy(tmp_path):
    catalog = tmp_path / "assets/configs/buildings"
    catalog.mkdir(parents=True, exist_ok=True)
    (catalog / "library_taxonomy.ron").write_text(
        '(categories: [\n'
        '  (id: "industry", label: "Industry", subcategories: [\n'
        '    (id: "industry.refineries", label: "Refineries"),\n'
        '  ]),\n'
        '])\n', encoding="utf-8")


def _role(tmp_path, row_id, row):
    catalog = tmp_path / "assets/configs/buildings"
    catalog.mkdir(parents=True, exist_ok=True)
    (catalog / f"{row_id}.json").write_text(json.dumps(row), encoding="utf-8")


def _project(tmp_path, name, study, *, design_id="design1", kind="Building"):
    folder = tmp_path / "assets/staging/artist_studio" / kind / name
    folder.mkdir(parents=True)
    path = folder / "project.json"
    studio_projects.save_project(path, kind, name, study, design_id=design_id)
    return path


# ------------------------------------------------------------------ role display / refusal

def test_placement_reports_category_subcategory_and_refuses_missing_or_dev(tmp_path, monkeypatch):
    _repo(tmp_path, monkeypatch)
    _taxonomy(tmp_path)
    _role(tmp_path, "refinery", {"asset_name": "Refinery",
                                 "library_subcategory": "industry.refineries"})
    _role(tmp_path, "dev_thing", {"asset_name": "Dev", "library_visibility": "dev",
                                  "library_subcategory": "industry.refineries"})
    _role(tmp_path, "no_place", {"asset_name": "No place"})

    placed = placement_for("refinery")
    assert placed["ok"] is True
    assert placed["path"] == "Industry → Refineries"
    assert placed["category"] == "Industry" and placed["subcategory"] == "Refineries"

    missing = placement_for("missing")
    assert missing["ok"] is False and "Unknown building catalog row" in missing["reason"]

    dev = placement_for("dev_thing")
    assert dev["ok"] is False and "dev-only" in dev["reason"]

    unplaced = placement_for("no_place")
    assert unplaced["ok"] is False and "menu placement" in unplaced["reason"]

    unlinked = placement_for("")
    assert unlinked["ok"] is False and "Unlinked" in unlinked["reason"]


# ------------------------------------------------------------------ search + status

def test_search_filters_and_status_derivation(tmp_path, monkeypatch):
    _repo(tmp_path, monkeypatch)
    _taxonomy(tmp_path)
    _role(tmp_path, "refinery", {"asset_name": "Refinery",
                                 "library_subcategory": "industry.refineries"})
    block = Study(shape="Block", width=4, depth=4, floors=1)
    linked = Study(shape="Block", width=4, depth=4, floors=1, catalog_id="refinery")

    p_draft = _project(tmp_path, "draft_house", block, design_id="d1")
    p_exported = _project(tmp_path, "exported_refinery", linked, design_id="d2")
    (p_exported.parent / "exports" / "study_1").mkdir(parents=True)
    p_published = _project(tmp_path, "published_refinery", linked, design_id="d3")
    (p_published.parent / "exports" / "study_1").mkdir(parents=True)

    pkg = tmp_path / "assets/buildings/studio" / "refinery.pk1"
    (pkg / "rev_1").mkdir(parents=True)
    (pkg / "revisions.json").write_text(json.dumps({"revisions": [
        {"revision": 1, "profile": "p1", "status": "published"}]}), encoding="utf-8")
    (pkg / "library.json").write_text(json.dumps({
        "design_id": "d3", "base_catalog_id": "refinery",
        "style_pack": "style_industrial_west"}), encoding="utf-8")

    records = design_records()
    by_name = {r["name"]: r for r in records}
    assert by_name["draft_house"]["status"] == "draft"
    assert by_name["exported_refinery"]["status"] == "exported"
    assert by_name["published_refinery"]["status"] == "published"
    assert by_name["published_refinery"]["placement"] == "Industry → Refineries"
    assert by_name["published_refinery"]["style_pack"] == "style_industrial_west"
    assert by_name["published_refinery"]["packages"][0]["package_id"] == "refinery.pk1"

    # A published design whose open draft changed is "out of date".
    records = design_records(dirty={p_published})
    assert {r["name"]: r["status"] for r in records}["published_refinery"] == "out of date"

    # Search filters over role, category label, style pack and status.
    assert {r["name"] for r in filter_designs(records, "refinery")} == {
        "exported_refinery", "published_refinery"}
    assert {r["name"] for r in filter_designs(records, "Refineries")} == {
        "exported_refinery", "published_refinery"}
    assert {r["name"] for r in filter_designs(records, "style_industrial_west")} == {
        "published_refinery"}
    assert {r["name"] for r in filter_designs(records, "out of date")} == {
        "published_refinery"}
    assert filter_designs(records, "draft house") == [r for r in records if r["name"] == "draft_house"]


# ------------------------------------------------------------------ project → design link + fork lineage

def test_save_project_keeps_design_id_and_fork_records_lineage(tmp_path, monkeypatch):
    _repo(tmp_path, monkeypatch)
    path = tmp_path / "p" / "project.json"
    path.parent.mkdir(parents=True)
    studio_projects.save_project(path, "Building", "A", Study(), design_id="abc123")
    assert project_design_id(path) == "abc123"
    # A re-save without an explicit id keeps the project → published-variant link.
    studio_projects.save_project(path, "Building", "A", Study())
    assert project_design_id(path) == "abc123"
    # CAT-4's Study.fork records the lineage a copy came from.
    assert Study().fork(from_id="abc123").forked_from == "abc123"
    assert Study().forked_from == ""


# ------------------------------------------------------------------ Publish button wiring

def test_publish_wiring_calls_cat4_publish(tmp_path, monkeypatch):
    from art_pipeline_suite import design_lab

    export = tmp_path / "exports" / "study_1"
    export.mkdir(parents=True)
    monkeypatch.setattr(design_lab, "stage", lambda *a, **k: export)
    monkeypatch.setattr(design_lab, "project_design_id", lambda p: "design-abc")
    monkeypatch.setattr(design_lab, "placement_for",
                        lambda cid: dict(category="Industry", subcategory="Refineries",
                                         path="Industry → Refineries", ok=True, reason=""))
    calls = []
    monkeypatch.setattr(studio_promote, "publish",
                        lambda *a, **k: calls.append((a, k)) or dict(
                            package="refinery.pk1", revision=2, profile="p2", profile_sha256="x"))

    project = tmp_path / "project.json"
    project.write_text("{}", encoding="utf-8")

    class _Var:
        def get(self):
            return "512"

    class Stub:
        kind = "Building"
        draft = Study(shape="Block", width=4, depth=4, floors=1, catalog_id="refinery",
                      forked_from="design-origin")
        size = _Var()
        paths = {"Building": project}
        names = {"Building": "Refinery copy"}
        exports = {}

        def flush(self):
            return True

    result = design_lab.DesignLab.publish_design(Stub(), mode="variant", variant="pk1", replace="")
    assert result["revision"] == 2
    assert len(calls) == 1
    args, kwargs = calls[0]
    assert args[0] == export and args[1] == "refinery"
    assert kwargs["mode"] == "variant" and kwargs["variant"] == "pk1"
    assert kwargs["replace"] == ""
    assert kwargs["design_id"] == "design-abc"
    assert kwargs["forked_from"] == "design-origin"
    assert kwargs["display_name"] == "Refinery copy"


def test_publish_refuses_a_dev_only_or_unplaced_role(tmp_path, monkeypatch):
    from art_pipeline_suite import design_lab

    monkeypatch.setattr(design_lab, "placement_for",
                        lambda cid: dict(category="", subcategory="", path="", ok=False,
                                         reason="x is a dev-only role and is not shown in the player library."))

    class Stub:
        kind = "Building"
        draft = Study(shape="Block", width=4, depth=4, floors=1, catalog_id="x")

        def flush(self):
            return True

    with pytest.raises(ValueError, match="dev-only"):
        design_lab.DesignLab.publish_design(Stub(), mode="revision")
