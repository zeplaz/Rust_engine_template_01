import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))

from art_pipeline_suite.plan_canvas import PlanCanvas
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.study_plan import export_outlets, outlet_note, plume_puffs


def test_outlet_anchor_uses_ground_pivot_and_metric_y_up() -> None:
    study = Study(width=8, depth=8, floors=2,
                  edits=((2, 3, 4),), features=((2, 3, "Smokestack"),))
    outlets = export_outlets(study)
    assert outlets == [{
        "outlet_id": "stack_smoke_02_03",
        "kind": "stack_smoke",
        "local_m": [10, 12, 14],
        "particles_per_s": 8.0,
        "color_srgba": [0.34, 0.35, 0.37, 1.0],
    }]


def test_outlet_ids_are_stable_and_skip_unsupported_or_stale_features() -> None:
    study = Study(width=8, depth=8, floors=3,
                  edits=((1, 1, 3), (5, 2, 2)),
                  features=((5, 2, "AC"), (1, 1, "Vent"), (7, 7, "Smokestack"),
                            (2, 2, "Tank")))
    outlets = export_outlets(study)
    assert [row["outlet_id"] for row in outlets] == ["pipe_steam_01_01", "vent_heat_05_02"]
    assert [row["local_m"] for row in outlets] == [[6, 9, 6], [22, 6, 10]]


def test_tank_and_transformer_export_storey_height_anchors() -> None:
    study = Study(width=8, depth=8, floors=4,
                  edits=((3, 4, 4), (6, 1, 2)),
                  features=((3, 4, "Tank"), (6, 1, "Transformer")))
    outlets = export_outlets(study)
    assert outlets == [
        {"outlet_id": "pipe_steam_03_04", "kind": "pipe_steam",
         "local_m": [14, 12, 18], "particles_per_s": 4.0,
         "color_srgba": [0.86, 0.9, 0.94, 1.0]},
        {"outlet_id": "vent_heat_06_01", "kind": "vent_heat",
         "local_m": [26, 6, 6], "particles_per_s": 3.0,
         "color_srgba": [0.82, 0.68, 0.42, 1.0]},
    ]


def test_lighting_plume_follows_the_chosen_load() -> None:
    study = Study(width=8, depth=8, floors=2,
                  edits=((2, 3, 2),), features=((2, 3, "Smokestack"),))
    full, low = plume_puffs(study, 1.0), plume_puffs(study, 0.25)
    assert len(full) > len(low) > 0
    assert full[-1][2] > low[-1][2]
    assert full[-1][1] < low[-1][1] < 3.5, "the plume rises from the bay centre"
    assert plume_puffs(study, 0.0) == []
    assert outlet_note(study) == ""
    assert "empty" in outlet_note(Study(width=8, depth=8, floors=1))


def test_lighting_step_draws_the_plume_on_the_plan() -> None:
    tkinter = pytest.importorskip("tkinter")
    try:
        root = tkinter.Tk()
    except tkinter.TclError:
        pytest.skip("no display")
    try:
        study = Study(width=8, depth=8, floors=2,
                      edits=((2, 3, 2),), features=((2, 3, "Smokestack"),))
        canvas = PlanCanvas(root, lambda *a: None)
        canvas.lighting_mode, canvas.plume_load = True, 1.0
        canvas.update_plan(study, "")
        assert len(canvas.find_withtag("plume")) == len(plume_puffs(study, 1.0))
        canvas.plume_load = 0.0
        canvas.draw()
        assert not canvas.find_withtag("plume")
    finally:
        root.destroy()
