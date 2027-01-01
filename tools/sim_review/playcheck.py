#!/usr/bin/env python3
"""One real-world play check: build, run the game, capture, score, summarise.

Replaces hand-run build/launch/grep loops. Prints a short summary and writes
debug_runs/sim_review/playcheck_summary.md. The game process is always killed.

    python tools/sim_review/playcheck.py                 # build debug, seed 14046650793090929382
    python tools/sim_review/playcheck.py --no-build --frame 1800 --secs 300
    python tools/sim_review/playcheck.py --release        # release + `sim_dump` feature: real frame times

GPU capture (DBG-04 · DBG-07 · LEGACY render_debug_tools / gea_v2_e4 p248):
  Sets VFX_CAPTURE=1, VFX_CAPTURE_NO_MACRO_ZOOM=1, and writes PNGs under debug_runs/captures/.
  --view voxel  → VFX_CAPTURE_VIEW=voxel (PixelWorld3D: voxel terrain, massing, precip)
  --scene playquad → --test playquad; default capture frame 2000 (past PLAYQUAD_RAIN_DELAY ~1800)
  --scene dam → --test dam (DamFlood benchmark; DF-1 harness / dam.* matrix rows)
  --scene waterlab → --test waterlab (8 rivers + barrier timeline; stills in debug_runs/water_lab/game/)

    python tools/sim_review/playcheck.py --scene playquad --view voxel --no-build --frame 2000
    python tools/sim_review/playcheck.py --scene dam --view voxel --frame 600 --ticks 800 --min-secs 60

  Pair with RUST_ENGINE_SIM_DUMP=1 (always on here) for weather.* / massing_* dump counters.

Frame time is always tracked: the dump's perf section (avg/p50/p95/p99/max, hitches, worst hitch
frames with their top PerfScopes) is scored with build-specific thresholds and drawn on the dashboard.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import json
import shutil
import subprocess
import sys
import time
from pathlib import Path

_REPO = Path(__file__).resolve().parents[2]
_OUT = _REPO / "debug_runs" / "sim_review"
_CAPTURES = _REPO / "debug_runs" / "captures"
_DUMP = _REPO / "debug_runs" / "sim_run_dump.json"
_CAP_META = _CAPTURES / "capture_meta_live.json"
# Keep in sync with src/render/probes/vfx_capture_env.rs
_PLAYQUAD_VOXEL_CAPTURE_FRAME = 2000
_PLAYQUAD_RAIN_DELAY_HINT = 1800
_ANSI = re.compile(r"\x1b\[[0-9;]*m")
_LEVEL = re.compile(r"\s(ERROR|WARN)\s+([\w:]+):\s*(.*)")



def _drop_stale_dump() -> None:
    """Remove the previous run's dump; abort if it cannot go (it would be scored as this run)."""
    if not _DUMP.exists():
        return
    try:
        _DUMP.unlink()
    except OSError as e:
        raise SystemExit(f"playcheck: cannot remove stale dump {_DUMP}: {e}") from e

def _cargo_target_dir() -> Path:
    """Honor CARGO_TARGET_DIR (sandbox / CI) before the repo-local target/."""
    env = os.environ.get("CARGO_TARGET_DIR")
    if env:
        return Path(env)
    return _REPO / "target"


def _exe_path(release: bool) -> Path:
    root = _cargo_target_dir()
    return root / ("release" if release else "debug") / "proc_A_dine01.exe"


def say(msg: str) -> None:
    print(f"[playcheck {time.strftime('%H:%M:%S')}] {msg}", flush=True)


def build(release: bool, spans: bool = False) -> None:
    say(f"cargo build ({'release, sim_dump' if release else 'debug'}) ... first build can take several minutes")
    cmd = ["cargo", "build", "--bin", "proc_A_dine01", "--message-format=short"]
    if release:
        # Shipped release builds have no dump; the non-default `sim_dump` feature adds it back.
        cmd += ["--release", "--features", "sim_dump,perf_spans" if spans else "sim_dump"]
    else:
        # Bevy as a DLL: a rebuild relinks only this crate. The run adds target/debug/deps to PATH.
        # perf_spans: per-system frame cost in the dump (`system_span_ms`).
        cmd += ["--features", "fast_dev,perf_spans"]
    r = subprocess.run(cmd, cwd=_REPO, capture_output=True, text=True)
    errors = [l for l in r.stderr.splitlines() if l.startswith("error")]
    if r.returncode != 0:
        print("BUILD FAILED")
        print("\n".join(errors[:20]))
        sys.exit(1)
    say("build ok")


