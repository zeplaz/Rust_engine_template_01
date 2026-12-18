"""Facade selection, overrides, door protection and sidecar persistence."""
import pytest

from rust_engine_mcp.design_study import Study
from rust_engine_mcp.study_wall_finish import (
    Finish, WINDOWS, decode, encode, faces, sample, targets,
)


def test_elevation_excludes_parallel_courtyard_and_opposite_faces():
    base = (1,2,0,0)
    upstairs = (1,3,1,0)
    walls = {base, upstairs, (3,2,0,0), (1,2,0,2)}
    assert targets(walls,base,"Elevation") == {base,upstairs}
    assert targets(walls,base,"Building") == walls
    for scope in ("Brush", "Section"):
        assert targets(walls,base,scope) == {base}
    with pytest.raises(ValueError):
        targets(walls,(0,0,0,0),"Building")


def test_sidecar_retains_anchored_signs_and_orphans():
    study = Study()
    walls = faces(study)
    missing = (999,1,1,3)
    overrides = {next(iter(walls)): Finish(study.surface,"Gabled","LOADING",(0,127)),
                 missing: Finish(study.surface,"Blank")}
    restored = decode(encode(overrides))
    assert restored == overrides
    assert restored.keys()-walls.keys() == {missing}
    with pytest.raises(ValueError):
        Finish(study.surface,pixels=(128,))
    with pytest.raises(ValueError):
        Finish(study.surface,sign="x"*17)


def test_all_window_patterns_are_distinct_and_preserve_the_door():
    study = Study()
    finishes = [Finish(study.surface, window) for window in WINDOWS]
    assert len({sample(study,f,False).tobytes() for f in finishes}) == len(WINDOWS)
    assert len({sample(study,f,True).tobytes() for f in finishes}) == 1
    stamped = Finish(study.surface,sign="A1",pixels=(55,))
    assert sample(study,stamped,True).tobytes() != sample(study,finishes[0],True).tobytes()
    assert sample(study,stamped,True,"AO").tobytes() == sample(study,finishes[0],True,"AO").tobytes()


def test_local_finish_project_round_trip_and_draft_render(tmp_path):
    from dataclasses import replace
    from rust_engine_mcp.design_study import building_scene, read_project
    from rust_engine_mcp.studio_projects import save_project
    from rust_engine_mcp.surface_rules import generate_maps

    base = Study()
    wall = max((k for k, door in faces(base).items() if k[3] in (0,1) and not door),
               key=lambda k:(k[0]+k[1], k[2]))
    finish = Finish(replace(base.surface,material="Bare alloy"),"Blank","A", (0,1))
    draft = replace(base,wall_finishes=((*wall,finish),))
    path = tmp_path/"project.json"
    save_project(path,"Building","Local finishes",draft)
    assert read_project(path) == (draft,"Building")
    maps = generate_maps(draft.surface,256)
    assert building_scene(draft,maps)[0].tobytes() != building_scene(base,maps)[0].tobytes()
    with pytest.raises(ValueError,match="duplicate"):
        replace(draft,wall_finishes=draft.wall_finishes*2)


def test_unsupported_wall_promotion_preserves_catalog(tmp_path,monkeypatch):
    from rust_engine_mcp import studio_promote
    from rust_engine_mcp.studio_projects import save_project
    monkeypatch.setattr(studio_promote,"repo_root",lambda:tmp_path)
    catalog = tmp_path/"assets/configs/buildings/mill.json"
    catalog.parent.mkdir(parents=True)
    catalog.write_text("{}",encoding="utf8")
    source = tmp_path/"study_1"
    source.mkdir()
    draft = Study(wall_finishes=((0,0,0,1,Finish(Study().surface,"Blank")),))
    save_project(source/"recipe.json","Building","Test",draft)
    with pytest.raises(ValueError,match="Local wall finishes"):
        studio_promote.install(source,"mill")
    assert catalog.read_text(encoding="utf8") == "{}"
