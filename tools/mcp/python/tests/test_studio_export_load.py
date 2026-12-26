"""STU-EXPORT: per published kind, one good and one bad file through the Studio check.

The good file is read back equal from the temporary folder. Where the game has its own rule,
the constant is read out of the Rust source. Nothing is written into the repository.
"""
import hashlib
import json
import re
import shutil

import pytest
from PIL import Image

from rust_engine_mcp import equipment_variants as variants
from rust_engine_mcp import kit_document as kd
from rust_engine_mcp import material_library as ml
from rust_engine_mcp import material_profiles as mp
from rust_engine_mcp import material_textures as mt
from rust_engine_mcp import process_kits as pk
from rust_engine_mcp import street_lamp_preview, studio_promote, study_equipment, surface_rules
from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_roles
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.paths import repo_root
from rust_engine_mcp.study_plan import export_plan


def _rust(path):
    return (repo_root()/path).read_text(encoding="utf-8")


def _files(folder):
    return {p.relative_to(folder).as_posix(): p.read_bytes() for p in folder.rglob("*") if p.is_file()}


# ---- building ----------------------------------------------------------------------------------


@pytest.fixture
def studio(tmp_path, monkeypatch):
    """A private repository with one catalog row and one finished Studio export."""
    monkeypatch.setattr(studio_promote, "repo_root", lambda: tmp_path)
    catalog = tmp_path/"assets/configs/buildings"
    catalog.mkdir(parents=True)
    (catalog/"new_building.json").write_text("{}", encoding="utf-8")
    source = tmp_path/"exports/study_1"
    source.mkdir(parents=True)
    export_plan(Study(shape="Block", width=4, depth=4, floors=1), source)
    Image.new("RGB", (16, 16), (120, 60, 30)).save(source/"albedo.png")
    return tmp_path, source


def _publish(source, **more):
    return studio_promote.publish(source, "new_building", variant="alpha", **{"mode": "variant", **more})


def test_building_good_export_reads_back_equal(studio):
    root, source = studio
    result = _publish(source)
    package = root/"assets/buildings/studio/new_building.alpha"
    for name, data in _files(source).items():
        if name.endswith(".png"):
            assert (package/"rev_1"/name).read_bytes() == data, name
    layout = json.loads((package/"rev_1/building_bays.json").read_text(encoding="utf-8"))
    profile = json.loads((package/"rev_1/sim_profile.json").read_bytes())
    assert profile["schema"] == "sim_profile_v1" and profile["frontage"] == studio_promote.frontage_dict(layout)
    assert json.loads((package/"frontage.json").read_text(encoding="utf-8")) == profile["frontage"]
    assert studio_promote.revision_hash(package/"rev_1") == result["sha256"]
    assert not list(package.parent.glob(".publish_*"))


def test_building_bad_mask_writes_nothing(studio):
    root, source = studio
    Image.new("RGB", (3, 3)).save(source/"emission_off.png")
    with pytest.raises(ValueError, match="emission_off"):
        _publish(source)
    assert not (root/"assets/buildings/studio/new_building.alpha").exists()


@pytest.mark.parametrize("size, good", [((458, 23), True), ((457, 23), False), ((458, 65), False)])
def test_building_sign_strip_follows_the_game_rule(tmp_path, size, good):
    rust = _rust("src/render/pixel_world/studio_package.rs")
    assert f"h > {studio_promote.SIGN_MAX_HEIGHT_PX} || w % n != 0" in rust
    path = tmp_path/"signs.png"
    Image.new("RGB", size).save(path)
    layout = dict(wall_sections=[dict(sign_ref="a"), dict(sign_ref="b"), dict(sign_ref="a"), dict()])
    if good:
        studio_promote._check_sign_strip(path, layout)
    else:
        with pytest.raises(ValueError, match="sign strip"):
            studio_promote._check_sign_strip(path, layout)


def test_building_catalog_row_survives_a_failed_tag_write(tmp_path, monkeypatch):
    row = tmp_path/"row.json"
    row.write_bytes(b'{\n  "a": 1\n}\n')

    def fail(*_args, **_kwargs):
        raise OSError("disk full")

    monkeypatch.setattr(studio_promote, "_rename", fail)
    with pytest.raises(OSError):
        studio_promote.update_catalog_tags(row, {"utility": 0.5})
    assert row.read_bytes() == b'{\n  "a": 1\n}\n' and [p.name for p in tmp_path.iterdir()] == ["row.json"]


def test_building_image_limit_matches_the_game():
    assert "w.max(h) > 4096" in _rust("src/render/pixel_world/studio_package.rs")
    assert "max(image.size) > 4096" in (repo_root()/"tools/mcp/python/rust_engine_mcp/studio_promote.py").read_text("utf-8")


