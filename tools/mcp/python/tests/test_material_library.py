"""STU-MAT-EDITOR: one undo line over settings, registry rows and texture files."""

import json
from dataclasses import replace

import pytest
from PIL import Image

from rust_engine_mcp import material_library as ml
from rust_engine_mcp import material_profiles as mp
from rust_engine_mcp import material_textures as mt
from rust_engine_mcp import process_kits, study_equipment, study_wall_finish, surface_rules
from rust_engine_mcp.design_study import Study


@pytest.fixture
def root(tmp_path, monkeypatch):
    """A small repository with two built-in profiles, drawn at 32 pixels."""
    for module in (mp, mt, ml, process_kits, study_equipment, surface_rules):
        monkeypatch.setattr(module, "repo_root", lambda: tmp_path)
    draw = mt.draw_profile
    monkeypatch.setattr(mt, "draw_profile", lambda p, *, size=32, albedo=None: draw(p, size=32, albedo=albedo))
    monkeypatch.setattr(mt, "PILOT_PROFILES", {k: mt.PILOT_PROFILES[k] for k in ("brick_red_01", "paint_oxide_red_01")})
    monkeypatch.setattr(mp, "PILOT_PROFILES", mt.PILOT_PROFILES)
    mt.generate_pilot_profiles()
    return tmp_path


def disk(root):
    """Every file. The registry is compared by content: undo may list its rows in another order."""
    return {p.relative_to(root).as_posix(): json.loads(p.read_bytes()) if "profiles" in p.parts else p.read_bytes()
            for p in root.rglob("*") if p.is_file()}


def test_every_kind_of_step_undoes_and_redoes_exactly(root):
    lib = ml.MaterialLibrary()
    picture = root / "mine.png"
    Image.new("RGB", (64, 64), (9, 200, 9)).save(picture)
    steps = [
        lambda: lib.set_field("brick_red_01", "seed", 7),
        lambda: lib.save("brick_red_01"),
        lambda: lib.create("yard_brick", "brick"),
        lambda: lib.duplicate("paint_oxide_red_01", "red_two"),
        lambda: lib.use_image("red_two", picture),
        lambda: lib.rename("red_two", "red_three"),
        lambda: lib.delete("yard_brick"),
    ]
    states = [(disk(root), dict(lib.work))]
    for step in steps:
        step()
        states.append((disk(root), dict(lib.work)))
    for earlier, later in zip(states, states[1:]):
        assert earlier != later
    for state in reversed(states[:-1]):
        assert lib.travel() and (disk(root), lib.work) == state
    for state in states[1:]:
        assert lib.travel(redo=True) and (disk(root), lib.work) == state
    assert not lib.can_redo


def test_settings_stay_in_memory_until_saved_and_names_never_redraw(root):
    lib = ml.MaterialLibrary()
    before = disk(root)
    lib.set_field("brick_red_01", "label", "Old mill brick")
    assert disk(root) == before and lib.dirty("brick_red_01") and not lib.redraws("brick_red_01")
    lib.save("brick_red_01")
    changed = {k for k, v in disk(root).items() if before.get(k) != v}
    assert changed == {"assets/materials/profiles/material_profiles_v1.json"}
    lib.set_field("brick_red_01", "seed", 9)
    lib.set_field("brick_red_01", "seed", 42)
    assert not lib.dirty()


def test_copy_carries_colour_and_picture_and_the_source_is_untouched(root):
    lib = ml.MaterialLibrary()
    picture = root / "mine.png"
    Image.new("RGB", (64, 64), (9, 200, 9)).save(picture)
    lib.use_image("paint_oxide_red_01", picture)
    before = disk(root)
    lib.duplicate("paint_oxide_red_01", "red_two")
    assert lib.saved("red_two")["tint"] == lib.saved("paint_oxide_red_01")["tint"] is not None
    assert mt.hand_made_maps("red_two") == ("albedo",)
    assert lib.albedo("red_two").getpixel((0, 0)) == (9, 200, 9)
    after = disk(root)
    assert all(after[k] == v for k, v in before.items() if "red_two" not in k and "profiles" not in k)


@pytest.mark.parametrize("bad", ["", "Has Space", "UPPER", "../up", "a" * 65, "brick_red_01"])
def test_unusable_ids_are_refused_without_writing(root, bad):
    lib = ml.MaterialLibrary()
    before = disk(root)
    for action in (lambda: lib.create(bad, "brick"), lambda: lib.duplicate("brick_red_01", bad)):
        with pytest.raises(ValueError):
            action()
    assert disk(root) == before and not lib.can_undo


def test_used_materials_cannot_be_deleted_or_moved_and_the_users_are_named(root):
    lib = ml.MaterialLibrary()
    lib.create("yard_brick", "brick")
    kit = root / "assets/configs/kit.json"
    kit.parent.mkdir(parents=True)
    kit.write_text('{"material": "yard_brick"}')
    for action in (lambda: lib.delete("yard_brick"), lambda: lib.rename("yard_brick", "other")):
        with pytest.raises(ValueError, match="assets/configs/kit.json"):
            action()
    kit.write_text('{"material": "yard_brick_2"}')
    study = Study()
    draft = replace(study, surface=replace(study.surface, material="yard_brick"))
    with pytest.raises(ValueError, match="Open Building"):
        lib.delete("yard_brick", {"Building": draft})
    lib.delete("yard_brick", {"Building": study})
    assert "yard_brick" not in lib.ids()
    with pytest.raises(ValueError, match="Built-in"):
        lib.delete("brick_red_01")


def test_delete_keeps_other_files_in_the_folder(root):
    lib = ml.MaterialLibrary()
    lib.create("yard_brick", "brick")
    source = mt.texture_dir("yard_brick") / "source.psd"
    source.write_bytes(b"layers")
    lib.delete("yard_brick")
    assert [p.name for p in source.parent.iterdir()] == ["source.psd"]


def test_failed_write_leaves_files_and_edits_as_they_were(root, monkeypatch):
    lib = ml.MaterialLibrary()
    lib.set_field("brick_red_01", "seed", 7)
    before = disk(root)

    def fail(*_args, **_kwargs):
        raise OSError("disk full")

    monkeypatch.setattr(mt, "generate_profile", fail)
    with pytest.raises(OSError):
        lib.save("brick_red_01")
    assert disk(root) == before and lib.fields("brick_red_01")["seed"] == 7


def test_new_material_is_a_finish_for_kits_and_walls_at_once(root):
    lib = ml.MaterialLibrary()
    lib.create("yard_brick", "brick")
    assert "yard_brick" in study_equipment.finish_choices()
    surface = surface_rules.Surface("yard_brick")
    assert study_wall_finish.material_id(surface) == "yard_brick"
    first = study_wall_finish.wall_texture(surface).tobytes()
    lib.set_field("yard_brick", "seed", 5)
    lib.save("yard_brick")
    import os
    os.utime(surface_rules.library_albedo("yard_brick"), ns=(1, 1))
    assert study_wall_finish.wall_texture(surface).tobytes() != first
    lib.delete("yard_brick")
    with pytest.raises(ValueError, match="no albedo"):
        study_wall_finish.material_id(surface)
