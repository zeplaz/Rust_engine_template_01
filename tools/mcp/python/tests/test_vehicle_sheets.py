"""Sheets baked from the game's vehicle files: layout, angles, light and repeatability."""

import math
import re
import sys
from pathlib import Path

import jsonschema
import numpy as np
import pytest
from PIL import Image

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_sheets as vs

sys.path.insert(0, str(Path(__file__).parents[2]))
from art_pipeline_suite.vehicle_families_panel import vehicle_massing_qc  # noqa: E402


def cells(picture):
    return [np.asarray(picture.crop((f % 3 * 512, f // 3 * 512, f % 3 * 512 + 512, f // 3 * 512 + 512)), float)
            for f in range(9)]


@pytest.mark.parametrize("family", vs.MILITARY)
def test_a_baked_sheet_fills_its_grid_and_repeats(family, tmp_path, monkeypatch):
    monkeypatch.setattr(vs, "staging", lambda: tmp_path)
    meta = vs.bake(family)
    assert meta["status"] == "staged" and meta["seed"] == vd.VehicleDocument.open(family).value["seed"]
    row = dict(family_id=family, grid=meta["grid"],
               sheets=[dict(variant=s["variant"], path=f"{family}/{s['file']}") for s in meta["sheets"]])
    checked = vehicle_massing_qc(row, repo=tmp_path)
    assert checked["status"] != "fail", checked["issues"]
    assert vs.bake(family) == meta


def test_angles_follow_the_hand_drawn_sheets_and_lamps_stay_bright():
    """Cell 1 drives up the map, cell 3 right, cell 5 toward the viewer: tail lamps show, then headlamps."""
    night = cells(vs.sheet(vd.VehicleDocument.open("recon_01").value, "night"))
    red = [int(((c[..., 0] > 100) & (c[..., 1] < 60)).sum()) for c in night]
    white = [int((c[..., :3].min(-1) > 100).sum()) for c in night]
    assert red[0] > 100 and white[0] == 0 and white[4] > 100 and red[4] < red[0] / 5
    lit = np.argwhere(night[2][..., :3].min(-1) > 100)[:, 1].mean()
    assert lit > 256 and not night[8].any()


@pytest.mark.parametrize("family", vs.MILITARY)
def test_hull_and_turret_line_up_at_every_heading_and_aim(family):
    """Laid over each other as the game does it, they match the whole vehicle with its turret turned."""
    data = vd.VehicleDocument.open(family).value
    size, pivot = data["proportions"], np.array(data["turret"]["pivot_m"])
    hulls = [c[1::2, 1::2, 3] > 128 for c in cells(vs.sheet(data, "empty", "hull"))]
    sheet, ahead = np.asarray(vs.sheet(data, "empty", "turret"))[..., 3] > 128, vs.forward(data) * 256
    scale = 256 / (max(size["length_m"], size["width_m"]) * vs.PAD) * vs.fit(data)
    middle = np.array([128, 128 + (data["ground_contact_y"] + size["height_m"]) / 2 * .866 * scale])
    for hull in range(8):
        for aim in range(16):
            layered = hulls[hull].copy()
            turn = hull * math.tau / 8
            down, right = round(-math.cos(turn) * ahead * .5), round(math.sin(turn) * ahead)
            cell = sheet[aim // 4 * 256:aim // 4 * 256 + 256, aim % 4 * 256:aim % 4 * 256 + 256]
            layered |= np.roll(cell, (down, right), (0, 1))
            yaw = -(aim / 16 - hull / 8) * math.tau
            spin = np.array([[math.cos(yaw), 0, math.sin(yaw)], [0, 1, 0], [-math.sin(yaw), 0, math.cos(yaw)]])
            quads = [((p - pivot) @ spin.T + pivot, np.asarray(n) @ spin.T, c, part) if (part in vs.TURRET or part.startswith(vd.IMPLEMENT) and vd.on_house(data, part[len(vd.IMPLEMENT):])) else (p, n, c, part)
                     for p, n, c, part in vd.mesh(data, "empty")]
            whole = vd.render(vd.project(quads, hull), (256, 256), middle, scale)[0][..., 3] > 128
            assert (layered != whole).sum() < whole.sum() * .03, f"{family}: hull {hull}, aim {aim}"


def test_install_pins_accepted_sheets_and_refuses_stale_or_edited_ones(tmp_path, monkeypatch):
    import json
    import shutil
    from rust_engine_mcp.paths import repo_root
    staged = tmp_path / "staged"
    monkeypatch.setattr(vs, "staging", lambda: staged)
    vs.bake("mbt_01")
    grammar = tmp_path / "assets/configs/vehicles/grammar/mbt_01.ron"
    grammar.parent.mkdir(parents=True)
    shutil.copyfile(repo_root() / "assets/configs/vehicles/grammar/mbt_01.ron", grammar)
    spec = tmp_path / vs.SPEC
    spec.write_text(json.dumps({"families": [{"family_id": "bus_01"}]}), encoding="utf-8")
    before = (repo_root() / vs.CATALOG).read_bytes().replace(b"\r\n", b"\n").decode("utf-8")
    (tmp_path / vs.CATALOG).write_text(before, encoding="utf-8", newline="\n")
    entry = vs.install("mbt_01", tmp_path)
    assert vs.install("mbt_01", tmp_path) == entry
    assert json.loads(spec.read_text(encoding="utf-8"))["families"] == [{"family_id": "bus_01"}, entry]
    assert all((tmp_path / row["path"]).is_file() for row in entry["sheets"])

    after = (tmp_path / vs.CATALOG).read_text(encoding="utf-8")
    assert 'aims: 16, forward: 0.0' in after and after.count("turret: Some(") >= 1
    cut = lambda text: re.sub(r'\(\n\s+id: "mbt_01".*?\n    \),', "", text, flags=re.S)
    assert cut(after) == cut(before), "another vehicle changed"
    assert all((tmp_path / row["path"]).is_file() for row in entry["turret"]["sheets"])
    schema = json.loads((repo_root() / "tools/mcp/schemas/vehicle_family_spec_v1.schema.json").read_text(encoding="utf-8"))
    jsonschema.validate(entry, schema["properties"]["families"]["items"])

    picture = staged / "mbt_01" / "tile_map_mbt_01_turret_night.png"
    good = picture.read_bytes()
    picture.write_bytes(good + b"x")
    with pytest.raises(ValueError, match="not the sheet that was reviewed"):
        vs.install("mbt_01", tmp_path)
    picture.write_bytes(good)
    grammar.write_bytes(grammar.read_bytes() + b"\n")
    with pytest.raises(ValueError, match="Bake and review"):
        vs.install("mbt_01", tmp_path)


def test_install_keeps_a_loaded_sheet_apart_from_the_empty_one(tmp_path, monkeypatch):
    import hashlib
    import json
    import shutil
    from rust_engine_mcp.paths import repo_root
    staged = tmp_path / "staged"
    monkeypatch.setattr(vs, "staging", lambda: staged)
    meta = vs.bake("mbt_01")
    for row in list(meta["sheets"]):
        light = row["lighting"]
        name = f"tile_map_mbt_01_full_{light}.png"
        content = f"loaded {light}".encode()
        (staged / "mbt_01" / name).write_bytes(content)
        meta["sheets"].append(dict(variant=f"full_{light}", load="full", lighting=light, file=name,
                                   sha256=hashlib.sha256(content).hexdigest()))
    (staged / "mbt_01" / "atlas_meta.json").write_text(json.dumps(meta), encoding="utf-8")
    grammar = tmp_path / "assets/configs/vehicles/grammar/mbt_01.ron"
    grammar.parent.mkdir(parents=True)
    shutil.copyfile(repo_root() / "assets/configs/vehicles/grammar/mbt_01.ron", grammar)
    (tmp_path / vs.SPEC).write_text(json.dumps({"families": []}), encoding="utf-8")
    shutil.copyfile(repo_root() / vs.CATALOG, tmp_path / vs.CATALOG)

    entry = vs.install("mbt_01", tmp_path)

    assert entry["engine_reuse"] == []
    catalog = (tmp_path / vs.CATALOG).read_text(encoding="utf-8")
    block = re.search(r'id: "mbt_01".*?turret:', catalog, re.S)[0]
    served = {(load, light): path for load, light, path in
              re.findall(r'load: "(\w+)", lighting: "(\w+)", path: "([^"]+)"', block)}
    assert served == {(row["load"], row["lighting"]): row["path"].removeprefix("assets/") for row in entry["sheets"]}
    assert len(set(served.values())) == 4
    for row in entry["sheets"]:
        assert hashlib.sha256((tmp_path / row["path"]).read_bytes()).hexdigest() == row["sha256"]


def test_shipped_military_sheets_match_todays_vehicle_files():
    """Fails when a vehicle's shape changes and its 2D sheet was not baked again."""
    import hashlib
    import json
    from rust_engine_mcp.paths import repo_root
    rows = json.loads((repo_root() / vs.SPEC).read_text(encoding="utf-8"))["families"]
    baked = {row["family_id"]: row["bake"] for row in rows if "bake" in row}
    # Ural and bus join them once their sheets are accepted in the Studio.
    assert set(vs.MILITARY) <= set(baked) <= set(vs.KINDS)
    for family, bake in baked.items():
        text = (repo_root() / bake["grammar"]).read_text(encoding="utf-8")
        assert vd.parse(text)["seed"] == bake["seed"]
        staged = json.loads((vs.repo_root() / "assets/staging/vehicle_sheets" / family / "atlas_meta.json").read_text(encoding="utf-8"))
        assert staged["grammar_sha256"] == bake["grammar_sha256"]
        assert hashlib.sha256((repo_root() / bake["grammar"]).read_bytes()).hexdigest() == bake["grammar_sha256"], (
            f"{family}: bake, review and install its sheets again")


MACHINES = ("dozer_01", "excavator_01", "loader_01", "grader_01")


@pytest.mark.parametrize("family", MACHINES)
def test_a_machine_bakes_eight_directions_the_same_way_twice(family, tmp_path, monkeypatch):
    monkeypatch.setattr(vs, "staging", lambda: tmp_path)
    meta = vs.bake(family)
    pictures = {path.name: path.read_bytes() for path in (tmp_path / family).iterdir()}
    assert vs.bake(family) == meta
    assert pictures == {path.name: path.read_bytes() for path in (tmp_path / family).iterdir()}
    row = dict(family_id=family, grid=meta["grid"],
               sheets=[dict(variant=s["variant"], path=f"{family}/{s['file']}") for s in meta["sheets"]])
    checked = vehicle_massing_qc(row, repo=tmp_path)
    assert checked["status"] != "fail", checked["issues"]


def test_a_trial_shape_file_bakes_beside_itself(tmp_path, monkeypatch):
    monkeypatch.setattr(vs, "staging", lambda: tmp_path)
    shipped = (vd.grammar_dir() / "grader_01.ron").read_bytes()
    trial = tmp_path / "grader_01_trial"
    trial.mkdir()
    (trial / "grader_01.ron").write_bytes(shipped.replace(b"seed: 16004", b"seed: 1"))
    assert vs.bake("grader_01", "trial")["seed"] == 1
    assert (trial / "tile_map_grader_01_empty_midday.png").is_file()
    assert not (tmp_path / "grader_01").exists()
    assert (vd.grammar_dir() / "grader_01.ron").read_bytes() == shipped


def _game_copy(tmp_path, family, monkeypatch, loads=("empty",)):
    """A staged bake of ``family`` and a copy of the game files ``install`` writes."""
    import hashlib
    import json
    import shutil
    from rust_engine_mcp.paths import repo_root
    staged = tmp_path / "staged"
    monkeypatch.setattr(vs, "staging", lambda: staged)
    meta = vs.bake(family)
    if "full" in loads:
        data = vd.VehicleDocument.open(family).value
        for light, state in (("midday", "full"), ("night", "night_full")):
            path = staged / family / f"tile_map_{family}_full_{light}.png"
            vs.sheet(data, state).save(path, optimize=True)
            meta["sheets"].append(dict(variant=f"full_{light}", load="full", lighting=light, file=path.name,
                                       sha256=hashlib.sha256(path.read_bytes()).hexdigest()))
        (staged / family / "atlas_meta.json").write_text(json.dumps(meta), encoding="utf-8")
    root = tmp_path / "game"
    grammar = root / f"assets/configs/vehicles/grammar/{family}.ron"
    grammar.parent.mkdir(parents=True)
    shutil.copyfile(repo_root() / f"assets/configs/vehicles/grammar/{family}.ron", grammar)
    (root / vs.SPEC).write_text(json.dumps({"families": []}), encoding="utf-8")
    shutil.copyfile(repo_root() / vs.CATALOG, root / vs.CATALOG)
    return root


def _files(root):
    return {path.relative_to(root).as_posix(): path.read_bytes() for path in root.rglob("*") if path.is_file()}


@pytest.mark.parametrize("family", ("ural_01", "bus_01"))
def test_install_takes_the_truck_and_bus_and_gives_the_catalog_their_grid(family, tmp_path, monkeypatch):
    root = _game_copy(tmp_path, family, monkeypatch, loads=("empty", "full"))
    before = (root / vs.CATALOG).read_text(encoding="utf-8")
    entry = vs.install(family, root)
    after = (root / vs.CATALOG).read_text(encoding="utf-8")
    block = lambda text: re.search(rf'\(\n\s+id: "{family}".*?\n    \),', text, re.S)[0]
    assert "columns: 3," in block(after) and "rows: 3," in block(after)
    assert len(set(re.findall(r'path: "([^"]+)"', block(after)))) == 4
    assert after.replace(block(after), "") == before.replace(block(before), ""), "another vehicle changed"
    assert all((root / row["path"]).is_file() for row in entry["sheets"])


@pytest.mark.parametrize("fault, message", [
    ("unknown", "not a vehicle the installer knows"),
    ("no_catalog_row", "missing from the game's vehicle catalog"),
    ("wrong_kind", "does not list"),
    ("no_night", "day and for night"),
    ("missing_picture", "tile_map"),
])
def test_a_refused_install_writes_nothing(fault, message, tmp_path, monkeypatch):
    import json
    family = "grader_01" if fault == "unknown" else "ural_01"
    root = _game_copy(tmp_path, family, monkeypatch)
    staged = vs.staging() / family
    catalog = root / vs.CATALOG
    if fault == "no_catalog_row":
        catalog.write_bytes(catalog.read_bytes().replace(b'id: "ural_01"', b'id: "other"'))
    elif fault == "wrong_kind":
        catalog.write_bytes(catalog.read_bytes().replace(b'kind: "truck"', b'kind: "bus"'))
    elif fault == "no_night":
        meta = json.loads((staged / "atlas_meta.json").read_text(encoding="utf-8"))
        meta["sheets"] = meta["sheets"][:1]
        (staged / "atlas_meta.json").write_text(json.dumps(meta), encoding="utf-8")
    elif fault == "missing_picture":
        (staged / f"tile_map_{family}_empty_night.png").unlink()
    before = _files(root)
    with pytest.raises((ValueError, FileNotFoundError), match=message):
        vs.install(family, root)
    assert _files(root) == before
    assert not (root / "assets/textures").exists()


@pytest.mark.parametrize("family", MACHINES + vs.MILITARY)
def test_a_second_pose_is_listed_beside_an_unchanged_rest_pose(family, tmp_path, monkeypatch):
    import hashlib
    import json
    monkeypatch.setattr(vs, "staging", lambda: tmp_path)
    folder = tmp_path / family
    one = vs.bake(family)
    before = {path.name: path.read_bytes() for path in folder.iterdir() if path.suffix == ".png"}
    two = vs.bake(family, working=True)
    assert json.loads((folder / "atlas_meta.json").read_text(encoding="utf-8")) == two
    assert "working" not in one and {k: v for k, v in two.items() if k != "working"} == one
    assert before == {name: (folder / name).read_bytes() for name in before}

    working = two["working"]
    rest = two["turret"]["sheets"] if working["layer"] == "turret" else two["sheets"]
    assert [row["lighting"] for row in working["sheets"]] == ["midday", "night"] == [row["lighting"] for row in rest]
    grid = vs.AIMS if working["layer"] == "turret" else two["grid"]
    size, columns = grid["tile_px"], grid["columns"]
    for row, still in zip(working["sheets"], rest):
        assert hashlib.sha256((folder / row["file"]).read_bytes()).hexdigest() == row["sha256"]
        moved, at_rest = (np.asarray(Image.open(folder / r["file"]).convert("RGBA"), int) for r in (row, still))
        assert moved.shape == at_rest.shape
        changed = np.abs(moved - at_rest).max(-1) > 16
        for f in range(grid["facings"]):
            y, x = f // columns * size, f % columns * size
            assert changed[y:y + size, x:x + size].any(), f"{family} {row['lighting']}: direction {f + 1} looks the same"


@pytest.mark.parametrize("family", MACHINES + vs.MILITARY)
def test_a_second_pose_moves_only_what_the_split_sheet_redraws(family):
    data = vd.VehicleDocument.open(family).value
    pose = vs.second_pose(data)
    rest, work = vs.shaded(data, "empty"), vs.shaded(data, "empty", **pose)
    moved = {a[3] for a, b in zip(rest, work, strict=True) if not np.allclose(a[0], b[0])}
    assert moved
    if data.get("turret"):
        assert all(vs._aims(data, part) for part in moved), "the shared hull sheet would be wrong"


def test_machines_at_work_dig_or_lift_and_guns_recoil():
    def low(family, name, pose=True):
        data = vd.VehicleDocument.open(family).value
        quads = vs.shaded(data, "empty", **(vs.second_pose(data) if pose else {}))
        return min(q[0][:, 1].min() for q in quads if q[3] == name)
    for family, name in (("dozer_01", "blade"), ("grader_01", "moldboard")):
        assert -.3 < low(family, vd.IMPLEMENT + name) < 0
    for family in ("excavator_01", "loader_01"):
        assert low(family, vd.IMPLEMENT + "bucket") > low(family, vd.IMPLEMENT + "bucket", False) + 1
    source = (vs.repo_root() / "src/render/pixel_world/military.rs").read_text(encoding="utf-8")
    assert float(re.search(r"const RECOIL_M: f32 = ([\d.]+);", source)[1]) == vs.RECOIL_M


def test_a_vehicle_without_a_second_pose_is_refused_before_anything_is_written(tmp_path, monkeypatch):
    monkeypatch.setattr(vs, "staging", lambda: tmp_path)
    with pytest.raises(ValueError, match="no working pose"):
        vs.bake("ural_01", working=True)
    assert not list(tmp_path.rglob("*.png"))


def test_install_leaves_the_second_pose_in_staging(tmp_path, monkeypatch):
    root = _game_copy(tmp_path, "mbt_01", monkeypatch)
    entry, writes = vs.plan_install("mbt_01", root)
    vs.bake("mbt_01", working=True)
    assert vs.plan_install("mbt_01", root) == (entry, writes)
