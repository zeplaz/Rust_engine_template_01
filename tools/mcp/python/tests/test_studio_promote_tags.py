"""APS-TAG-SIM: promotion writes Studio use tag shares into the catalog row `studio_tags`."""
import json
from pathlib import Path

from PIL import Image

from rust_engine_mcp import studio_promote
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.study_plan import export_plan, tag_review


def test_promoted_tag_numbers_match_engine():
    path = Path(__file__).parent / "fixtures" / "studio_tag_numbers.json"
    cases = json.loads(path.read_text(encoding="utf-8"))
    assert cases
    for case in cases:
        layout = {"usage_tags": {
            label: {"share": case["tags"].get(key, 0)}
            for label, key in (("Utility room", "utility"), ("Workshop", "workshop"), ("Storage", "storage"))
        }}
        tags = studio_promote.catalog_tag_shares(layout)
        assert tags == case["tags"]
        assert case["base"] * (1 + tags.get("utility", 0)) == case["power"]
        workers = 4 + int(8 * tags.get("workshop", 0) + 0.5) if case["productive"] else 0
        assert workers == case["workers"]
        assert 200 * (1 + 2 * tags.get("storage", 0)) == case["buffer"]


def _setup(tmp_path, monkeypatch, study, row_text="{}", catalog_id="new_building"):
    monkeypatch.setattr(studio_promote, "repo_root", lambda: tmp_path)
    catalog = tmp_path/"assets/configs/buildings"
    catalog.mkdir(parents=True, exist_ok=True)
    row = catalog/f"{catalog_id}.json"
    row.write_bytes(row_text.encode("utf-8"))
    source = tmp_path/"exports/study_7"
    source.mkdir(parents=True)
    export_plan(study, source)
    Image.new("RGB", (16, 16)).save(source/"albedo.png")
    return source, row


def _tagged_study():
    study = Study(shape="Open U", width=6, depth=5, wing=1, floors=1)
    built = sorted(study.heights())
    zones = ((*built[0], "Workshop"), (*built[1], "Workshop"), (*built[2], "Storage"), (*built[3], "Reinforced"))
    return Study(shape="Open U", width=6, depth=5, wing=1, floors=1, zones=zones)


def test_shares_computed_from_floor_area(tmp_path):
    study = _tagged_study()
    export_plan(study, tmp_path)
    layout = json.loads((tmp_path/"building_bays.json").read_text(encoding="utf-8"))
    review = tag_review(study)
    shares = studio_promote.catalog_tag_shares(layout)
    assert set(shares) == {"workshop", "storage", "reinforced"}
    for tag, key in (("Workshop", "workshop"), ("Storage", "storage"), ("Reinforced", "reinforced")):
        assert shares[key] == review[tag]["share"] and 0 < shares[key] <= 1


def test_promote_writes_tags_and_preserves_other_keys(tmp_path, monkeypatch):
    text = '{\r\n    "asset_name": "Mill",\r\n    "power_consumption": 40.0,\r\n    "workers_required": 3\r\n}\r\n'
    source, row = _setup(tmp_path, monkeypatch, _tagged_study(), text)
    destination, change = studio_promote.install(source, "new_building")
    assert destination.is_dir() and change["before"] is None
    raw = row.read_bytes().decode("utf-8")
    data = json.loads(raw)
    assert list(data) == ["asset_name", "power_consumption", "workers_required", "studio_tags"]
    assert data["power_consumption"] == 40.0 and data["studio_tags"] == change["after"]
    assert set(data["studio_tags"]) == {"workshop", "storage", "reinforced"}
    assert raw.endswith("}\r\n") and '\r\n    "asset_name"' in raw and "\n\n" not in raw.replace("\r\n", "\n")


def test_zero_tags_omit_block_and_remove_stale_one(tmp_path, monkeypatch):
    text = '{\n  "asset_name": "Mill",\n  "studio_tags": {"utility": 0.5},\n  "segment": "Industry"\n}\n'
    source, row = _setup(tmp_path, monkeypatch, Study(shape="Open U", width=6, depth=5, wing=1, floors=1), text)
    _, change = studio_promote.install(source, "new_building")
    assert change == {"before": {"utility": 0.5}, "after": None}
    assert row.read_text(encoding="utf-8") == '{\n  "asset_name": "Mill",\n  "segment": "Industry"\n}\n'


def test_untagged_promote_leaves_row_untouched(tmp_path, monkeypatch):
    text = '{"asset_name":   "Mill"}'
    source, row = _setup(tmp_path, monkeypatch, Study(shape="Open U", width=6, depth=5, wing=1, floors=1), text)
    _, change = studio_promote.install(source, "new_building")
    assert change is None and row.read_bytes() == text.encode("utf-8")


def test_rerun_is_idempotent(tmp_path, monkeypatch):
    source, row = _setup(tmp_path, monkeypatch, _tagged_study(), '{\n\t"asset_name": "Mill"\n}\n')
    studio_promote.install(source, "new_building")
    first = row.read_bytes()
    assert b'\n\t"studio_tags": {\n\t\t"workshop"' in first
    shutil_target = tmp_path/"assets/buildings/studio/new_building"
    import shutil
    shutil.rmtree(shutil_target)
    stamp = row.stat().st_mtime_ns
    _, change = studio_promote.install(source, "new_building")
    assert change is None and row.read_bytes() == first and row.stat().st_mtime_ns == stamp


def test_catalog_untouched_when_package_copy_fails(tmp_path, monkeypatch):
    source, row = _setup(tmp_path, monkeypatch, _tagged_study())
    (tmp_path/"assets/buildings/studio/new_building").mkdir(parents=True)
    try:
        studio_promote.promote(source, "new_building")
    except FileExistsError:
        pass
    else:
        raise AssertionError("expected FileExistsError")
    assert row.read_text(encoding="utf-8") == "{}"
