"""Paths and names that arrive as MCP tool or CLI arguments stay in the allowed folders."""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

pytest.importorskip("mcp")

from rust_engine_mcp import blender_runner, cli, paths, server, sim_charts, tile_pipeline, variant_set
from rust_engine_mcp.assembly import load_style_pack

REPO = paths.repo_root()
EXAMPLES = "tools/mcp/schemas/examples"
BATCH = f"{EXAMPLES}/tile_batch_factory_floor_v1.json"
ESCAPE = "x/../../../outside"


@pytest.fixture
def scratch():
    folder = REPO / "assets/staging/_test_tool_boundary"
    folder.mkdir(parents=True, exist_ok=True)
    yield folder
    shutil.rmtree(folder, ignore_errors=True)


@pytest.fixture
def no_run(monkeypatch: pytest.MonkeyPatch) -> None:
    """A refused value must never reach a process or a job file."""

    def fail(*_args, **_kwargs):
        raise AssertionError("ran past the check")

    monkeypatch.setattr(subprocess, "run", fail)
    monkeypatch.setattr(tile_pipeline, "_run_tile_job_path", fail)
    monkeypatch.setattr(variant_set, "_run_tile_job_path", fail)


def _write(folder: Path, name: str, data: dict) -> str:
    path = folder / name
    path.write_text(json.dumps(data), encoding="utf-8")
    return str(path)


def _example(name: str) -> dict:
    return json.loads((REPO / EXAMPLES / name).read_text(encoding="utf-8"))


def _batch(**changes) -> dict:
    return {**json.loads((REPO / BATCH).read_text(encoding="utf-8")), **changes}


def _variant_set_doc() -> dict:
    return variant_set.load_variant_set(variant_set.example_variant_set_path())


# ---- the shared checks ---------------------------------------------------------------------


@pytest.mark.parametrize("bad", ["", ".", "..", "a/b", "a\\b", "C:x", None])
def test_safe_name_refuses(bad) -> None:
    with pytest.raises(ValueError, match="thing must be a single folder name"):
        paths.safe_name(bad, label="thing")


@pytest.mark.parametrize("bad", ["", ".", "../x.json", "src/lib.rs", "assets/../src/x.json", "assets2/x.json"])
def test_allowed_path_refuses(bad: str) -> None:
    with pytest.raises(ValueError, match=r"thing .*assets/.* of the repository"):
        paths.allowed_path(bad, label="thing")


def test_allowed_path_accepts_relative_and_absolute(tmp_path: Path) -> None:
    want = (REPO / BATCH).resolve()
    assert paths.allowed_path(BATCH, label="p") == want == paths.allowed_path(want, label="p")
    with pytest.raises(ValueError, match="p "):
        paths.allowed_path(tmp_path / "x.json", label="p")


# ---- writes (W rows) -----------------------------------------------------------------------


def test_w1_variant_set_patch(tmp_path: Path, scratch: Path) -> None:
    outside = _write(tmp_path, "set.json", _variant_set_doc())
    before = Path(outside).read_bytes()
    patch = json.dumps([{"op": "add", "path": "/variants/0/tags/-", "value": "checked"}])
    with pytest.raises(ValueError, match="variant_set_path"):
        server.variant_set_patch(outside, patch)
    assert Path(outside).read_bytes() == before
    inside = _write(scratch, "set.json", _variant_set_doc())
    assert json.loads(server.variant_set_patch(inside, patch))["ok"]


@pytest.mark.parametrize("field", ["variant_key", "assembly_id"])
def test_w2_variant_bake(field: str, tmp_path: Path, scratch: Path, no_run: None) -> None:
    doc = _variant_set_doc()
    key = doc["variants"][0]["variant_key"]
    with pytest.raises(ValueError, match="variant_set_path"):
        server.variant_bake(_write(tmp_path, "set.json", doc), key)
    if field == "variant_key":
        doc["variants"][0]["variant_key"] = key = ESCAPE
    else:
        doc["assembly_id"] = ESCAPE
    with pytest.raises(ValueError, match=field):
        server.variant_bake(_write(scratch, "set.json", doc), key)


def test_w3_assembly_build(tmp_path: Path, scratch: Path, no_run: None) -> None:
    snap = _example("assembly_snapshot_rail_warehouse_pilot_v1.json")
    with pytest.raises(ValueError, match="snapshot_path"):
        server.assembly_build_run(_write(tmp_path, "snap.json", snap))
    snap["assembly_id"] = ESCAPE
    bad = _write(scratch, "snap.json", snap)
    with pytest.raises(ValueError, match="assembly_id"):
        server.assembly_build_run(bad)
    assert cli.main(["assembly-build-run", bad]) == 2


def test_w4_atlas_folder(tmp_path: Path, no_run: None) -> None:
    for bad in (str(tmp_path), "utils", "assets/.."):
        with pytest.raises(ValueError, match="folder .* assets/"):
            server.tile_atlas_pack_tool(bad)
    assert cli.main(["tile-atlas-pack", str(tmp_path)]) == 2


