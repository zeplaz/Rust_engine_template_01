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


def test_refinery_revisions_reload_with_the_same_footprint(tmp_path, monkeypatch):
    role = "industrial_fuel_refinery"
    catalog = studio_promote.repo_root() / "assets/configs/buildings" / f"{role}.json"
    _catalog(tmp_path, monkeypatch, role, catalog.read_text(encoding="utf-8"))
    design = Study(shape="Block", width=8, depth=4, floors=2, catalog_id=role)
    package_id = f"{role}.alpha"
    for n, mode in enumerate(("variant", "revision"), 1):
        source = _export(tmp_path, f"study_{n}", design, albedo_color=(30 * n, 60, 90))
        result = studio_promote.publish(source, role, mode=mode, variant="alpha")
        assert result["revision"] == n
    for n in (1, 2):
        layout = _package(tmp_path, package_id) / f"rev_{n}" / "building_bays.json"
        extent = studio_promote.extent_mod.extent_from_layout(json.loads(layout.read_text(encoding="utf-8")))
        assert tuple(extent.tiles) == (2, 1)
        assert tuple(extent.mask) == (True, True)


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


def _tree(folder):
    return {p.relative_to(folder).as_posix(): p.read_bytes() for p in folder.rglob("*") if p.is_file()}


def _fail_on(monkeypatch, name, number=1):
    """Make the ``number``-th placement of ``name`` fail, as a full disk or a locked file would."""
    real, seen = studio_promote._rename, []

    def rename(source, destination, *args, **kwargs):
        if destination.name == name:
            seen.append(destination)
            if len(seen) == number:
                raise OSError(f"cannot write {name}")
        return real(source, destination, *args, **kwargs)

    monkeypatch.setattr(studio_promote, "_rename", rename)
    return lambda: monkeypatch.setattr(studio_promote, "_rename", real)


@pytest.mark.parametrize("name", ["rev_2", "frontage.json", "thumbnail.png", "library.json", "revisions.json", "copy"])
def test_a_failed_revision_changes_nothing_and_can_be_retried(tmp_path, monkeypatch, name):
    _catalog(tmp_path, monkeypatch)
    studio_promote.publish(_export(tmp_path, "study_1", _block()), "new_building", mode="variant", variant="alpha")
    pkg = _package(tmp_path, "new_building.alpha")
    before = _tree(pkg)
    second = _export(tmp_path, "study_2", _block(), albedo_color=(10, 20, 30))
    if name == "copy":
        real = studio_promote.shutil.copyfile
        monkeypatch.setattr(studio_promote.shutil, "copyfile", lambda *_a: (_ for _ in ()).throw(OSError("disk full")))
        repair = lambda: monkeypatch.setattr(studio_promote.shutil, "copyfile", real)
    else:
        repair = _fail_on(monkeypatch, name)
    with pytest.raises(OSError):
        studio_promote.publish(second, "new_building", mode="revision", variant="alpha")
    assert _tree(pkg) == before and [p.name for p in pkg.parent.iterdir()] == [pkg.name]
    repair()
    assert studio_promote.publish(second, "new_building", mode="revision", variant="alpha")["revision"] == 2
    after = _tree(pkg)
    assert {k: v for k, v in after.items() if k.startswith("rev_1/")} == {
        k: v for k, v in before.items() if k.startswith("rev_1/")}
    assert [r["revision"] for r in _revisions(tmp_path, "new_building.alpha")] == [1, 2]


def test_leftovers_of_a_stopped_publish_are_replaced(tmp_path, monkeypatch):
    """A process that dies cannot roll back. Neither an unlisted folder nor a bare package blocks a retry."""
    _catalog(tmp_path, monkeypatch)
    source = _export(tmp_path, "study_1", _block())
    pkg = _package(tmp_path, "new_building.alpha")
    (pkg / "rev_1").mkdir(parents=True)
    (pkg / "rev_1/albedo.png").write_bytes(b"half")
    studio_promote.publish(source, "new_building", mode="variant", variant="alpha")
    (pkg / "rev_2").mkdir()
    (pkg / "rev_2/albedo.png").write_bytes(b"half")
    studio_promote.publish(source, "new_building", mode="revision", variant="alpha")
    for n, row in enumerate(_revisions(tmp_path, "new_building.alpha"), 1):
        assert row["revision"] == n and studio_promote.revision_hash(pkg / f"rev_{n}") == row["sha256"]


def test_a_lost_revision_list_is_refused_not_overwritten(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    source = _export(tmp_path, "study_1", _block())
    studio_promote.publish(source, "new_building", mode="variant", variant="alpha")
    pkg = _package(tmp_path, "new_building.alpha")
    (pkg / "revisions.json").unlink()
    before = _tree(pkg)
    with pytest.raises(ValueError, match="revision list"):
        studio_promote.publish(source, "new_building", mode="revision", variant="alpha")
    assert _tree(pkg) == before


def test_a_bad_replacement_target_publishes_nothing(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    source = _export(tmp_path, "study_1", _block())
    for name in ("alpha", "broken"):
        studio_promote.publish(source, "new_building", mode="variant", variant=name)
    (_package(tmp_path, "new_building.broken") / "library.json").write_text("[", encoding="utf-8")
    parent = _package(tmp_path, "x").parent
    before = _tree(parent)
    for variant, target, text in (("beta", "missing", "No library record"), ("beta", "broken", "cannot be read"),
                                  ("beta", "beta", "itself"), ("alpha", "alpha", "itself")):
        with pytest.raises(ValueError, match=text):
            studio_promote.publish(source, "new_building", mode="replace", variant=variant, replace=target)
        assert _tree(parent) == before


def test_a_failed_retirement_takes_the_new_variant_back(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    source = _export(tmp_path, "study_1", _block())
    studio_promote.publish(source, "new_building", mode="variant", variant="alpha")
    old = _package(tmp_path, "new_building.alpha")
    before = _tree(old)
    # A new package arrives whole, so the first single library.json placed is the retirement.
    repair = _fail_on(monkeypatch, "library.json")
    args = dict(mode="replace", variant="beta", replace="alpha")
    with pytest.raises(OSError):
        studio_promote.publish(source, "new_building", **args)
    assert _tree(old) == before and not _package(tmp_path, "new_building.beta").exists()
    repair()
    studio_promote.publish(source, "new_building", **args)
    after = _tree(old)
    assert json.loads(after.pop("library.json"))["replaced_by"] == "new_building.beta"
    before.pop("library.json")
    assert after == before
    with pytest.raises(ValueError, match="already replaced"):
        studio_promote.publish(source, "new_building", mode="replace", variant="gamma", replace="alpha")


def test_a_replacement_stopped_before_retirement_finishes_on_retry(tmp_path, monkeypatch):
    _catalog(tmp_path, monkeypatch)
    source = _export(tmp_path, "study_1", _block())
    studio_promote.publish(source, "new_building", mode="variant", variant="alpha")
    studio_promote.publish(source, "new_building", mode="variant", variant="beta")
    result = studio_promote.publish(source, "new_building", mode="replace", variant="beta", replace="alpha")
    assert result["revision"] == 1 and result["retired"] == "new_building.alpha"
    other = _export(tmp_path, "study_2", _block(), albedo_color=(1, 2, 3))
    studio_promote.publish(source, "new_building", mode="variant", variant="gamma")
    with pytest.raises(FileExistsError):
        studio_promote.publish(other, "new_building", mode="replace", variant="gamma", replace="beta")