def dump_tick(since: float) -> int | None:
    try:
        if _DUMP.stat().st_mtime < since:
            return None
        return int(json.loads(_DUMP.read_text(encoding="utf-8"))["tick"])
    except (OSError, ValueError, KeyError, TypeError):
        return None


def capture_ready(capture: Path, started: float, ticks: int, min_secs: int) -> bool:
    try:
        if capture.stat().st_mtime <= started + 1 or time.time() - started < min_secs:
            return False
    except OSError:
        return False
    tick = dump_tick(started)
    return tick is not None and tick >= ticks


# Freeze guard (12-05, 12-06, 12-09: the 16 GB PC hard-froze during game runs, no crash dump).
# Every poll appends one fsync'd line to debug_runs/game_mem.log so the next freeze shows what
# memory looked like right before it; the game playcheck started (only that pid) is stopped when
# free RAM or its own commit crosses these lines. Override with PLAYCHECK_MIN_FREE_GB /
# PLAYCHECK_MAX_GAME_GB.
_MEM_LOG = _REPO / "debug_runs" / "game_mem.log"
_MIN_FREE_GB = float(os.environ.get("PLAYCHECK_MIN_FREE_GB", "1.5"))
_MAX_GAME_GB = float(os.environ.get("PLAYCHECK_MAX_GAME_GB", "8.0"))


def _mem_sample(pid: int) -> tuple[float, float, float] | None:
    """(free GB, game working set GB, game private commit GB), or None without psutil."""
    try:
        import psutil  # optional: playcheck still runs without it
        vm = psutil.virtual_memory()
        mi = psutil.Process(pid).memory_info()
        private = getattr(mi, "private", mi.rss)
        return vm.available / 2**30, mi.rss / 2**30, private / 2**30
    except Exception:
        return None


def _mem_log(line: str) -> None:
    try:
        _MEM_LOG.parent.mkdir(parents=True, exist_ok=True)
        with open(_MEM_LOG, "a", encoding="utf-8") as f:
            f.write(line + "\n")
            f.flush()
            os.fsync(f.fileno())
    except OSError:
        pass


# RUST_ENGINE_STUDIO_VARIANT picks another published refinery, such as the one with a full tank farm.
_STUDIO_VARIANT = os.environ.get("RUST_ENGINE_STUDIO_VARIANT") or "industrial_fuel_refinery.pk7_twin_hc_successor"
_STUDIO_PACKAGE_DIR = _REPO / "assets" / "buildings" / "studio" / _STUDIO_VARIANT / "rev_1"
_STUDIO_PACKAGE = _STUDIO_PACKAGE_DIR / "building_bays.json"
_STUDIO_CATALOG = _STUDIO_VARIANT.split(".")[0]
_STUDIO_PACKAGE_FILES = (
    "building_bays.json",
    "albedo.png",
    "emission_powered.png",
    "emission_brownout.png",
    "emission_off.png",
)
_STUDIO_STOCK = 5000.0
_STUDIO_PLOT_SIDE = 64
_STUDIO_SLOT_GAP = 3
_STUDIO_FEED_MARGIN = 8
_STUDIO_CAPTURE_PX = (1280, 720)
_STUDIO_ZOOM = (1.5, 64.0)
_STUDIO_MASSING_FLOORS = 4