# ---- the game's own check ----------------------------------------------------------------------

LIMITS = "assets/configs/buildings/studio_package_limits_v1.json"
CHECKER = studio_promote._check_binary()  # the real repository's build, found before any patching


@pytest.fixture
def checker(studio, monkeypatch):
    if CHECKER is None:
        pytest.skip("studio_package_check is not built")
    monkeypatch.setattr(studio_promote, "_check_binary", lambda: CHECKER)
    return studio


def _stricter_game_limits(root):
    """A game limit the Python check does not read from this folder, so only the game refuses."""
    limits = json.loads((repo_root()/LIMITS).read_text(encoding="utf-8"))
    limits["footprint"]["max_total_bays"] = 1
    (root/LIMITS).write_text(json.dumps(limits), encoding="utf-8")


def test_game_check_passes_a_good_publish(checker):
    root, source = checker
    assert _publish(source)["check"] == dict(ok=True, verdicts=[])


@pytest.mark.parametrize("how", ["publish", "variant install", "role install"])
def test_game_check_refusal_writes_nothing(checker, how):
    root, source = checker
    _stricter_game_limits(root)
    before = _files(root)
    calls = {"publish": lambda: _publish(source),
             "variant install": lambda: studio_promote.install(source, "new_building", variant="alpha"),
             "role install": lambda: studio_promote.install(source, "new_building")}
    with pytest.raises(ValueError, match="footprint"):
        calls[how]()
    assert _files(root) == before


def test_game_check_refusal_leaves_the_old_revision(checker):
    root, source = checker
    _publish(source)
    _stricter_game_limits(root)
    before = _files(root)
    with pytest.raises(ValueError, match="package check refused"):
        _publish(source, mode="revision")
    assert _files(root) == before


def test_game_check_unreadable_package_is_refused(checker):
    root, _source = checker
    (root/"building_bays.json").write_text("{", encoding="utf-8")
    verdict = studio_promote.studio_package_check(root)
    assert not verdict["ok"] and verdict["verdicts"][0]["id"] == "check.failed"


def test_publish_without_the_checker_says_so(studio):
    assert _publish(studio[1])["check"] is None


@pytest.mark.parametrize("variant", [None, "alpha"])
def test_install_reports_only_the_check_that_authorized_the_write(studio, monkeypatch, variant):
    root, source = studio
    destination = root / "assets/buildings/studio" / ("new_building.alpha" if variant else "new_building")
    checks = []

    def check(folder):
        assert not destination.exists()
        assert (folder / "building_bays.json").is_file()
        checks.append(folder)
        return {"ok": True, "verdicts": []}

    monkeypatch.setattr(studio_promote, "studio_package_check", check)
    report = studio_promote.install_report(source, "new_building", variant=variant)
    assert len(checks) == 1
    assert report["check"] == {"ok": True, "verdicts": []}
    assert destination.is_dir()


# ---- a package made by hand --------------------------------------------------------------------


def _hand_made_package(root):
    """The shape of the shipped refinery variant: library, root layout and a lone numbers file."""
    package = root/"assets/buildings/studio/new_building.alpha"
    (package/"rev_1").mkdir(parents=True)
    layout = json.loads((root/"exports/study_1/building_bays.json").read_text(encoding="utf-8"))
    del layout["entrance_review"], layout["emission"]
    (package/"building_bays.json").write_text(json.dumps(layout), encoding="utf-8")
    library = dict(variant_id="new_building.alpha", footprint=dict(w=1, d=1, cells=[1]))
    (package/"library.json").write_text(json.dumps(library), encoding="utf-8")
    (package/"rev_1/sim_profile.json").write_bytes(
        b'{"equipment_power":39.0,"equipment_workers":24,"schema":"sim_profile_v1"}')
    return package


def test_hand_made_package_takes_a_next_revision_and_keeps_its_numbers(studio):
    root, source = studio
    package = _hand_made_package(root)
    numbers = _files(package/"rev_1")
    result = _publish(source, mode="revision")
    assert result["revision"] == 2 and result["profile"] == "p2"
    assert _files(package/"rev_1") == numbers
    old, new = studio_promote.read_revisions("new_building.alpha")
    assert (old["revision"], old["profile"], old["status"]) == (1, "p1", "withdrawn")
    assert old["profile_sha256"] == hashlib.sha256(numbers["sim_profile.json"]).hexdigest()
    assert new["status"] == "published"
    assert studio_promote.revision_hash(package/"rev_2") == new["sha256"]
    assert (package/"building_bays.json").read_bytes() == (package/"rev_2/building_bays.json").read_bytes()
    assert _publish(source, mode="revision")["revision"] == 3
    assert _files(package/"rev_1") == numbers


