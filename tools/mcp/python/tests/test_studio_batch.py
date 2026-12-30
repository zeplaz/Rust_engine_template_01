"""BLD-HEADLESS: one command drafts, checks and reports a list of buildings."""
from __future__ import annotations

import hashlib
import json

import pytest

from rust_engine_mcp import studio_batch, studio_promote
from rust_engine_mcp.study_operations import installed_profile

GOOD = "concrete_cement_kiln"
NO_KIT = "grid_substation"


@pytest.fixture(autouse=True)
def fake_available_game_checker(monkeypatch):
    # Unit tests exercise fail-closed routing independent of a locally built executable.
    # Real checker validation is a separate batch integration run.
    monkeypatch.setattr(studio_promote, "studio_package_check", lambda _folder: {"ok": True, "verdicts": []})


def _files(folder):
    return {p.relative_to(folder).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in sorted(folder.rglob("*")) if p.is_file()}


def test_historical_refinery_successor_preserves_reference_and_numbers(tmp_path):
    original = studio_batch.repo_root() / "assets/buildings/studio" / studio_batch.HISTORIC_REFINERY
    before = _files(original)
    catalog = "industrial_fuel_refinery"
    variant = studio_batch.HISTORIC_VARIANT
    row = studio_batch.draft([catalog], 1, tmp_path, variant)["rows"][0]
    assert row["ok"] and row["pieces"].count("hydrocracker") == 2
    assert len(row["pieces"]) == 10
    assert row["reference_delta"] == {"equipment_power": 0.0, "equipment_workers": 0}
    first = _files(tmp_path)
    assert studio_batch.draft([catalog], 1, tmp_path, variant)["rows"][0]["ok"]
    assert _files(tmp_path) == first
    with pytest.raises(ValueError, match="separate variant"):
        studio_batch.promote(tmp_path, "pk7_twin_hc", "reviewer")
    assert _files(original) == before


def test_good_building_is_drafted_with_both_checks_and_numbers(tmp_path):
    row = studio_batch.draft([GOOD], 1, tmp_path, "t1")["rows"][0]
    assert row["ok"] and row["studio_check"] == "passed" and row["pieces"]
    layout = json.loads((tmp_path/f"study_{GOOD}/building_bays.json").read_text(encoding="utf-8"))
    rows = [(r["x"], r["y"], r["piece_id"]) for r in layout["equipment"]]
    expected = installed_profile(GOOD, rows)
    numbers = studio_promote.equipment_numbers(layout, GOOD)
    assert numbers == {key: expected[key] for key in numbers}
    assert set(numbers) == {"equipment_power", "equipment_workers", "installed_capacity_per_tick"}
    assert (tmp_path/studio_batch.SHEET).is_file()


def test_equipment_stays_behind_the_street_row(tmp_path):
    studio_batch.draft([GOOD], 1, tmp_path, "t1")
    layout = json.loads((tmp_path/f"study_{GOOD}/building_bays.json").read_text(encoding="utf-8"))
    street = max(cell["y"] for cell in layout["cells"])
    assert all(row["y"] <= street for row in layout["equipment"])


def test_building_without_a_kit_is_skipped_with_a_reason(tmp_path):
    row = studio_batch.draft([NO_KIT], 1, tmp_path, "t1")["rows"][0]
    assert not row["ok"] and "kit" in row["failure"]
    assert not (tmp_path/f"study_{NO_KIT}").exists()


def test_game_check_refusal_skips_the_building_whole(tmp_path, monkeypatch):
    def refuse(_folder):
        raise ValueError("The game's package check refused this design: test")
    monkeypatch.setattr(studio_promote, "_require_game_check", refuse)
    row = studio_batch.draft([GOOD], 1, tmp_path, "t1")["rows"][0]
    assert not row["ok"] and "refused" in row["failure"]
    assert not (tmp_path/f"study_{GOOD}").exists()


def test_one_failure_in_a_list_leaves_the_others_written(tmp_path):
    ids = [GOOD, "industrial_steel_mill", NO_KIT, "industrial_oil_well", "gas_turbine_cc"]
    rows = studio_batch.draft(ids, 1, tmp_path, "t1")["rows"]
    assert [r["ok"] for r in rows] == [True, True, False, True, True]
    assert sum((tmp_path/f"study_{i}").is_dir() for i in ids) == 4