def _studio_footprint(package: dict) -> list[int]:
    bays = max(1, int(package.get("tile_m", 16)) // max(1, int(package.get("bay_m", 4))))
    return [
        max(1, (int(package.get("width", 2)) + bays - 1) // bays),
        max(1, (int(package.get("depth", 2)) + bays - 1) // bays),
    ]


def _studio_slots(footprint: list[int], side: int = _STUDIO_PLOT_SIDE) -> list[tuple[int, int]]:
    """Slot origins in studio_plot::plot_slots order. The pad sits at the world origin."""
    w, d = max(1, footprint[0]), max(1, footprint[1])
    gap = _STUDIO_SLOT_GAP
    for transposed in (False, True):
        slot_w, slot_d = (d, w) if transposed else (w, d)
        width = 3 * slot_w + 2 * gap
        depth = 2 * slot_d + gap
        if width + 2 * _STUDIO_FEED_MARGIN <= side and depth <= side:
            x0, z0 = (side - width) // 2, (side - depth) // 2
            slots = [(x0 + col * (slot_w + gap), z0 + row * (slot_d + gap))
                     for row in range(2) for col in range(3)]
            return [(z, x) for x, z in slots] if transposed else slots
    if w <= side - 2 and d <= side - 2:
        return [((side - w) // 2, (side - d) // 2)]
    return []


def studio_capture_focus(footprint: list[int]) -> str | None:
    """Centre the capture on both plot rows. Matches game_test.capture_focus."""
    w, d = max(1, footprint[0]), max(1, footprint[1])
    slots = _studio_slots([w, d])
    if not slots:
        return None
    x0, z0 = slots[0]
    x1, z1 = slots[-1][0] + w, slots[-1][1] + d
    transposed = len(slots) > 1 and slots[0][0] == slots[1][0]
    margin_x, margin_z = (8, 2 * _STUDIO_FEED_MARGIN) if transposed else (2 * _STUDIO_FEED_MARGIN, 8)
    span_x, span_z = x1 - x0 + margin_x, z1 - z0 + margin_z
    zoom = min(_STUDIO_CAPTURE_PX[0] * 0.9 / span_x, _STUDIO_CAPTURE_PX[1] * 0.8 / span_z)
    zoom = max(_STUDIO_ZOOM[0], min(_STUDIO_ZOOM[1], zoom))
    return f"{(x0 + x1) / 2:.1f},{(z0 + z1) / 2:.1f},{zoom:.1f}"


def studio_massing_columns(package: dict) -> list[dict]:
    """One 16 m column per occupied tile, tallest bay, for slot 0."""
    bays = max(1, int(package.get("tile_m", 16)) // max(1, int(package.get("bay_m", 4))))
    tiles: dict[tuple[int, int], list[int]] = {}
    for cell in package.get("cells") or []:
        local = cell.get("local_tile")
        if isinstance(local, list) and len(local) == 2:
            tx, ty = int(local[0]), int(local[1])
        else:
            tx, ty = int(cell.get("x", 0)) // bays, int(cell.get("y", 0)) // bays
        tiles.setdefault((tx, ty), []).append(max(1, int(cell.get("floors") or 1)))
    return [
        {"tile": [tx, ty], "floors": min(_STUDIO_MASSING_FLOORS, max(hs)),
         "color_kind": "Valid", "weight": round(len(hs) / (bays * bays), 3)}
        for (tx, ty), hs in sorted(tiles.items())
    ]


def _frame_studio_plot(env: dict[str, str], package: dict, footprint: list[int], folder: Path) -> None:
    if not env.get("RUST_ENGINE_STUDIO_MASSING", "").strip():
        massing = folder / "massing_preview.json"
        massing.write_text(json.dumps({
            "schema_version": 1,
            "title": f"studio:{_STUDIO_CATALOG}",
            "presentation_only": True,
            "sim_occupation": False,
            "pilot_id": _STUDIO_CATALOG,
            "massing_columns": studio_massing_columns(package),
        }), encoding="utf-8")
        env["RUST_ENGINE_STUDIO_MASSING"] = str(massing)
    if not env.get("VFX_CAPTURE_FOCUS", "").strip():
        focus = studio_capture_focus(footprint)
        if focus:
            env["VFX_CAPTURE_FOCUS"] = focus


def ensure_studio_plot(env: dict[str, str], scene: str) -> None:
    """Bare `--scene studio` has no Studio request, so the pad stays empty. Seed the shipped refinery."""
    if _scene_cli(scene) != "studio":
        return
    existing = env.get("RUST_ENGINE_STUDIO_PLOT", "").strip()
    if existing:
        request = Path(existing)
        package_path = request.parent / "building_bays.json"
        if request.is_file() and package_path.is_file():
            plot = json.loads(request.read_text(encoding="utf-8"))
            package = json.loads(package_path.read_text(encoding="utf-8"))
            footprint = plot.get("footprint") or _studio_footprint(package)
            _frame_studio_plot(env, package, [int(footprint[0]), int(footprint[1])], request.parent)
        return
    missing = [name for name in _STUDIO_PACKAGE_FILES if not (_STUDIO_PACKAGE_DIR / name).is_file()]
    if missing:
        say(f"studio plot package missing: {', '.join(missing)}")
        return
    folder = _OUT / "studio_default_plot"
    folder.mkdir(parents=True, exist_ok=True)
    for name in _STUDIO_PACKAGE_FILES:
        shutil.copy2(_STUDIO_PACKAGE_DIR / name, folder / name)
    package = json.loads(_STUDIO_PACKAGE.read_text(encoding="utf-8"))
    tiles = _studio_footprint(package)
    stock = {}
    catalog = _REPO / "assets" / "configs" / "buildings" / f"{_STUDIO_CATALOG}.json"
    if catalog.is_file():
        row = json.loads(catalog.read_text(encoding="utf-8"))
        stock = {tag: _STUDIO_STOCK for tag in row.get("consumes_resources") or [] if tag not in ("Labour", "Electricity")}
    if env.get("RUST_ENGINE_REFINERY_ATTACK") in ("loaded", "empty", "heat"):
        # Continuous plot top-ups would replace the inventory under test.
        stock = {}
        x, z = _studio_slots(tiles)[1]
        env.setdefault("VFX_CAPTURE_FOCUS", f"{x + tiles[0]/2},{z + tiles[1]/2},64")
    # The bare role has no package folder. The published successor variant owns the art.
    plot = {"catalog_id": _STUDIO_VARIANT, "footprint": tiles, "stock": stock}
    request = folder / "studio_plot.json"
    request.write_text(json.dumps(plot), encoding="utf-8")
    env["RUST_ENGINE_STUDIO_PLOT"] = str(request)
    rust_log = env.get("RUST_LOG", "")
    if "studio_plot" not in rust_log:
        env["RUST_LOG"] = f"{rust_log},studio_plot=info" if rust_log else "studio_plot=info"
    _frame_studio_plot(env, package, tiles, folder)
    say(f"studio plot seeded from {_STUDIO_VARIANT} footprint {tiles[0]}x{tiles[1]}")


def run_game(
    exe: Path,
    seed: str,
    frame: int,
    secs: int,
    scene: str,
    ticks: int,
    min_secs: int,
    capture_view: str | None,
    scenario: str | None = None,
) -> tuple[list[str], str]:
    env = dict(os.environ)
    ensure_studio_plot(env, scene)
    # DamFlood isolation seed is fixed in harness (77); don't let a random WORLD_GEN_SEED fight it.
    # AD-9 `dam_flood_ad_*` scenarios intentionally vary seeds for band capture.
    scenario_l = (scenario or "").replace("\\", "/").lower()
    ad_band_capture = "dam_flood_ad" in scenario_l
    damish = (not ad_band_capture) and (
        _scene_cli(scene) == "dam"
        or ("dam_flood" in scenario_l or "dam_valley" in scenario_l)
    )
    world_seed = "77" if damish else seed
    env.update({
        "RUST_ENGINE_SIM_DUMP": "1",
        "WORLD_GEN_SEED": world_seed,
        "VFX_CAPTURE": "1",
        "VFX_CAPTURE_FRAME": str(frame),
        "VFX_CAPTURE_NO_MACRO_ZOOM": "1",
        "RUST_BACKTRACE": "1",
    })
    if capture_view:
        env["VFX_CAPTURE_VIEW"] = capture_view
    # `fast_dev` builds load bevy_dylib.dll (next to the exe) and the toolchain's std-*.dll;
    # `cargo run` puts both on PATH itself, a direct launch must too.
    dll_dirs = [Path(exe).parent, Path(exe).parent / "deps"]
    try:
        sysroot = subprocess.run(["rustc", "--print", "sysroot"], capture_output=True, text=True).stdout.strip()
        if sysroot:
            dll_dirs.append(Path(sysroot) / "bin")
            dll_dirs += list((Path(sysroot) / "lib" / "rustlib").glob("*/lib"))
    except OSError:
        pass
    env["PATH"] = os.pathsep.join([str(d) for d in dll_dirs if d.is_dir()] + [env.get("PATH", "")])
    capture = _CAPTURES / "tactical_rtt_live.png"
    started = time.time()
    log_path = _OUT / "playcheck_run.log"
    _OUT.mkdir(parents=True, exist_ok=True)
    with open(log_path, "w", encoding="utf-8", errors="replace") as log:
        # --stay-open: FullCapture must not AppExit before dump ticks / playcheck kill.
        cmd = [str(exe), "--test", _scene_cli(scene), "--stay-open"]
        if scenario:
            cmd.extend(["--scenario", scenario])
        proc = subprocess.Popen(
            cmd, cwd=_REPO, env=env,
            stdout=log, stderr=subprocess.STDOUT,
        )
        say(f"game started pid={proc.pid}; waiting for capture (limit {secs}s), log {log_path}")
        _mem_log(f"{time.strftime('%Y-%m-%d %H:%M:%S')} start pid={proc.pid} scene={scene} scenario={scenario}")
        last_note = started
        outcome = "time limit reached before capture requirements"
        try:
            while time.time() - started < secs:
                m = _mem_sample(proc.pid)
                if m is not None:
                    free, ws, priv = m
                    _mem_log(f"{time.strftime('%H:%M:%S')} t={int(time.time() - started)}s free={free:.2f}GB "
                             f"game_ws={ws:.2f}GB game_private={priv:.2f}GB dump_tick={dump_tick(started)}")
                    if free < _MIN_FREE_GB or priv > _MAX_GAME_GB:
                        why = f"free={free:.2f}GB < {_MIN_FREE_GB}" if free < _MIN_FREE_GB else f"game_private={priv:.2f}GB > {_MAX_GAME_GB}"
                        say(f"MEMORY GUARD: stopping game pid={proc.pid} ({why})")
                        _mem_log(f"{time.strftime('%H:%M:%S')} GUARD STOP pid={proc.pid} {why}")
                        outcome = f"memory guard: {why}"
                        break
                if time.time() - last_note > 30:
                    last_note = time.time()
                    say(f"  {int(time.time() - started)}s, log {log_path.stat().st_size // 1024} KiB")
                if proc.poll() is not None:
                    outcome = f"game exited early ({proc.returncode})"
                    break
                # Captured this run AND the dump reached the requested sim tick: done.
                if capture_ready(capture, started, ticks, min_secs):
                    time.sleep(3)
                    outcome = "complete"
                    break
                time.sleep(2)
        finally:
            say(f"stopping game (exit={proc.poll()})")
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=30)
    text = log_path.read_text(encoding="utf-8", errors="replace")
    return [_ANSI.sub("", l) for l in text.splitlines()], outcome


def summarise_log(lines: list[str]) -> dict:
    panics = [l.strip() for l in lines if "panicked at" in l or "Encountered a panic" in l]
    levels: dict[str, dict[str, int]] = {"ERROR": {}, "WARN": {}}
    for l in lines:
        m = _LEVEL.search(l)
        if not m:
            continue
        lvl, target, msg = m.groups()
        key = f"{target}: {re.sub(r'[0-9]+(\.[0-9]+)?', '#', msg)[:140]}"
        levels[lvl][key] = levels[lvl].get(key, 0) + 1
    return {"panics": panics, "levels": levels}



def perf_lines(perf: dict) -> list[str]:
    if not perf:
        return ["perf: no dump"]
    f = lambda k: float(perf.get(k) or 0)
    out = [
        f"perf [{perf.get('build')}] frames={perf.get('samples')} avg={f('avg_ms'):.1f} p50={f('p50_ms'):.1f} "
        f"p95={f('p95_ms'):.1f} p99={f('p99_ms'):.1f} max={f('max_ms'):.1f} ms | hitches(>{f('hitch_threshold_ms'):.0f}ms)="
        f"{perf.get('hitches')} ({f('hitches_per_min'):.1f}/min) stalls(>1s)={perf.get('stalls')}"
    ]
    for h in (perf.get("worst_hitches") or [])[:5]:
        scopes = ", ".join(f"{s['label']} {s['ms']:.1f}" for s in h.get("scopes") or [])
        out.append(f"  hitch frame={h.get('frame')} tick={h.get('tick')} dt={h.get('dt_ms', 0):.1f} "
                   f"main={h.get('main_ms', 0):.1f} outside_main={h.get('outside_main_ms', 0):.1f} [{scopes}]")
    return out


def score(since: float) -> list[str]:
    if not _DUMP.exists():
        return ["no sim_run_dump.json written (did the game reach the simulation?)"]
    try:
        if _DUMP.stat().st_mtime < since:
            return [
                f"stale sim_run_dump.json (mtime before this run); "
                f"game exited without a fresh dump — not scoring"
            ]
    except OSError:
        return ["could not stat sim_run_dump.json"]
    r = subprocess.run(
        [sys.executable, str(Path(__file__).parent / "score_dump.py")],
        cwd=_REPO, capture_output=True, text=True,
    )
    out = (r.stdout + r.stderr).strip().splitlines()
    kept = _keep_run_copies()
    if kept:
        out.append(f"kept this run's dump + matrix as {kept}")
    return out[-71:]


def render_charts(dump: Path, label: str, only: str) -> list[str]:
    """Matplotlib review charts for this run into `charts/<domain>/<label>/` (non-fatal)."""
    if not dump.exists():
        return []
    try:
        r = subprocess.run(
            [sys.executable, str(Path(__file__).parent / "charts_all.py"), "--dump", str(dump), "--label", label]
            + ([] if only.strip().lower() == "all" else ["--only", only]),
            cwd=_REPO, capture_output=True, text=True, timeout=600,
        )
    except (OSError, subprocess.TimeoutExpired) as e:
        return [f"charts: failed ({e})"]
    out = []
    for line in r.stdout.splitlines():
        try:
            j = json.loads(line)
        except ValueError:
            continue
        n = len(j.get("charts") or [])
        out.append(f"charts {j.get('domain')}: {j.get('status')}" + (f" ({n} files)" if n else "")
                   + (f" {j.get('error', '')}" if j.get("status") == "error" else ""))
    if r.returncode != 0:
        out.append(f"charts: exit {r.returncode} {(r.stderr or '').strip()[-200:]}")
    return out


def _keep_run_copies() -> str | None:
    """Copy the shared dump / matrix to `debug_runs/rounds/<time>_<build>_*`: the next playcheck
    (any session) overwrites the shared files, which lost per-system timings before."""
    try:
        build = json.loads(_DUMP.read_text(encoding="utf-8")).get("perf", {}).get("build", "run")
    except (OSError, ValueError):
        build = "run"
    stem = f"{time.strftime('%Y%m%d_%H%M%S')}_{build}"
    rounds = _REPO / "debug_runs" / "rounds"
    try:
        rounds.mkdir(parents=True, exist_ok=True)
        shutil.copy2(_DUMP, rounds / f"{stem}_dump.json")
        matrix = _OUT / "matrix.json"
        if matrix.exists():
            shutil.copy2(matrix, rounds / f"{stem}_matrix.json")
    except OSError:
        return None
    return f"debug_runs/rounds/{stem}_*.json"


def derive_seeds(base: str, n: int) -> list[str]:
    """Reproducible seed set: base, then sha256(base, i) truncated to u64 decimal."""
    out = [base]
    for i in range(1, n):
        digest = hashlib.sha256(f"{base}:{i}".encode("utf-8")).digest()
        out.append(str(int.from_bytes(digest[:8], "little")))
    return out[:n]


def capture_notes(started: float) -> list[str]:
    out: list[str] = []
    for label, path in (
        ("window", _CAPTURES / "window_live.png"),
        ("tactical_rtt", _CAPTURES / "tactical_rtt_live.png"),
        ("meta", _CAP_META),
    ):
        if path.is_file() and path.stat().st_mtime < started:
            out.append(f"  {label}: (stale, ignored) {path}")
        elif path.is_file():
            out.append(f"  {label}: {path} ({path.stat().st_size} bytes)")
        else:
            out.append(f"  {label}: (missing) {path}")
    if _CAP_META.is_file() and _CAP_META.stat().st_mtime >= started:
        try:
            meta = json.loads(_CAP_META.read_text(encoding="utf-8"))
            out.append(f"  meta.frame_in_simulation={meta.get('frame_in_simulation')}")
        except (OSError, ValueError):
            pass
    return out


def _scene_cli(scene: str) -> str:
    """Map playcheck --scene aliases to engine --test tokens."""
    s = scene.strip().lower()
    if s in ("dam", "damflood", "dam_flood"):
        return "dam"
    if s in ("playquad", "quadrant", "quad"):
        return "playquad"
    return s


def default_capture_frame(scene: str, cli_frame: int) -> int:
    s = scene.strip().lower()
    if s in ("playquad", "quadrant", "quad"):
        return max(cli_frame, _PLAYQUAD_VOXEL_CAPTURE_FRAME)
    if s in ("dam", "damflood", "dam_flood"):
        return max(cli_frame, 600)
    return cli_frame


def ad_placement_from_scenario(scenario: str | None) -> str | None:
    """AD-9: detect dam_flood_ad_good / _bad so playcheck can call score_ad_bands."""
    if not scenario:
        return None
    s = scenario.replace("\\", "/").lower()
    if "dam_flood_ad_good" in s:
        return "good"
    if "dam_flood_ad_bad" in s:
        return "bad"
    return None


def score_ad_bands(dump_or_dir: Path, placement: str, *, multi: bool) -> list[str]:
    """Append AD band score lines; empty on missing script / no samples."""
    script = Path(__file__).parent / "score_ad_bands.py"
    if not script.is_file():
        return [f"ad_bands: missing {script}"]
    cmd = [sys.executable, str(script), "--placement", placement]
    if multi:
        cmd += ["--multi", str(dump_or_dir)]
    else:
        cmd.append(str(dump_or_dir))
    r = subprocess.run(cmd, cwd=_REPO, capture_output=True, text=True)
    out = (r.stdout or "").strip().splitlines()
    err = (r.stderr or "").strip().splitlines()
    head = [f"ad_bands placement={placement} exit={r.returncode}"]
    return head + out + err


def run_one(
    exe: Path,
    seed: str,
    frame: int,
    secs: int,
    scene: str,
    ticks: int,
    min_secs: int,
    capture_view: str | None,
    scenario: str | None = None,
) -> tuple[list[str], list[str], str]:
    t0 = time.time()
    _drop_stale_dump()
    lines, outcome = run_game(exe, seed, frame, secs, scene, ticks, min_secs, capture_view, scenario)
    scored = score(t0)
    return lines, scored, outcome


def save_run_artifacts(folder: Path, started: float) -> None:
    """Keep this run's evidence while playcheck still owns the shared outputs."""
    folder.mkdir(parents=True, exist_ok=True)
    for source, name in (
        (_DUMP, "sim_run_dump.json"),
        (_OUT / "playcheck_run.log", "game.log"),
        (_CAPTURES / "tactical_rtt_live.png", "game_capture.png"),
        (_OUT / "matrix.json", "matrix.json"),
        (_OUT / "dashboard.html", "dashboard.html"),
    ):
        if source.is_file() and source.stat().st_mtime >= started:
            shutil.copy2(source, folder / name)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--no-build", action="store_true")
    # DamFlood pins engine seed 77 in harness; default here matches for dump labels.
    ap.add_argument("--seed", default="77")
    ap.add_argument(
        "--seeds",
        type=int,
        default=1,
        help="run N seeds (default 1). Seed i>0 = sha256(base:i) as u64. Docs recommend N=3.",
    )
    ap.add_argument("--frame", type=int, default=1200, help="capture frame")
    ap.add_argument("--secs", type=int, default=420, help="hard time limit")
    ap.add_argument("--ticks", type=int, default=3000, help="sim tick the dump must reach before stopping")
    ap.add_argument("--scene", default="visual", help="--test scene (e.g. visual, playquad, dam)")
    ap.add_argument(
        "--scenario",
        default=None,
        help="passthrough engine --scenario <path> (keeps --scene dam alias)",
    )
    ap.add_argument(
        "--view",
        default=None,
        choices=("voxel", "tactical", "topdown"),
        help="VFX_CAPTURE_VIEW override (voxel = PixelWorld3D for weather/massing stills)",
    )
    ap.add_argument("--release", action="store_true", help="build/run release with the sim_dump feature")
    ap.add_argument("--spans", action="store_true", help="with --release: per-system frame cost in the dump (small overhead)")
    ap.add_argument("--charts", default="", metavar="DOMAINS",
                    help="also render review charts for this run: all, or perf,dam_flood,logistics,ecology_flood,power,overview,network,economy,chain,rail,air_defense,construction,water_layers "
                         "(off by default: pick the charts the question needs)")
    ap.add_argument("--exe", help="run this binary instead (implies --no-build)")
    ap.add_argument("--artifact-dir", type=Path, help="keep the single run's dump, log, and capture here")
    ap.add_argument("--min-secs", type=int, default=None,
                    help="run at least this long (default 360 s: with opt-level 1 both builds reach --ticks in ~1 min, "
                         "before game-time loops such as weather solves and production have run)")
    a = ap.parse_args()
    # Already inside heavy.ps1. Run once before any build, dump cleanup or seed loop.
    if subprocess.run([sys.executable, "tools/quality/production.py"], cwd=_REPO).returncode:
        raise SystemExit("Quality round failed. See debug_runs/quality/")
    min_secs = a.min_secs if a.min_secs is not None else 360
    n_seeds = max(1, int(a.seeds))
    if a.artifact_dir and n_seeds != 1:
        ap.error("--artifact-dir requires a single run")
    frame = default_capture_frame(a.scene, a.frame)
    capture_view = a.view
    if capture_view is None and a.scene.strip().lower() in (
        "playquad",
        "quadrant",
        "quad",
        "dam",
        "damflood",
        "dam_flood",
        "waterlab",
        "roads",
    ):
        capture_view = "voxel"
    if frame != a.frame:
        say(
            f"capture frame bumped {a.frame} → {frame} "
            f"(playquad rain delay hint {_PLAYQUAD_RAIN_DELAY_HINT})"
        )

    exe = Path(a.exe) if a.exe else _exe_path(a.release)
    if not a.no_build and not a.exe:
        build(a.release, a.spans)
    if not exe.is_file():
        print(f"missing exe: {exe} (CARGO_TARGET_DIR={os.environ.get('CARGO_TARGET_DIR')!r})")
        sys.exit(1)
    say(f"using exe {exe}")
    seeds = derive_seeds(a.seed, n_seeds)
    _OUT.mkdir(parents=True, exist_ok=True)

    if n_seeds == 1:
        t0 = time.time()
        # Drop stale dump so an early capture / crash cannot score a previous run.
        _drop_stale_dump()
        lines, outcome = run_game(
            exe, seeds[0], frame, a.secs, a.scene, a.ticks, min_secs, capture_view, a.scenario
        )
        s = summarise_log(lines)
        scored = score(t0)
        if a.charts and outcome == "complete":
            scored += render_charts(_DUMP, f"{a.scene}_{seeds[0]}" + ("_release" if a.release else ""), a.charts)

        md = [
            f"# playcheck  {'release' if a.release else 'debug'} exe={exe.name} seed={seeds[0]} "
            f"frame={frame} scene={a.scene} view={capture_view or '(default)'} "
            f"ran={time.time() - t0:.0f}s",
            "",
        ]
        md.append(f"panics: {len(s['panics'])}")
        md.append(f"capture outcome: {outcome}")
        md += [f"  {p[:200]}" for p in s["panics"][:5]]
        perf = {}
        try:
            perf = json.loads(_DUMP.read_text(encoding="utf-8")).get("perf") or {}
        except (OSError, ValueError):
            pass
        md += perf_lines(perf)
        for lvl in ("ERROR", "WARN"):
            items = sorted(s["levels"][lvl].items(), key=lambda kv: -kv[1])
            md.append(f"{lvl}: {sum(s['levels'][lvl].values())} total, {len(items)} distinct")
            md += [f"  {n:>5}x {k}" for k, n in items[:8]]
        md.append("score:")
        md += [f"  {l}" for l in scored]
        placement = ad_placement_from_scenario(a.scenario)
        if placement and _DUMP.is_file():
            md.append("ad_bands:")
            md += [f"  {l}" for l in score_ad_bands(_DUMP, placement, multi=False)]
        md.append("captures (VFX_CAPTURE):")
        md += capture_notes(t0)
        text = "\n".join(md)
        (_OUT / "playcheck_summary.md").write_text(text, encoding="utf-8")
        if a.artifact_dir:
            save_run_artifacts(a.artifact_dir, t0)
        print(text)
        if outcome != "complete" or s["panics"]:
            raise SystemExit(1)
        return

    # Multi-seed: build once above; each run uses --no-build semantics and keeps dump_<seed>.json.
    say(f"multi-seed N={n_seeds}: {seeds}")
    summaries: list[str] = [
        f"# playcheck multi-seed N={n_seeds} base={a.seed}",
        "Verdict: a change is real only if |mean_after - mean_before| > 2 * max(stderr_before, stderr_after).",
        "",
    ]
    for seed in seeds:
        say(f"seed {seed}")
        lines, scored, outcome = run_one(
            exe, seed, frame, a.secs, a.scene, a.ticks, min_secs, capture_view, a.scenario
        )
        s = summarise_log(lines)
        if outcome != "complete" or s["panics"]:
            summaries += [f"## seed {seed}", f"capture outcome: {outcome}",
                          f"panics: {len(s['panics'])}", *scored]
            text = "\n".join(summaries)
            (_OUT / "playcheck_summary.md").write_text(text, encoding="utf-8")
            print(text)
            raise SystemExit(1)
        if _DUMP.exists():
            dest = _OUT / f"dump_{seed}.json"
            shutil.copy2(_DUMP, dest)
            say(f"kept {dest}")
            if a.charts:
                scored += render_charts(dest, f"{a.scene}_{seed}" + ("_release" if a.release else ""), a.charts)
        summaries.append(f"## seed {seed}")
        summaries.append(f"panics: {len(s['panics'])}")
        summaries += [f"  {l}" for l in scored[-20:]]
        summaries.append("")
    r = subprocess.run(
        [sys.executable, str(Path(__file__).parent / "score_dump.py"), "--multi", str(_OUT)],
        cwd=_REPO, capture_output=True, text=True,
    )
    summaries.append("## multi score")
    summaries += (r.stdout + r.stderr).strip().splitlines()
    placement = ad_placement_from_scenario(a.scenario)
    if placement:
        summaries.append("## ad_bands multi")
        summaries += score_ad_bands(_OUT, placement, multi=True)
    text = "\n".join(summaries)
    (_OUT / "playcheck_summary.md").write_text(text, encoding="utf-8")
    print(text)


_LOCK = _OUT / "playcheck.lock"


def locked_main() -> None:
    """One playcheck at a time: runs share the exe, dump, captures and summary."""
    _OUT.mkdir(parents=True, exist_ok=True)
    if _LOCK.exists() and time.time() - _LOCK.stat().st_mtime < 3600:
        print(f"another playcheck is running ({_LOCK.read_text().strip()}); "
              f"wait for it, or delete {_LOCK} if it is stale")
        sys.exit(2)
    _LOCK.write_text(f"pid={os.getpid()} started={time.strftime('%H:%M:%S')}")
    try:
        main()
    finally:
        _LOCK.unlink(missing_ok=True)


if __name__ == "__main__":
    locked_main()