def test_hand_made_folder_without_numbers_is_left_alone(studio):
    root, source = studio
    package = _hand_made_package(root)
    (package/"rev_1/sim_profile.json").rename(package/"rev_1/notes.txt")
    before = _files(root)
    with pytest.raises(ValueError, match="not written by the Studio"):
        _publish(source, mode="revision")
    assert _files(root) == before


@pytest.mark.xfail(strict=True, reason="STU-EXPORT fault 1: who writes equipment numbers is undecided")
def test_published_profile_has_every_equipment_number_the_game_reads(studio):
    root, source = studio
    _publish(source)
    rust = _rust("src/construction/building_definitions.rs")
    body = rust[rust.index("fn apply_sim_profile"):rust.index("fn load_revision_rows")]
    read = {key for key in re.findall(r'\.get\("(\w+)"\)', body) if key.startswith(("equipment", "installed"))}
    profile = json.loads((root/"assets/buildings/studio/new_building.alpha/rev_1/sim_profile.json").read_bytes())
    assert read <= set(profile), sorted(read - set(profile))


# ---- equipment kit -----------------------------------------------------------------------------


@pytest.fixture
def kit_root(tmp_path):
    (tmp_path/pk.KIT_DIR).mkdir(parents=True)
    for path in pk.kit_files():
        if not path.name.startswith("zz_"):
            shutil.copy(path, tmp_path/pk.KIT_DIR)
            shutil.copy(path.with_suffix(".json"), tmp_path/pk.KIT_DIR)
    return tmp_path


def test_kit_good_publish_reads_back_equal(kit_root):
    doc = kd.KitDocument.from_kit(pk.load_kits(kit_root), "cdu_column")
    pid = doc.publish("tall", root=kit_root)
    ron = kit_root/pk.KIT_DIR/f"zz_variant_{pid}.ron"
    written = pk.parse_ron(ron.read_text(encoding="utf-8"))["pieces"][0]
    assert written == json.loads(json.dumps(dict(doc.piece, piece_id=pid, studio_variant_of="cdu_column",
                                                 studio_predecessor_id="cdu_column")))
    assert json.loads(ron.with_suffix(".json").read_text(encoding="utf-8")) == pk.parse_ron(ron.read_text("utf-8"))


def test_kit_too_tall_is_refused_and_writes_nothing(kit_root):
    doc = kd.KitDocument.from_kit(pk.load_kits(kit_root), "cdu_column")
    doc.set_field("game_height_m", kd.MAX_HEIGHT_M + 1)
    before = _files(kit_root)
    with pytest.raises(ValueError, match="Height"):
        doc.publish("tall", root=kit_root)
    assert _files(kit_root) == before


def test_kit_limits_match_the_game():
    rust = _rust("src/render/pixel_world/equipment_kits.rs")
    low, high = re.search(r"\((\d+)\.\.=(\d+)\)\.contains\(&w\)", rust).groups()
    assert (int(low), int(high)) == (1, variants.MAX_BAYS)
    assert float(re.search(r"game_height_m <= ([\d.]+)", rust)[1]) == kd.MAX_HEIGHT_M


# ---- material ----------------------------------------------------------------------------------


@pytest.fixture
def materials(tmp_path, monkeypatch):
    for module in (mp, mt, ml, pk, study_equipment, surface_rules):
        monkeypatch.setattr(module, "repo_root", lambda: tmp_path)
    draw = mt.draw_profile
    monkeypatch.setattr(mt, "draw_profile", lambda p, *, size=32, albedo=None: draw(p, size=32, albedo=albedo))
    return tmp_path


def test_material_good_picture_reads_back_equal(materials):
    source = materials/"mine.png"
    Image.new("RGB", (64, 64), (9, 200, 9)).save(source)
    lib = ml.MaterialLibrary()
    lib.create("yard_brick", "brick")
    lib.use_image("yard_brick", source)
    with Image.open(mt.texture_dir("yard_brick")/"albedo.png") as read, Image.open(source) as own:
        assert read.tobytes() == own.convert("RGB").tobytes()
    assert "yard_brick" in json.loads(mp.registry_path().read_text(encoding="utf-8"))["profiles"]


def test_material_bad_picture_and_name_are_refused(materials):
    lib = ml.MaterialLibrary()
    with pytest.raises(ValueError):
        lib.create("Yard Brick", "brick")
    lib.create("yard_brick", "brick")
    before = _files(materials)
    Image.new("RGB", (8, 8)).save(materials.parent/f"{materials.name}_small.png")
    with pytest.raises(ValueError, match="16 pixels"):
        lib.use_image("yard_brick", materials.parent/f"{materials.name}_small.png")
    assert _files(materials) == before


