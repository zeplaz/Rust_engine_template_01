"""PK-8: house, flat and shop kit pieces, starters and soft hints."""
from __future__ import annotations

import pytest

from rust_engine_mcp import process_kits, study_equipment as eq
from rust_engine_mcp.design_study import HOME_STARTERS, Study, home_hints, home_starter
from rust_engine_mcp.study_materials import export_review

from test_study_equipment import lab, settle  # noqa: F401  (lab is a fixture)

WANTED = {"porch", "veranda", "dormer", "bay_window", "garage", "garden_shed", "fence_panel", "hedge",
          "garden_bed", "rain_tank", "balcony_stack", "stair_core", "roof_water_tank", "awning", "sign_band"}


def test_residential_family_has_every_home_piece():
    pieces = eq.library()[1]
    assert not {p for p in WANTED if "residential" not in pieces.get(p, {}).get("families", ())}


def test_the_four_starters_exist():
    assert list(HOME_STARTERS) == ["Terrace", "Detached house", "Flat", "Corner shop"]
    with pytest.raises(ValueError, match="No home starter"):
        home_starter("Castle")


@pytest.mark.parametrize("name", list(HOME_STARTERS))
def test_starter_is_deterministic_clean_and_exportable(name):
    plan = home_starter(name)
    assert plan == home_starter(name)
    assert len(plan.equipment) == len(HOME_STARTERS[name]["pieces"])
    assert eq.review(plan) == []
    assert home_hints(plan) == []
    assert export_review(plan)["enabled"]


def test_hints_advise_without_raising():
    study = Study(shape="Custom", width=4, depth=4, floors=1, doors=(),
                  edits=tuple((x, y, 1 if y == 0 else 0) for y in range(4) for x in range(4)))
    hints = home_hints(study)
    assert any("door" in h for h in hints) and any("back yard" in h for h in hints)


def test_balcony_stacks_repeat_on_every_storey():
    pieces = eq.library()[1]
    for storeys in range(2, 7):
        piece = pieces[f"balcony_stack_{storeys}"]
        slabs = [part["offset_m"][2] for part in piece["primitive"]["Group"] if part["shape"]["Box"]["h"] == 0.2]
        assert slabs == [3.0 * floor for floor in range(storeys)]
    assert process_kits.validate(process_kits.load_kits(), process_kits.catalog_ids()) == []
    assert process_kits.stale_mirrors() == []


def test_studio_starts_a_home_as_one_undo_step(lab, monkeypatch, tmp_path):
    from art_pipeline_suite import design_lab

    monkeypatch.setattr(lab, "ask_name", lambda *a, **k: "Home")
    monkeypatch.setattr(design_lab, "new_project", lambda *a: tmp_path / "recipe.json")
    lab.start_from.set("Flat")
    lab.new_design("Building")
    settle(lab)
    assert lab.draft.shape_name == "Flat"
    assert "Nothing to flag" in lab.home_label.cget("text")
    lab.travel(False)
    assert lab.draft == lab.defaults["Building"]
    assert not lab.errors
