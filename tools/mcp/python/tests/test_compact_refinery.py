"""Check the editable operating draft independently of the scale fixture."""
import json

from rust_engine_mcp import plant_plans, study_equipment as kit, study_plan, studio_projects
from rust_engine_mcp.design_study import load_study


def test_compact_refinery(tmp_path):
    path = studio_projects.projects_root() / "Building/Fuel-refinery-compact-2261d6a5/project.json"
    study = load_study(path)
    scale = plant_plans.study("industrial_fuel_refinery")
    assert (scale.width, scale.depth) == (250, 160)
    assert (study.width, study.depth) == (112, 76)
    assert sorted(p for _, _, p, _ in study.equipment) == sorted(p for _, _, p, _ in scale.equipment)
    assert not kit.review(study) and not kit.summary(study)["missing"]
    assert not study_plan.access_problems(study)
    status = study_plan.access_status(study)
    assert set(status["connected_doors"]) == {"gate", "office"}
    assert status["connected_pads"] == ["load"]
    assert not status["blocked_doors"]
    x, y = next((x, y) for x, y, p, _ in study.equipment if p == "flare_tall")
    flare = kit.library()[1]["flare_tall"]
    ring = kit.clearance_cells([(x+i, y+j) for i in range(2) for j in range(2)],
                               kit.clearance_bays(study, flare))
    assert ring == set(study.access.reserved_open)
    assert kit.placement_problem(study, 39, 45, "hydrocracker_block", 0) is None
    assert kit.placement_problem(study, x-2, y, "cdu_column", 0)
    study_plan.export_plan(study, tmp_path)
    layout = json.loads((tmp_path / "building_bays.json").read_text(encoding="utf-8"))
    rack, = layout["connectors"]
    assert rack["kind"] == "PipeRack" and len(rack["pins"]) == 2
    assert layout["expansion"]["rects"] == [[33, 43, 57, 59]]
    assert kit.placement_problem(study, 39, 45, "hydrocracker_block", 0) is None