def test_material_ids_the_studio_allows_are_ids_the_game_allows():
    rust = _rust("src/render/pixel_world/equipment_kits.rs")
    assert 'id.len() <= 64 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b\'_\')' in rust
    assert ml._ID.pattern == r"[a-z0-9_]{1,64}"
    assert '.join(id).join("albedo.png")' in rust


# ---- vehicle -----------------------------------------------------------------------------------


@pytest.fixture
def garage(tmp_path, monkeypatch):
    folder = tmp_path/"grammar"
    folder.mkdir()
    for path in vd.grammar_dir().glob("*.ron"):
        shutil.copy(path, folder/path.name)
    monkeypatch.setattr(vd, "grammar_dir", lambda: folder)
    monkeypatch.setattr(vd, "drafts_root", lambda: tmp_path/"drafts")
    return folder


def test_vehicle_good_publish_reads_back_equal(garage):
    doc = vd.VehicleDocument.open("civ_truck_01")
    doc.resize("length_m", 7.5)
    wanted = json.loads(json.dumps(doc.value))
    path = doc.publish()
    read = json.loads(json.dumps(vd.parse(path.read_text(encoding="utf-8"))))
    assert read == {k: v for k, v in wanted.items() if v is not None}
    assert read["proportions"]["length_m"] == 7.5 and not list(garage.glob("*.tmp"))


def test_vehicle_without_running_gear_is_refused(garage):
    doc = vd.VehicleDocument.open("civ_truck_01")
    doc.remove_part("wheels")
    before = _files(garage)
    with pytest.raises(ValueError):
        doc.publish()
    assert _files(garage) == before


def test_vehicle_attach_points_match_the_game():
    rust = _rust("src/presentation/vehicle_grammar/validate.rs")
    listed = re.search(r"REQUIRED_SOCKETS_COMMON: &\[SocketName\] = &\[(.*?)\];", rust, re.S)[1]
    snake = lambda name: re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()
    assert [snake(n) for n in re.findall(r"SocketName::(\w+)", listed)] == list(vd._COMMON_SOCKETS)
    families = re.search(r"REQUIRED_FAMILIES: &\[&str\] = &\[(.*?)\];", rust, re.S)[1]
    assert set(re.findall(r'"(\w+)"', families)) <= set(vd.families())


# ---- street lamp -------------------------------------------------------------------------------
# The Studio has no lamp publish. The shipped file is edited by hand, so it is checked here.


def _lamp_problems(pack):
    rust = _rust("src/render/pixel_world/street_lamps.rs")
    loader = rust[rust.index("pub fn load_style_pack"):rust.index("pub(crate) fn load_street_lamp_styles")]
    known = set(re.findall(r'row\.get\("(\w+)"\)', loader))
    out = []
    for name, row in pack["styles"].items():
        out += [f"{name}: the game ignores {key}" for key in sorted(set(row) - known)]
        if not re.fullmatch(r"#?[0-9a-fA-F]{6}", row.get("colour", "#000000")):
            out.append(f"{name}: the game ignores the colour")
    return out


def test_lamp_shipped_pack_is_read_whole():
    pack = json.loads((repo_root()/street_lamp_preview.STYLE_PACK).read_text(encoding="utf-8"))
    assert street_lamp_preview.STYLE_PACK in _rust("src/render/pixel_world/street_lamps.rs")
    assert pack["styles"] and _lamp_problems(pack) == []


def test_lamp_misspelled_key_is_found():
    assert _lamp_problems(dict(styles=dict(paved=dict(pole_height=6, colour="red")))) == [
        "paved: the game ignores pole_height", "paved: the game ignores the colour"]


# ---- vehicle role ------------------------------------------------------------------------------


def test_vehicle_role_good_and_bad_file(tmp_path, monkeypatch):
    rust = _rust("src/presentation/vehicle_roles.rs")
    source = vehicle_roles.path()
    assert source.relative_to(repo_root()).as_posix() in rust
    version = int(re.search(r"file\.schema_version != (\d+)", rust).group(1))
    path = tmp_path / source.name
    shutil.copyfile(source, path)
    monkeypatch.setattr(vehicle_roles, "path", lambda: path)
    monkeypatch.setattr(vehicle_roles, "draft_path", lambda: tmp_path / "draft.json")
    doc = vehicle_roles.RoleDocument.open()
    replacement = doc.family("cargo_heavy")
    assert doc.give("cargo_light", replacement, "truck")
    doc.publish()
    assert vehicle_roles.RoleDocument.open().family("cargo_light") == replacement

    text = path.read_text(encoding="utf-8")
    path.write_text(text.replace(f"schema_version: {version}", f"schema_version: {version + 1}", 1),
                    encoding="utf-8")
    with pytest.raises(ValueError, match=f"schema_version must be {version}"):
        vehicle_roles.RoleDocument.open()
