"""module_vehicle: job schema, op registration, plan sizes and sockets, GLB check. No Blender."""

from __future__ import annotations

import json
import struct

import jsonschema
import pytest

from rust_engine_mcp import blender_runner, ron_lite, schemas, vehicle_geometry
from rust_engine_mcp.paths import repo_root

FAMILIES = sorted(p.stem for p in (repo_root() / vehicle_geometry.GRAMMAR_DIR).glob("*.ron"))
EXAMPLES = repo_root() / "tools" / "mcp" / "schemas" / "examples"
# Door mirrors and their arms. A vehicle's stated width leaves mirrors out.
MIRRORS = {"civ_truck_01": {f"implement_cab_glass_{i}" for i in range(6, 10)}}


def _params(family: str) -> dict:
    rel = f"{vehicle_geometry.GRAMMAR_DIR}/{family}.ron"
    return {"grammar": rel, "seed": ron_lite.load_path(repo_root() / rel)["seed"]}


def _plan(family: str) -> dict:
    return vehicle_geometry.plan_vehicle(_params(family), repo_root())


@pytest.mark.parametrize("family", FAMILIES)
def test_vehicle_plan_fits_grammar_and_stands_on_ground(family):
    grammar = ron_lite.load_path(repo_root() / vehicle_geometry.GRAMMAR_DIR / f"{family}.ron")
    schemas.validate_vehicle_grammar(grammar)
    plan = _plan(family)
    lo, hi = plan["bounds_m"]
    assert lo[1] == pytest.approx(grammar["ground_contact_y"], abs=1e-6)
    size = grammar["proportions"]
    slack = grammar["voxel_resolution_m"]
    # A gun may overhang the hull (spg_01), so length is measured without it.
    xs = [p["origin"][0] + v[0] for p in plan["parts"] if p["name"] != "barrel" for v in p["verts"]]
    assert max(xs) - min(xs) <= size["length_m"] + slack
    mirrors = MIRRORS.get(family, set())
    assert mirrors <= {p["name"] for p in plan["parts"]}
    zs = [p["origin"][2] + v[2] for p in plan["parts"] if p["name"] not in mirrors for v in p["verts"]]
    assert max(zs) - min(zs) <= size["width_m"] + slack
    assert hi[1] - lo[1] <= size["height_m"] + slack
    assert {s["name"] for s in plan["sockets"]} == {s["name"] for s in grammar["sockets"]}
    assert _plan(family) == plan


def test_vehicle_plan_parts_for_tracked_and_wheeled():
    tank = {p["name"]: p for p in _plan("mbt_01")["parts"]}
    assert {"chassis", "hull", "turret", "barrel", "track_l", "track_r"} <= set(tank)
    assert tank["turret"]["origin"] == [-0.3, 1.3, 0.0]
    truck = [p["name"] for p in _plan("civ_truck_01")["parts"]]
    assert "cab" in truck
    assert sum(n.startswith("wheel_") for n in truck) == 4


@pytest.mark.parametrize("seed", [None, True, 1.5, "12001", 7])
def test_vehicle_plan_refuses_unseeded_or_other_seed(seed):
    params = _params("mbt_01")
    params["seed"] = seed
    with pytest.raises(ValueError, match="seed"):
        vehicle_geometry.plan_vehicle(params, repo_root())


def test_vehicle_job_examples_validate_and_schema_needs_seed():
    jobs = sorted(EXAMPLES.glob("vehicle_*_run001.json"))
    assert jobs
    for path in jobs:
        job = json.loads(path.read_text(encoding="utf-8"))
        schemas.validate_geometry_job(job)
        schemas.validate_asset_spec(
            json.loads((repo_root() / job["spec_ref"]).read_text(encoding="utf-8"))
        )
        vehicle_geometry.plan_vehicle(job["params"], repo_root())
        del job["params"]["seed"]
        with pytest.raises(jsonschema.ValidationError):
            schemas.validate_geometry_job(job)


def test_vehicle_op_is_registered_and_self_exports():
    source = (repo_root() / "tools/mcp/blender/scripts/run_job.py").read_text(encoding="utf-8")
    assert '"module_vehicle": module_vehicle.build' in source
    assert '_SELF_EXPORT_OPS = frozenset({"module_variant_merge", "module_vehicle"})' in source


def test_vehicle_runner_refuses_wrong_seed_before_blender(tmp_path, monkeypatch):
    monkeypatch.setattr(blender_runner.subprocess, "run", lambda *a, **k: pytest.fail("ran Blender"))
    job = json.loads((EXAMPLES / "vehicle_mbt_01_run001.json").read_text(encoding="utf-8"))
    job["params"]["seed"] += 1
    path = tmp_path / "job.json"
    path.write_text(json.dumps(job), encoding="utf-8")
    with pytest.raises(ValueError, match="seed"):
        blender_runner.run_geometry_job(path)


def _glb(tmp_path, plan: dict, *, drop_socket: str = "", lift: float = 0.0):
    """The GLB JSON the op should export for ``plan`` (bounds only, no buffers)."""
    nodes, meshes, accessors = [], [], []
    for i, part in enumerate(plan["parts"]):
        accessors.append({
            "min": [min(v[k] for v in part["verts"]) for k in range(3)],
            "max": [max(v[k] for v in part["verts"]) for k in range(3)],
        })
        meshes.append({"primitives": [{"attributes": {"POSITION": i}}]})
        x, y, z = part["origin"]
        nodes.append({"name": part["name"], "mesh": i, "translation": [x, y + lift, z]})
    nodes += [
        {"name": f"socket_{s['name']}", "translation": s["translation"]}
        for s in plan["sockets"]
        if s["name"] != drop_socket
    ]
    body = json.dumps({
        "nodes": nodes,
        "meshes": meshes,
        "accessors": accessors,
        "materials": [{"name": n} for n in plan["materials"]],
    }).encode()
    path = tmp_path / "model.glb"
    path.write_bytes(struct.pack("<4sIII4s", b"glTF", 2, 20 + len(body), len(body), b"JSON") + body)
    return path


def test_vehicle_glb_check(tmp_path):
    plan = _plan("mbt_01")
    assert vehicle_geometry.check_vehicle_glb(_glb(tmp_path, plan), plan) == []
    issues = vehicle_geometry.check_vehicle_glb(_glb(tmp_path, plan, drop_socket="muzzle"), plan)
    assert issues == ["missing socket muzzle"]
    issues = vehicle_geometry.check_vehicle_glb(_glb(tmp_path, plan, lift=0.1), plan)
    assert any(i.startswith("bounds min") for i in issues)
