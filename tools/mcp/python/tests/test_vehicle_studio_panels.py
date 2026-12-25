"""APS-S1 / APS-S2 — headless helpers behind the Vehicles lane Families + Workspace panels."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

pytest.importorskip("PIL")
pytest.importorskip("tkinter")

from art_pipeline_suite.vehicle_families_panel import (  # noqa: E402
    ENGINE_STATES,
    grammar_expected_spread,
    load_vehicle_family_spec,
    load_vehicle_grammar_summary,
    massing_qc_line,
    parse_vehicle_catalog,
    vehicle_dashboard_row,
    vehicle_family_rows,
    vehicle_job_status,
    vehicle_massing_qc,
)
from art_pipeline_suite.vehicle_workspace_panel import (  # noqa: E402
    VEHICLE_TAG_VOCAB,
    vehicle_game_read_notes,
    vehicle_generation_history,
    vehicle_promotion_checks,
    vehicle_sheet_tags,
    vehicle_tag_vocabulary_audit,
)


@pytest.fixture
def borrowed(tmp_path, monkeypatch):
    """A vehicle the game draws with the Ural's sheets. No shipped vehicle borrows art any more."""
    from art_pipeline_suite import vehicle_families_panel as panel
    from rust_engine_mcp.paths import repo_root
    spec = load_vehicle_family_spec()
    catalog = (repo_root() / spec["engine_catalog"]).read_text(encoding="utf-8")
    ural = "textures/vehicles/ural_01/tile_map_ural_01_empty_midday.png"
    row = f'(id: "loan_01", kind: "truck", columns: 3, rows: 3, tile_px: 512, facings: 8, sheets: [\n'
    row += "".join(f'(load: "{a}", lighting: "{b}", path: "{ural}"),\n' for a in ("empty", "full") for b in ("midday", "night"))
    at = catalog.rindex("  ],\n)")
    (tmp_path / "catalog.ron").write_text(catalog[:at] + "    " + row + "]),\n" + catalog[at:], encoding="utf-8")
    spec["engine_catalog"] = str(tmp_path / "catalog.ron")
    (tmp_path / "spec.json").write_text(json.dumps(spec), encoding="utf-8")
    monkeypatch.setattr(panel, "VEHICLE_SPEC_REL", tmp_path / "spec.json")
    return "loan_01"


def _rows() -> dict[str, dict]:
    return {r["family_id"]: r for r in vehicle_family_rows()}


# ---------------------------------------------------------------- S1 · Families rows + dashboard


def test_family_rows_merge_spec_catalog_and_disk():
    rows = _rows()
    assert rows["civ_truck_01"]["stage"] == "promoted"
    assert rows["civ_truck_01"]["states_authored"] == 4
    assert rows["ural_01"]["stage"] == "promoted_gaps"
    assert rows["ural_01"]["states_authored"] == 2
    assert rows["bus_01"]["stage"] == "promoted_gaps"
    assert rows["mbt_01"]["stage"] == "promoted_gaps" and rows["mbt_01"]["stand_in_of"] is None
    assert rows["mbt_01"]["states_authored"] == 2
    assert list(rows)[:3] == ["civ_truck_01", "ural_01", "bus_01"]  # spec order first


def test_parse_vehicle_catalog_prefixes_assets_and_skips_comments():
    text = """// header
    ( families: [
      ( id: "x_01", kind: "truck",
        // comment (load: "full", lighting: "night", path: "nope.png"),
        sheets: [ (load: "empty", lighting: "midday", path: "textures/vehicles/x_01/a.png") ] ),
    ])"""
    cat = parse_vehicle_catalog(text)
    assert cat == {"x_01": {"kind": "truck", "sheets": {("empty", "midday"): "assets/textures/vehicles/x_01/a.png"}}}


def test_a_borrowing_vehicle_is_a_stand_in(borrowed):
    row = _rows()[borrowed]
    assert row["stage"] == "stand_in" and row["stand_in_of"] == "ural_01"
    assert vehicle_dashboard_row()["stand_ins"] == 1


def test_dashboard_row_counts_and_line():
    row = vehicle_dashboard_row()
    assert row["own_art"] == 8
    assert row["stand_ins"] == 0
    assert row["states_total"] == 8 * len(ENGINE_STATES)
    assert row["states_authored"] == 4 + 2 + 1 + 5 * 2
    assert "8 families with own art" in row["line"]
    assert "0 stand-ins" in row["line"]


def test_job_status_legacy_when_no_job(tmp_path: Path):
    st = vehicle_job_status("ural_01", jobs_dir=tmp_path)
    assert st["state"] == "legacy"
    assert "sha256" in st["label"]


def test_job_status_picks_newest_matching_job(tmp_path: Path):
    (tmp_path / "vehicle_ural_01_run001.status.json").write_text(
        json.dumps({"job_id": "vehicle_ural_01_run001", "status": "done", "updated_at": 1.0}), encoding="utf-8"
    )
    (tmp_path / "vehicle_ural_01_run002.status.json").write_text(
        json.dumps({"job_id": "vehicle_ural_01_run002", "status": "failed", "error": "blender exit 1", "updated_at": 2.0}),
        encoding="utf-8",
    )
    (tmp_path / "dam_weir_run.status.json").write_text(
        json.dumps({"job_id": "dam_weir_run", "status": "running", "updated_at": 9.0}), encoding="utf-8"
    )
    st = vehicle_job_status("ural_01", jobs_dir=tmp_path)
    assert st["state"] == "failed"
    assert st["job_id"] == "vehicle_ural_01_run002"
    assert st["label"] == "Failed · vehicle_ural_01_run002 — blender exit 1"


