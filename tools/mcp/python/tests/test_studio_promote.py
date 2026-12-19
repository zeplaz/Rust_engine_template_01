"""LIB-3: promoting a Studio variant writes the rule-3 library record and a thumbnail capture."""
import json

import pytest
from PIL import Image

from rust_engine_mcp import studio_promote
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.study_plan import export_plan


def _setup(tmp_path, monkeypatch, *, catalog_id="new_building", row=None, albedo_size=(512, 512)):
    """A minimal Studio export directory plus an optional catalog role, rooted at ``tmp_path``."""
    monkeypatch.setattr(studio_promote, "repo_root", lambda: tmp_path)
    catalog = tmp_path / "assets/configs/buildings"
    catalog.mkdir(parents=True, exist_ok=True)
    if row is not None:
        (catalog / f"{catalog_id}.json").write_text(
            json.dumps(row) if isinstance(row, dict) else row, encoding="utf-8")
    source = tmp_path / "exports" / "study_1"
    source.mkdir(parents=True)
    export_plan(Study(shape="Block", width=4, depth=4, floors=1), source)
    Image.new("RGB", albedo_size, (120, 60, 30)).save(source / "albedo.png")
    return source


def test_variant_record_written_with_rule3_fields(tmp_path, monkeypatch):
    source = _setup(tmp_path, monkeypatch,
                    row={"asset_name": "Refinery", "library_subcategory": "industry.refineries"})
    result = studio_promote.install_report(source, "new_building", variant="cracking",
                                           display_name="Cracking refinery")
    package = result["package"]
    assert package == tmp_path / "assets/buildings/studio/new_building.cracking"
    library = json.loads((package / "library.json").read_text(encoding="utf-8"))
    assert library["variant_id"] == "new_building.cracking"
    assert library["base_catalog_id"] == "new_building"
    assert library["display_name"] == "Cracking refinery"
    assert library["category"] == "industry"
    assert library["subcategory"] == "refineries"
    assert library["footprint"] == {"w": 1, "d": 1, "cells": [1]}
    assert isinstance(library["height_m"], (int, float)) and library["height_m"] > 0
    assert library["thumbnail"] == "thumbnail.png"
    assert library["style_pack"] == ""
    assert library["units"] == []
    # The Studio result surfaces the same placement for display (LIB-0 rule 5).
    assert result["category"] == "industry" and result["subcategory"] == "refineries"


def test_thumbnail_capture_present(tmp_path, monkeypatch):
    source = _setup(tmp_path, monkeypatch, row={"library_subcategory": "residential.houses"})
    result = studio_promote.install_report(source, "new_building", variant="terrace")
    thumbnail = result["package"] / "thumbnail.png"
    assert thumbnail.is_file()
    with Image.open(thumbnail) as image:
        assert image.format == "PNG" and image.size == (256, 256)
    library = json.loads((result["package"] / "library.json").read_text(encoding="utf-8"))
    assert library["thumbnail"] == thumbnail.name


def test_install_accepts_variant_name(tmp_path, monkeypatch):
    source = _setup(tmp_path, monkeypatch, row={"library_subcategory": "residential.houses"})
    destination, change = studio_promote.install(source, "new_building", variant="terrace")
    assert destination == tmp_path / "assets/buildings/studio/new_building.terrace"
    assert change is None  # a variant install never rewrites the catalog row
    assert (destination / "library.json").is_file()
    assert (destination / "thumbnail.png").is_file()


def test_bad_role_refused(tmp_path, monkeypatch):
    source = _setup(tmp_path, monkeypatch, row=None)  # no catalog role written
    with pytest.raises(ValueError, match="Unknown building catalog row"):
        studio_promote.install_report(source, "missing", variant="x")
    with pytest.raises(ValueError, match="Unknown building catalog row"):
        studio_promote.variant_menu_placement("missing")


def test_variant_menu_placement_splits_and_reports_undeclared(tmp_path, monkeypatch):
    monkeypatch.setattr(studio_promote, "repo_root", lambda: tmp_path)
    catalog = tmp_path / "assets/configs/buildings"
    catalog.mkdir(parents=True)
    (catalog / "refinery.json").write_text('{"library_subcategory": "industry.refineries"}',
                                           encoding="utf-8")
    (catalog / "plain.json").write_text('{"asset_name": "Plain"}', encoding="utf-8")
    assert studio_promote.variant_menu_placement("refinery") == {
        "category": "industry", "subcategory": "refineries"}
    assert studio_promote.variant_menu_placement("plain") == {"category": None, "subcategory": None}
