"""CAT-4: publishing Studio variants with revisions, profiles and lineage.

Mirrors the acceptance gate: PAR-REVDIR hashes, footprint gating, replacement retirement,
withdraw/recall status, fork lineage, flat -> ``rev_1`` migration, profile dedupe and the
canonical ``sim_profile.json``.
"""
import hashlib
import json

import pytest
from PIL import Image

from rust_engine_mcp import studio_promote, studio_projects
from rust_engine_mcp.design_study import Study, read_project
from rust_engine_mcp.study_plan import export_plan


def _catalog(tmp_path, monkeypatch, catalog_id="new_building", row_text="{}"):
    monkeypatch.setattr(studio_promote, "repo_root", lambda: tmp_path)
    catalog = tmp_path / "assets/configs/buildings"
    catalog.mkdir(parents=True, exist_ok=True)
    (catalog / f"{catalog_id}.json").write_text(row_text, encoding="utf-8")
    return catalog / f"{catalog_id}.json"


def _export(tmp_path, name, study, albedo_color=(120, 60, 30)):
    source = tmp_path / "exports" / name
    source.mkdir(parents=True, exist_ok=True)
    export_plan(study, source)
    Image.new("RGB", (16, 16), albedo_color).save(source / "albedo.png")
    return source


def _block(floors=1, **kwargs):
    return Study(shape="Block", width=4, depth=4, floors=floors, **kwargs)


def _package(tmp_path, package_id):
    return tmp_path / "assets/buildings/studio" / package_id


def _revisions(tmp_path, package_id):
    return json.loads((_package(tmp_path, package_id) / "revisions.json").read_text(encoding="utf-8"))["revisions"]


def test_revision_hash_matches_par_revdir_recipe(tmp_path):
    """The PAR-REVDIR byte recipe: path bytes, a 0 byte, then file bytes, sorted by rel path."""
    rev = tmp_path / "rev_1"
    (rev / "nested").mkdir(parents=True)
    (rev / "building_bays.json").write_bytes(b"bays")
    (rev / "nested" / "finish").write_bytes(b"finish")
    (rev / "manifest.json").write_text("{}", encoding="utf-8")
    expected = hashlib.sha256(b"building_bays.json\0baysnested/finish\0finish").hexdigest()
    assert studio_promote.revision_hash(rev) == expected