# ---------------------------------------------------------------- S1 · massing QC


def _fam(fid: str) -> dict:
    return next(f for f in load_vehicle_family_spec()["families"] if f["family_id"] == fid)


@pytest.mark.parametrize("fid", ["civ_truck_01", "ural_01", "bus_01"])
def test_massing_qc_passes_with_grammar_proportions(fid: str):
    expected = grammar_expected_spread(load_vehicle_grammar_summary(fid))
    assert expected and expected > 1.0
    qc = vehicle_massing_qc(_fam(fid), expected_spread=expected)
    assert qc["status"] == "pass", qc["issues"]
    for sh in qc["sheets"]:
        assert sh["size_ok"] and sh["rgba"]
        assert sh["empty_used_cells"] == [] and sh["filled_unused_cells"] == []
        assert len(sh["bbox_px"]) == _fam(fid)["grid"]["facings"]
    assert "proportions match grammar" in massing_qc_line(qc)


def test_massing_qc_flags_proportion_mismatch():
    qc = vehicle_massing_qc(_fam("bus_01"), expected_spread=1.0)  # a cube would not look like a bus
    assert qc["status"] == "warn"
    assert "grammar length/width" in qc["issues"][0]


def test_massing_qc_fails_on_missing_sheet():
    fam = dict(_fam("ural_01"))
    fam["sheets"] = [{**fam["sheets"][0], "path": "assets/textures/vehicles/ural_01/does_not_exist.png"}]
    qc = vehicle_massing_qc(fam)
    assert qc["status"] == "fail"
    assert massing_qc_line(qc).startswith("3D grid check failed")


# ---------------------------------------------------------------- S2 · tags, history, promotion gate


def test_tag_vocabulary_audit_green():
    audit = vehicle_tag_vocabulary_audit()
    assert audit["green"], audit
    assert {"load_empty", "load_full", "light_night", "glow_strong", "engine_off"} <= set(audit["used"])


def test_e16_sheet_tags_read_off_catalog():
    civ = _fam("civ_truck_01")
    e16 = next(s for s in civ["sheets"] if s["variant"] == "empty_night_e16")
    labels = [label for label, _hint in vehicle_sheet_tags(e16)]
    assert labels == ["Empty", "Night", "Strong glow · off-catalog", "Authored", "Studio only"]
    assert all(hint for _label, hint in vehicle_sheet_tags(e16))
    assert all("_" not in label for label, _h in VEHICLE_TAG_VOCAB.values())


def test_generation_history_ural_lineage():
    lines = vehicle_generation_history("ural_01")
    assert lines[0].startswith("Grammar seed 11003") and "7.2 m × 2.5 m × 2.9 m" in lines[0]
    assert any("identity pinned by sha256" in ln for ln in lines)
    assert sum(ln.startswith("Sheet ") for ln in lines) == 2
    assert sum(ln.startswith("Engine reuses") for ln in lines) == 2
    assert any(ln.startswith("Open gap: ural_01") for ln in lines)


def test_generation_history_stand_in_has_no_provenance(borrowed):
    lines = vehicle_generation_history(borrowed)
    assert lines[-1].startswith("Not in the family spec")


def test_promotion_valid_family_civ_truck():
    promo = vehicle_promotion_checks("civ_truck_01")
    assert promo["verdict"] == "Promoted"
    assert all(c["status"] == "pass" for c in promo["checks"]), promo["checks"]
    assert any(n.startswith("Promote down") for n in vehicle_game_read_notes(promo))


def test_promotion_gaps_ural_warns_load_and_night():
    promo = vehicle_promotion_checks("ural_01")
    by_id = {c["id"]: c["status"] for c in promo["checks"]}
    assert promo["verdict"] == "Promoted with gaps"
    assert by_id["load_visible"] == "warn" and by_id["night_read"] == "warn"
    assert by_id["off_catalog_excluded"] == "pass"
    notes = vehicle_game_read_notes(promo)
    assert any("cargo load" in n for n in notes)


def test_promotion_rejected_family_stand_in_is_blocked(borrowed):
    promo = vehicle_promotion_checks(borrowed)
    by_id = {c["id"]: c["status"] for c in promo["checks"]}
    assert promo["verdict"] == "Blocked"
    assert by_id["in_spec"] == "fail" and by_id["own_art"] == "fail"
    assert by_id["engine_bound"] == "pass"
    assert any("borrowed art" in n for n in vehicle_game_read_notes(promo))


# ---------------------------------------------------------------- Tk smoke (thin panel renders helpers)


@pytest.mark.aps_gui
def test_workspace_panel_renders_promotion_gate(borrowed, gui_panel_host):
    from art_pipeline_suite.state import SuiteState
    from art_pipeline_suite.vehicle_families_panel import VehicleFamiliesPanel
    from art_pipeline_suite.vehicle_workspace_panel import VehicleWorkspacePanel

    state = SuiteState()
    fams = VehicleFamiliesPanel(gui_panel_host, state=state)
    assert borrowed in fams._tree.get_children()
    assert "stand-ins" in fams._dashboard.get()

    state.selected_vehicle_family_id = borrowed
    ws = VehicleWorkspacePanel(gui_panel_host, state=state)
    assert ws.last_promotion["verdict"] == "Blocked"
    assert "Blocked" in ws._title.get()
    assert ws._checks.set("own_art", "result") == "Fail"

    state.selected_vehicle_family_id = "civ_truck_01"
    ws.refresh()
    assert ws.last_promotion["verdict"] == "Promoted"
    assert ws._tags.get().startswith("Tags: Empty")
    ws.destroy()
    fams.destroy()