def test_rerun_with_the_same_inputs_changes_no_file(tmp_path):
    studio_batch.draft([GOOD, NO_KIT], 1, tmp_path, "t1")
    first = _files(tmp_path)
    studio_batch.draft([GOOD, NO_KIT], 1, tmp_path, "t1")
    assert _files(tmp_path) == first


def test_promote_needs_a_named_sign_off_and_publishes_only_passed_rows(tmp_path, monkeypatch):
    studio_batch.draft([GOOD, NO_KIT], 1, tmp_path, "t1")
    with pytest.raises(ValueError, match="sign-off"):
        studio_batch.promote(tmp_path, "t1", "  ")
    calls = []

    def publish(export, catalog_id, **more):
        calls.append((export.name, catalog_id, more["variant"], more["author"]))
        return dict(package=f"{catalog_id}.t1", revision=1, profile="p1", check={"ok": True})
    monkeypatch.setattr(studio_promote, "publish", publish)
    results = studio_batch.promote(tmp_path, "t1", "reviewer")
    assert calls == [(f"study_{GOOD}", GOOD, "t1", "reviewer")]
    assert results[0]["ok"] and results[0]["package"] == f"{GOOD}.t1"


def test_studio_check_refusal_skips_the_building_whole(tmp_path, monkeypatch):
    def refuse(*_args, **_kwargs):
        raise ValueError("Studio check refused street access")
    monkeypatch.setattr(studio_promote, "_prepare_export", refuse)
    row = studio_batch.draft([GOOD], 1, tmp_path, "t1")["rows"][0]
    assert not row["ok"] and "Studio check refused" in row["failure"]
    assert not (tmp_path/f"study_{GOOD}").exists()


def test_checker_unavailable_is_not_a_pass(tmp_path, monkeypatch):
    monkeypatch.setattr(studio_promote, "studio_package_check", lambda _folder: None)
    row = studio_batch.draft([GOOD], 1, tmp_path, "t1")["rows"][0]
    assert not row["ok"] and "checker unavailable" in row["failure"]
    assert not (tmp_path/f"study_{GOOD}").exists()


def test_promotion_rechecks_and_refuses_unavailable_checker(tmp_path, monkeypatch):
    studio_batch.draft([GOOD], 1, tmp_path, "t1")
    monkeypatch.setattr(studio_promote, "studio_package_check", lambda _folder: None)
    monkeypatch.setattr(studio_promote, "publish", lambda *_a, **_k: pytest.fail("must not publish"))
    row = studio_batch.promote(tmp_path, "t1", "reviewer")[0]
    assert not row["ok"] and "checker unavailable" in row["failure"]


def test_unchecked_legacy_report_cannot_publish(tmp_path, monkeypatch):
    studio_batch.draft([GOOD], 1, tmp_path, "t1")
    path=tmp_path/studio_batch.REPORT
    report=json.loads(path.read_text(encoding="utf-8")); report["rows"][0]["game_check"]="not run"
    path.write_text(json.dumps(report),encoding="utf-8")
    monkeypatch.setattr(studio_promote, "publish", lambda *_a, **_k: pytest.fail("must not publish"))
    assert not studio_batch.promote(tmp_path,"t1","reviewer")[0]["ok"]


def test_bad_catalog_id_cannot_clean_up_an_outside_folder(tmp_path):
    outside=tmp_path/"keep"; outside.mkdir(); (outside/"marker").write_text("preserve")
    row=studio_batch.draft(["../keep"], 1, tmp_path/"batch", "t1")["rows"][0]
    assert not row["ok"] and "Invalid building catalog ID" in row["failure"]
    assert (outside/"marker").read_text()=="preserve"


def test_tank_farm_refinery_has_a_tank_for_each_product():
    base, _ = studio_batch.historical_refinery_design()
    farm, _ = studio_batch.tank_farm_refinery_design()
    assert farm.equipment[:len(base.equipment)] == base.equipment, "the process yard is unchanged"
    pieces = [piece for _, _, piece, _ in farm.equipment]
    assert pieces.count("product_tank_pen") == 4 and pieces.count("crude_tank_floating") == 1
    assert not studio_batch.study_equipment.review(farm)