def test_two_publishes_give_revisions_1_and_2_with_par_revdir_hash(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    source1 = _export(tmp_path, "study_1", _block())
    first = studio_promote.publish(source1, "new_building", mode="variant", variant="alpha",
                                   display_name="Alpha", author="ada", design_id="d1")
    assert first["revision"] == 1 and first["profile"] == "p1"

    source2 = _export(tmp_path, "study_2", _block(), albedo_color=(10, 20, 30))
    second = studio_promote.publish(source2, "new_building", mode="revision", variant="alpha",
                                    author="ada")
    assert second["revision"] == 2

    pkg = _package(tmp_path, "new_building.alpha")
    for n in (1, 2):
        rev = pkg / f"rev_{n}"
        manifest = json.loads((rev / "manifest.json").read_text(encoding="utf-8"))
        assert manifest["package_id"] == "new_building.alpha"
        assert manifest["revision"] == n
        assert manifest["sha256"] == studio_promote.revision_hash(rev)
        assert (rev / "building_bays.json").is_file()
        assert (rev / "sim_profile.json").is_file()
        assert not (rev / "frontage.json").exists()  # frontage stays at the package root
    assert first["sha256"] != second["sha256"]  # art-only change still hashes differently
    assert json.loads((pkg / "rev_2" / "manifest.json").read_text(encoding="utf-8"))["parent_sha256"] == first["sha256"]
    rows = _revisions(tmp_path, "new_building.alpha")
    assert [r["revision"] for r in rows] == [1, 2]
    assert all(r["status"] == "published" for r in rows)


def test_footprint_change_refused_as_revision_accepted_as_new_variant(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    studio_promote.publish(_export(tmp_path, "study_1", _block()), "new_building",
                           mode="variant", variant="alpha")
    wider = _export(tmp_path, "study_2", Study(shape="Block", width=8, depth=4, floors=1))
    with pytest.raises(ValueError, match="footprint"):
        studio_promote.publish(wider, "new_building", mode="revision", variant="alpha")
    result = studio_promote.publish(wider, "new_building", mode="variant", variant="beta")
    assert result["revision"] == 1
    assert _package(tmp_path, "new_building.beta").is_dir()


def test_replacement_retires_the_old_variant(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    studio_promote.publish(_export(tmp_path, "study_1", _block()), "new_building",
                           mode="variant", variant="alpha")
    result = studio_promote.publish(_export(tmp_path, "study_2", _block(), albedo_color=(9, 9, 9)),
                                    "new_building", mode="replace", variant="beta", replace="alpha")
    assert result["retired"] == "new_building.alpha"
    old = json.loads((_package(tmp_path, "new_building.alpha") / "library.json").read_text(encoding="utf-8"))
    assert old["retired"] is True and old["replaced_by"] == "new_building.beta"
    new = json.loads((_package(tmp_path, "new_building.beta") / "library.json").read_text(encoding="utf-8"))
    assert new["revision"] == 1 and "retired" not in new


def test_withdrawn_revision_is_not_newest(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    studio_promote.publish(_export(tmp_path, "study_1", _block()), "new_building",
                           mode="variant", variant="alpha")
    studio_promote.publish(_export(tmp_path, "study_2", _block(), albedo_color=(1, 2, 3)),
                           "new_building", mode="revision", variant="alpha")
    studio_promote.withdraw("new_building.alpha", 2, "bad mesh")
    assert studio_promote.newest_published("new_building.alpha") == 1
    rows = _revisions(tmp_path, "new_building.alpha")
    assert rows[1]["status"] == "withdrawn" and rows[1]["reason"] == "bad mesh"


def test_recalled_revision_is_not_newest(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    for name, color in (("study_1", (1, 1, 1)), ("study_2", (2, 2, 2)), ("study_3", (3, 3, 3))):
        source = _export(tmp_path, name, _block(), albedo_color=color)
        if name == "study_1":
            studio_promote.publish(source, "new_building", mode="variant", variant="alpha")
        else:
            studio_promote.publish(source, "new_building", mode="revision", variant="alpha")
    studio_promote.recall("new_building.alpha", 3, 2, "door against a wall")
    assert studio_promote.newest_published("new_building.alpha") == 2
    rows = _revisions(tmp_path, "new_building.alpha")
    assert rows[2]["status"] == "recalled" and rows[2]["fix_revision"] == 2


def test_recall_naming_another_variant_is_refused(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    studio_promote.publish(_export(tmp_path, "study_1", _block()), "new_building",
                           mode="variant", variant="alpha")
    studio_promote.publish(_export(tmp_path, "study_1", _block(), albedo_color=(1, 1, 1)),
                           "new_building", mode="variant", variant="beta")
    studio_promote.publish(_export(tmp_path, "study_2", _block(), albedo_color=(2, 2, 2)),
                           "new_building", mode="revision", variant="beta")  # beta now has rev 2
    with pytest.raises(ValueError, match="never crosses variants"):
        studio_promote.recall("new_building.alpha", 1, 2, "door against a wall")


def test_fork_lineage_round_trip(tmp_path, monkeypatch):
    monkeypatch.setattr(studio_projects, "repo_root", lambda: tmp_path)
    parent = _block(catalog_id="new_building")
    child = parent.fork(from_id="design-parent-1")
    assert child.forked_from == "design-parent-1"
    path = studio_projects.new_project("Building", "Forked design", child)
    payload = json.loads(path.read_text(encoding="utf-8"))
    assert payload["design_id"]  # a stable design id is recorded on save
    restored, kind = read_project(path)
    assert kind == "Building"
    assert restored.forked_from == "design-parent-1"
    assert restored.catalog_id == "new_building"


def test_flat_package_migrates_to_rev1(tmp_path, monkeypatch):
    row = _catalog(tmp_path, monkeypatch, row_text='{"asset_name": "Mill"}')
    source1 = _export(tmp_path, "study_1", _block(zones=((0, 0, "Workshop"),)))
    destination, change = studio_promote.install(source1, "new_building")
    assert change is not None  # legacy flat install writes studio_tags to the role row
    assert (destination / "building_bays.json").is_file()  # flat, no revision folder yet

    result = studio_promote.publish(_export(tmp_path, "study_2", _block(), albedo_color=(5, 6, 7)),
                                    "new_building", mode="revision")
    assert result["revision"] == 2
    pkg = _package(tmp_path, "new_building")
    assert (pkg / "rev_1" / "building_bays.json").is_file()
    assert not (pkg / "building_bays.json").exists()  # migrated away
    rows = _revisions(tmp_path, "new_building")
    assert [r["revision"] for r in rows] == [1, 2]
    assert rows[0]["profile"] == "p1"  # the legacy flat package is profile p1
    # legacy role-row tags stay: they are the p1 profile (PAR-PIN rule 5).
    assert "studio_tags" in json.loads(row.read_text(encoding="utf-8"))


def test_art_only_second_publish_reuses_profile_and_tag_change_makes_new(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    workshop = lambda: _block(zones=((0, 0, "Workshop"),))
    first = studio_promote.publish(_export(tmp_path, "study_1", workshop()), "new_building",
                                   mode="variant", variant="alpha")
    assert first["profile"] == "p1"
    # Art-only change (same tags and frontage, different albedo): the profile number is reused.
    art_only = studio_promote.publish(_export(tmp_path, "study_2", workshop(), albedo_color=(1, 2, 3)),
                                      "new_building", mode="revision", variant="alpha")
    assert art_only["profile"] == "p1"
    assert art_only["profile_sha256"] == first["profile_sha256"]
    assert art_only["sha256"] != first["sha256"]
    # A tag change is a different simulation profile.
    storage = Study(shape="Block", width=4, depth=4, floors=1, zones=((0, 0, "Storage"),))
    tag_change = studio_promote.publish(_export(tmp_path, "study_3", storage, albedo_color=(4, 5, 6)),
                                        "new_building", mode="revision", variant="alpha")
    assert tag_change["profile"] == "p2"
    assert tag_change["profile_sha256"] != first["profile_sha256"]


def test_sim_profile_bytes_are_canonical(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    source = _export(tmp_path, "study_1", _block(zones=((0, 0, "Workshop"),)))
    studio_promote.publish(source, "new_building", mode="variant", variant="alpha")
    path = _package(tmp_path, "new_building.alpha") / "rev_1" / "sim_profile.json"
    written = path.read_bytes()
    # Canonical: byte-for-byte stable across a re-serialization of equal content.
    assert written == studio_promote.canonical_json(json.loads(written.decode("utf-8")))
    profile = json.loads(written.decode("utf-8"))
    assert profile["schema"] == "sim_profile_v1"
    assert profile["workshop"] > 0
    assert "frontage" in profile and profile["frontage"]["width"] == 4
    shuffled = dict(reversed(list(profile.items())))
    assert studio_promote.canonical_json(shuffled) == written
    assert studio_promote.profile_sha256(profile) == studio_promote.profile_sha256(shuffled)