@pytest.mark.parametrize(
    "label, change",
    [
        ("atlas.output_png", {"atlas": {"output_png": "../outside.png"}}),
        ("atlas.output_png", {"atlas": {"output_png": "assets/shaders/x.wgsl"}}),
        ("atlas.meta_json", {"atlas": {"meta_json": "../outside.json"}}),
        ("batch_id", {"batch_id": "../../outside"}),
        ("variant_key", {"variants": [{"variant_key": ESCAPE}]}),
        ("variant_key", {"variants": [{"state": ESCAPE}]}),
        ("light_blend", {"light_blend": "../outside.blend"}),
        ("render.light_blend", {"render": {"light_blend": "../outside.blend"}}),
        ("pre_baked_folder", {"pre_baked_folder": ".."}),
        ("assembly_ref.assembly_snapshot", {"assembly_ref": {"assembly_snapshot": "../s.json"}}),
        ("floors", {"assembly_ref": {"footprint": {"floors": 10**9}}}),
    ],
)
def test_w5_w6_w10_batch_content(
    label: str, change: dict, scratch: Path, no_run: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("RUST_ENGINE_TILE_KEYFRAME_HEADLESS", "1")
    path = _write(scratch, "batch.json", _batch(**change))
    for tool in (server.tile_batch_run, server.tile_keyframe_export_tool):
        with pytest.raises(ValueError, match=label):
            tool(path)
    assert cli.main(["tile-batch-run", path]) == 2


def test_every_example_batch_passes_the_check() -> None:
    batches = sorted((REPO / EXAMPLES).glob("tile_batch_*.json"))
    assert batches
    for path in batches:
        assert tile_pipeline.check_tile_batch(path) == path.resolve()


def test_w7_chart_label_and_dump(tmp_path: Path, scratch: Path, no_run: None) -> None:
    dump = _write(scratch, "dump.json", {})
    out = json.loads(server.sim_review_charts(dump, "../../../outside"))
    assert not out["ok"] and "label" in out["error"]
    out = json.loads(server.sim_review_charts(_write(tmp_path, "dump.json", {})))
    assert not out["ok"] and "dump" in out["error"]


def test_w7_charts_all_label(tmp_path: Path) -> None:
    pytest.importorskip("matplotlib")
    script = str(REPO / "tools/sim_review/charts_all.py")
    dump = _write(tmp_path, "dump.json", {"scene": "empty", "seed": 1})

    def run(label: str) -> subprocess.CompletedProcess:
        cmd = [sys.executable, script, "--dump", dump, "--label", label, "--only", "perf"]
        return subprocess.run(cmd, capture_output=True, text=True)

    bad = run("../../../outside")
    assert bad.returncode == 2 and "--label must be a single folder name" in bad.stderr
    good = run("seed1")
    assert good.returncode == 0 and '"skipped"' in good.stdout, good.stderr


def test_w8_geometry_job(tmp_path: Path, scratch: Path, no_run: None) -> None:
    job = _example("wall_job.example.json")
    with pytest.raises(ValueError, match="job_path"):
        server.geometry_run_job(_write(tmp_path, "job.json", job))
    good = Path(_write(scratch, "job.json", job))
    assert blender_runner.check_geometry_job(good) == good.resolve()
    for glb in ("assets/staging/../../outside.glb", str(tmp_path / "x.glb"), "assets/shaders/x.wgsl"):
        bad = _write(scratch, "job.json", {**job, "output": {"glb": glb}})
        with pytest.raises(ValueError, match="output.glb"):
            server.geometry_run_job(bad)
        assert cli.main(["run-geometry", bad]) == 2


# ---- names and reads (N rows) --------------------------------------------------------------


@pytest.mark.parametrize(
    "label, call",
    [
        ("job_id", lambda: server.library_register("..")),
        ("style_pack", lambda: server.assembly_snapshot_generate(style_pack="../x")),
        ("floors", lambda: server.assembly_snapshot_generate(floors=10**9)),
        ("width", lambda: server.assembly_snapshot_generate(footprint="1000000x3")),
        ("batch_id", lambda: server.tile_batch_status("../../..")),
        ("batch_id", lambda: server.tile_atlas_register("../../..")),
        ("batch_json", lambda: server.tile_atlas_register("x", "../x.json")),
        ("glb_path", lambda: server.validate_glb_asset("../x.glb")),
        ("glb_path", lambda: server.validate_asset_report("../x.glb")),
        ("target", lambda: server.validate_report("mcp_job", "../x.json")),
        ("path", lambda: server.grammar_preset_pair_validate_tool(path="../x.json")),
        ("tile_batch_path", lambda: server.tile_batch_validate("../x.json")),
        ("variant_set_path", lambda: server.variant_set_validate("../x.json")),
        ("matrix_path", lambda: server.variant_matrix_expand("../x.yaml")),
        ("path", lambda: server.validate_effect_spec_report("../x.json")),
        ("path", lambda: server.arch_dna_snapshot_brief("../x.json")),
        ("atlas_folder", lambda: server.atlas_meta_brief_tool("../x")),
        ("preset_id", lambda: server.grammar_preset_pair_validate_tool("a/../../x")),
        ("style_pack", lambda: load_style_pack("../x")),
    ],
)
def test_n_rows_refuse(label: str, call) -> None:
    with pytest.raises(ValueError, match=rf"^{label} "):
        call()


def test_n6_list_charts_domain() -> None:
    out = sim_charts.list_charts("..")
    assert not out["ok"] and "domain" in out["error"]
    assert sim_charts.list_charts()["ok"]


# ---- B1: three tools called themselves -----------------------------------------------------


def test_b1_tile_batch_status_answers() -> None:
    assert json.loads(server.tile_batch_status("no_such_batch")) == {
        "batch_id": "no_such_batch",
        "status": "unknown",
    }


def test_b1_tile_batch_run_reaches_the_pipeline(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(tile_pipeline, "tile_batch_run", lambda path: {"ok": True, "path": str(path)})
    assert json.loads(server.tile_batch_run(BATCH))["path"] == str((REPO / BATCH).resolve())


def test_b1_assembly_build_run_reaches_the_pipeline(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(tile_pipeline, "assembly_build_run", lambda path: {"ok": True, "path": str(path)})
    snap = f"{EXAMPLES}/assembly_snapshot_rail_warehouse_pilot_v1.json"
    assert json.loads(server.assembly_build_run(snap))["ok"]
