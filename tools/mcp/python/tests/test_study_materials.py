"""B2.7–B2.10 Materials: scoped faces, structural openings, resolution, signs, export review."""
from dataclasses import replace

import pytest

from rust_engine_mcp import study_materials as sm
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.study_wall_finish import Finish, faces


def study():
    return Study()


def plain_face(s):
    return next(k for k, door in sorted(faces(s).items()) if not door)


def door_face(s):
    return next(k for k, door in sorted(faces(s).items()) if door)


def test_affected_faces_listed_before_apply_per_scope():
    s = study()
    key = plain_face(s)
    assert [r["key"] for r in sm.affected_faces(s, key, "Section")] == [key]
    elevation = sm.affected_faces(s, key, "Elevation")
    building = sm.affected_faces(s, key, "Building")
    assert 1 <= len(elevation) <= len(building) == len(faces(s))
    assert any(r["door"] and r["skipped"] for r in building)


def test_scoped_style_preserves_door_openings_and_reset_returns_base():
    s = study()
    key = plain_face(s)
    styled, rows = sm.apply_scope(s, key, "Building", Finish(s.surface, "Ribbon"))
    door = door_face(s)
    layers = {tuple(r[:4]): r[4] for r in styled.wall_finishes}
    assert layers[door].window == "Inherited" and layers[key].window == "Ribbon"
    assert sm.preserves_openings(styled, door, Finish(s.surface, "Blank"))
    assert sm.resolve(styled, key)["source"] == "override"
    back, _ = sm.reset_scope(styled, key, "Section")
    assert sm.resolve(back, key)["source"] == "base"
    assert sm.resolve(s, key)["window"] == f"Facade {s.facade}"
    assert set(sm.FACADE_STYLES) == {"Blank", "Single", "Paired", "Divided", "Ribbon", "Gabled", "Infill"}


def test_orphaned_overrides_listed_and_reset():
    s = study()
    key = plain_face(s)
    styled, _ = sm.apply_scope(s, key, "Section", Finish(s.surface, "Paired"))
    shrunk = replace(styled, wall_finishes=styled.wall_finishes + ((23, 23, 0, 0, Finish(s.surface)),))
    assert [r["key"] for r in sm.orphan_rows(shrunk)] == [(23, 23, 0, 0)]
    assert sm.orphan_rows(sm.reset_orphans(shrunk)) == []


def test_sign_checks_cover_bounds_layering_font_atlas_and_damage(monkeypatch):
    s = study()
    key = plain_face(s)
    found = {c["check"]: c for c in sm.sign_checks(s, key, Finish(s.surface, sign="OIL CO", pixels=(1, 2)))}
    assert {"bounds", "layering", "readability", "font", "atlas", "damage"} <= set(found)
    assert found["bounds"]["severity"] == "info"
    monkeypatch.setattr(sm, "SIGN_TEXT_PX", (55, 70))  # a panel narrower than the lettering
    wide = sm.sign_checks(s, key, Finish(s.surface, sign="WWWWWWWWWWWWWWWW"))
    assert any(c["check"] == "bounds" and c["severity"] == "error" for c in wide)
    assert sm.sign_visible("Intact") and not sm.sign_visible("Collapsed")
    assert sm.sign_checks(s, key, Finish(s.surface)) == []


def test_before_after_uses_fixed_light():
    s = replace(study(), azimuth=90)
    key = plain_face(s)
    before, after = sm.before_after(s, key, Finish(s.surface, "Blank"))
    assert before.size == after.size == (320, 240)
    assert before.tobytes() != after.tobytes()
    with pytest.raises(ValueError):
        sm.before_after(s, (23, 23, 0, 0), Finish(s.surface))


def test_export_review_disables_with_reason_and_copy_keeps_original():
    s = study()
    styled, _ = sm.apply_scope(s, plain_face(s), "Section", Finish(s.surface, "Single", sign="A"))
    review = sm.export_review(styled)
    assert not review["enabled"] and "Studio-only" in review["reason"]
    assert review["studio_only"] and all(r["status"] == "Studio-only" for r in review["studio_only"])
    copy, stripped = sm.prepare_compatible_copy(styled)
    assert copy.wall_finishes == () and stripped and styled.wall_finishes
