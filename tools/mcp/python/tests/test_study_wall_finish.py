"""Facade selection, overrides, door protection and sidecar persistence."""
import pytest

from rust_engine_mcp.design_study import Study
from rust_engine_mcp.study_wall_finish import (
    Finish, WINDOWS, decode, encode, faces, material_id, sample, sign_reference, targets,
    sign_atlas, sign_finishes, sign_patch, wall_section_rows,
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


def test_wall_section_rows_export_style_material_and_baked_sign():
    from dataclasses import replace

    study = Study()
    key = next(k for k, door in sorted(faces(study).items()) if not door)
    finish = Finish(replace(study.surface, material="Bare alloy"), "Blank", "EXIT", (0, 127))
    draft = replace(study, wall_finishes=((*key, finish),))
    assert wall_section_rows(draft) == [dict(x=key[0], y=key[1], storey=key[2], face=key[3],
                                             style="Blank", material="galvanized_steel_01",
                                             sign_ref=sign_reference(finish))]
    assert material_id(replace(study.surface, material="Bare alloy")) == "galvanized_steel_01"
    assert sign_reference(Finish(study.surface)) is None
    # An inherited window and no sign keep the row minimal.
    plain = replace(study, wall_finishes=((*key, Finish(study.surface)),))
    assert wall_section_rows(plain) == [dict(x=key[0], y=key[1], storey=key[2], face=key[3],
                                             material="brick_red_01")]


def test_wall_section_rows_reject_an_orphaned_face():
    from dataclasses import replace

    study = Study()
    draft = replace(study, wall_finishes=((23, 23, 0, 0, Finish(study.surface, "Blank")),))
    with pytest.raises(ValueError, match="no longer matches an exposed wall"):
        wall_section_rows(draft)
    assert wall_section_rows(study) is None


def test_sign_atlas_bakes_one_panel_per_unique_sign_in_ref_order():
    from dataclasses import replace

    study = Study()
    walls = sorted(k for k, door in faces(study).items() if not door)
    assert len(walls) >= 3
    a, b, c = walls[0], walls[1], walls[2]
    one = Finish(replace(study.surface, material="Bare alloy"), "Blank", "EXIT", (0, 127))
    two = Finish(replace(study.surface, material="Bare alloy"), "Blank", "A", (1,))
    # No sign anywhere -> no atlas.
    assert sign_atlas(study) is None
    assert sign_finishes(study) == []
    # `one` repeats on a third wall: deduplicated by content, not per face.
    draft = replace(study, wall_finishes=((*a, one), (*b, two), (*c, one)))
    rows = sign_finishes(draft)
    assert len(rows) == 2
    assert [ref for ref, _ in rows] == sorted({sign_reference(one), sign_reference(two)})
    atlas = sign_atlas(draft)
    assert atlas.size == (2 * 229, 23)
    # Each strip cell is a byte-exact copy of the baked patch in the same sorted order.
    for i, (_ref, finish) in enumerate(rows):
        assert atlas.crop((i * 229, 0, (i + 1) * 229, 23)).tobytes() == sign_patch(finish).tobytes()
