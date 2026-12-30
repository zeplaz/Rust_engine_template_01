"""Dense Studio geometry for GPU-OCCLUSION. Run from repository root.

python tools/sim_review/urban_gpu.py --view close --run
python tools/sim_review/urban_gpu.py --view close --run --occlusion

Repeat with --view wide. The existing diagnostic tests rays to instance
centres against chunk boxes. It does not establish safe depth rejection.
"""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/mcp/python"))
from rust_engine_mcp import game_test as gt, studio_promote
from rust_engine_mcp.design_study import Study


def district():
    # Five rows of five 24 m towers with 8 m gaps. One gameplay tile
    # contains four 4 m bays, so the gaps stay open in the facade geometry
    # while the coarse placement mask stays contiguous.
    edits = []
    for y in range(40):
        for x in range(40):
            lane = x % 8 in (0, 7) or y % 8 in (0, 7)
            height = 6 + (3 * (x // 8) + 2 * (y // 8)) % 7
            edits.append((x, y, 0 if lane else height))
    # Use an existing catalog host for Studio's five comparison slots.
    # This is a facade stress fixture, not a residential economy scenario.
    return Study(shape="Block", width=40, depth=40, floors=10,
                 catalog_id="industrial_fuel_refinery", occupancy=80,
                 density=0, edits=tuple(edits))


def prepare(view, occlusion):
    study = district()
    name = f"urban_gpu_{view}_{'probe' if occlusion else 'base'}"
    folder, expected = gt.prepare(study, name)
    check = studio_promote.studio_package_check(folder)
    if check is not None and not check["ok"]:
        raise ValueError(check["verdicts"])
    package = json.loads((folder / "building_bays.json").read_text(encoding="utf-8"))
    cells = package["cells"]
    if {(c["x"], c["y"]): c["floors"] for c in cells} != study.heights():
        raise ValueError("Studio export changed the tower profile")
    # Slot 0 is a height-limited massing preview. Centre the close view
    # on slot 1, the fully constructed copy, rather than the preview.
    if view == "close":
        x, y = expected["placements"][0]["origin"]
        w, d = gt.footprint_tiles(study)
        (folder / "capture_focus.txt").write_text(
            f"{x + w / 2},{y + d / 2},64", encoding="utf-8")
    print(json.dumps(dict(folder=str(folder), package_hash=expected["package_hash"],
                          check=check, cells=len(cells),
                          focus=(folder / "capture_focus.txt").read_text())), flush=True)
    return folder


def report(dump, occlusion):
    world = dump["pixel_world"]
    if world.get("site_occlusion_cull") != occlusion:
        raise ValueError("Requested occlusion mode was not recorded")
    candidates = world["site_instances_submitted"] + world["site_instances_occluded"]
    if candidates < 1000 or world["site_live_chunks"] < 2:
        raise ValueError("Insufficient live instanced geometry for this benchmark")
    return dict(candidates=candidates, centre_ray_rejections=world["site_instances_occluded"],
                chunks=world["site_live_chunks"], **{
                    key: dump["perf"][key] for key in ("avg_ms", "p95_ms", "samples")})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--view", choices=("wide", "close"), default="close")
    parser.add_argument("--occlusion", action="store_true", help="Enable approximate CPU probe")
    parser.add_argument("--run", action="store_true", help="Run the wrapped Studio playcheck")
    parser.add_argument("--build", action="store_true", help="Build before capture")
    args = parser.parse_args()
    folder = prepare(args.view, args.occlusion)
    if not args.run:
        return
    env = gt.environment(folder, os.environ)
    for key in ("RUST_ENGINE_NO_SITE_DRAW", "RUST_ENGINE_SITE_PAN", "RUST_ENGINE_SITE_OCCLUSION",
                "RUST_ENGINE_DUMP_SAVE", "RUST_ENGINE_DUMP_LOAD", "RUST_ENGINE_NO_SHADOWS"):
        env.pop(key, None)
    env.update(RUST_ENGINE_SIM_DUMP="1", GPU_PASS_DIAG="1")
    if args.occlusion:
        env["RUST_ENGINE_SITE_OCCLUSION"] = "1"
    output = folder / "sim_run_dump.json"
    before = output.stat().st_mtime_ns if output.exists() else None
    subprocess.run(gt.command(build=args.build, artifact_dir=folder), env=env, cwd=ROOT, check=True)
    if output.stat().st_mtime_ns == before:
        raise ValueError("Stale benchmark dump")
    print(json.dumps(report(json.loads(output.read_text(encoding="utf-8")), args.occlusion)))


if __name__ == "__main__":
    main()
