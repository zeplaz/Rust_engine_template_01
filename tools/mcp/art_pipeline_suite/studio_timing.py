"""Interaction-cost harness (W "Quality and refresh checks" · Interaction cost).

Records cold open, warm p50/p95 to a visible selection and to a placement ghost over N edits,
and full preview time separately. During slow rebuilds it switches drafts, undoes and changes
material, counting frames accepted as current while stale. It records numbers; it never fails
on slow hardware. Targets: p95 < 50 ms selection, < 100 ms ghost, zero stale frames.

It also times one generated refinery at each lot size, with preview motion on and off: generate,
texture, switch, reopen, export, one drawn frame and peak memory. Each of those cases runs in its
own process so that its peak memory is its own, and keeps its drafts in a temporary folder that is
deleted afterwards. Nothing is published. Every row is compared with BUDGETS.

Game start is not timed here. Pass a value measured elsewhere with --game-start-ms.

    python -m art_pipeline_suite.studio_timing [--sizes 8,12,24] [--edits 30] [--out timing.json]

Run from tools/mcp. A full run took about 110 s while a Rust build used the machine. To split it,
run one size at a time with --add, which keeps the other sizes already in the report. Numbers are marked provisional unless --quiet-machine says nothing else ran.
"""
from __future__ import annotations

import argparse
from dataclasses import replace
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
from unittest import mock

TARGETS_MS = {"selection_p95": 50.0, "ghost_p95": 100.0}
SIZES = (8, 12, 24)
CASE_TIMEOUT_S = 180
NOT_MEASURED = "not measured"

# One budget per step and lot size (bays per side), the same with motion on and off.
# selection and ghost keep the older targets. frame must leave most of the 110 ms motion tick free.
# The others are 1.5 times the slowest median of two runs on a busy machine, rounded up to 50, and
# memory is 1.25 times its peak. The margin covers run-to-run spread, so a miss means a real slowdown.
# Tighten them from a --quiet-machine run.
BUDGETS = {
    "generate_ms": dict(stat="p50", limit={8: 1000, 12: 1400, 24: 1600}),
    "texture_ms": dict(stat="p50", limit={8: 500, 12: 850, 24: 900}),
    "switch_ms": dict(stat="p50", limit={8: 950, 12: 1150, 24: 1350}),
    "reopen_ms": dict(stat="p50", limit={8: 1150, 12: 1500, 24: 1500}),
    "export_ms": dict(stat="p50", limit={8: 800, 12: 900, 24: 950}),
    "frame_ms": dict(stat="p95", limit={8: 40, 12: 40, 24: 40}),
    "selection_ms": dict(stat="p95", limit={8: 50, 12: 50, 24: 50}),
    "ghost_ms": dict(stat="p95", limit={8: 100, 12: 100, 24: 100}),
    "peak_memory_mb": dict(stat="peak", limit={8: 500, 12: 500, 24: 500}),
    "game_start_ms": dict(stat="given", limit=None),  # Set one once a start has been measured.
}


def percentile(values, q):
    ordered = sorted(values)
    if not ordered:
        return 0.0
    k = min(len(ordered) - 1, max(0, round(q / 100 * (len(ordered) - 1))))
    return ordered[k]


def settle(lab, seconds=30.0):
    deadline = time.perf_counter() + seconds
    while (lab.running or lab.timer) and time.perf_counter() < deadline:
        lab.update()
        time.sleep(0.005)
    lab.update()
    return not (lab.running or lab.timer)


def _ms(fn):
    t0 = time.perf_counter()
    fn()
    return (time.perf_counter() - t0) * 1000


def _key(lab, keysym):
    lab.plan.key(SimpleNamespace(keysym=keysym, state=0))
    lab.plan.update_idletasks()


def _stats(samples):
    return dict(p50=round(statistics.median(samples), 2), p95=round(percentile(samples, 95), 2),
                max=round(max(samples), 2), n=len(samples))


def warm_selection(lab, edits):
    """Arrow-key cursor moves on the plan until the hover outline and status line are drawn."""
    keys = ("Right", "Down", "Left", "Up")
    return [_ms(lambda k=keys[i % 4]: _key(lab, k)) for i in range(edits)]


def warm_ghost(lab, edits):
    from rust_engine_mcp import study_equipment
    pid = next(iter(study_equipment.library()[1]), None)
    if pid is None:
        return []
    lab.set_brush(study_equipment.BRUSH_PREFIX + pid)
    keys = ("Right", "Down", "Left", "Up")
    samples = [_ms(lambda k=keys[i % 4]: _key(lab, k)) for i in range(edits)]
    lab.set_brush("Height")
    return samples


def full_preview(lab, edits=5):
    samples = []
    for i in range(edits):
        study = replace(lab.draft, occupancy=(lab.draft.occupancy + 7) % 100)
        samples.append(_ms(lambda s=study: (lab.commit(s), settle(lab))))
    return samples


def stale_during_rebuild(lab, delay=0.15):
    """Slow the renderer, then switch drafts, undo and change material while it runs."""
    accepted, real_make, real_draw = [], lab.make_preview, lab.draw

    def slow(key):
        time.sleep(delay)
        return real_make(key)

    def watch(*args):
        if not lab.running and getattr(lab, "visible_key", None) is not None:
            accepted.append(lab.visible_key == lab.requested[0])
        return real_draw(*args)

    lab.make_preview, lab.draw = slow, watch
    try:
        lab.commit(replace(lab.draft, occupancy=(lab.draft.occupancy + 3) % 100))
        lab.update()
        lab.select("Texture")
        lab.select("Building", "Plan")
        lab.travel(False)
        lab.update()
        lab.commit(replace(lab.draft, surface=replace(lab.draft.surface, material="Limestone")))
        settle(lab)
    finally:
        lab.make_preview, lab.draw = real_make, real_draw
    final_current = lab.visible_key == lab.preview_key()
    return dict(frames=len(accepted), stale_accepted=accepted.count(False), final_current=final_current)


def peak_memory_mb():
    """Most memory this process has held, in MB (10^6 bytes).

    On Windows this is committed memory: the working set shrinks when other programs need room.
    """
    if sys.platform != "win32":
        import resource
        peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        return peak / 1e6 if sys.platform == "darwin" else peak * 1024 / 1e6
    import ctypes
    from ctypes import wintypes

    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD)] + [
            (name, ctypes.c_size_t) for name in (
                "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage", "QuotaPagedPoolUsage",
                "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage")]

    counters = Counters(cb=ctypes.sizeof(Counters))
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.GetCurrentProcess.restype = wintypes.HANDLE
    read = kernel.K32GetProcessMemoryInfo
    read.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
    if not read(kernel.GetCurrentProcess(), ctypes.byref(counters), counters.cb):
        raise ctypes.WinError(ctypes.get_last_error())
    return counters.PeakPagefileUsage / 1e6


def _finish(lab, done=lambda: True):
    """Wait until the preview on screen is the current draft; a slow or failed step is an error."""
    deadline = time.perf_counter() + 60
    while not (settle(lab) and done()):
        if time.perf_counter() > deadline:
            raise TimeoutError("step did not finish")
        time.sleep(0.005)
    if lab.preview_error or lab.visible_key != lab.preview_key():
        raise RuntimeError("the preview is not current")


def _case_steps(lab, bays, edits):
    from rust_engine_mcp import studio_projects, study_variants
    from rust_engine_mcp.design_study import Study

    def timed(action, done=lambda: True):
        return _ms(lambda: (action(), _finish(lab, done)))

    def generate(seed):
        study = study_variants.generate_design(blank, seed)
        if not lab.commit(study, True):
            raise RuntimeError("the draft refused the generated design")

    def texture(seed):
        lab.commit(replace(lab.draft, surface=replace(lab.draft.surface, seed=seed)))

    def reopen(row):
        lab.load_path(*row)
        if lab.paths["Building"] != row[0]:
            raise RuntimeError("the design did not open")

    def export():
        lab.exports.pop("Building", None)
        lab.stage_study()

    blank = Study(shape="Open U", sky="Dusk", width=bays, depth=bays, catalog_id="industrial_fuel_refinery")
    designs = []
    for seed in (1, 2):
        study = study_variants.generate_design(blank, seed)
        name = f"Timing {seed}"
        designs.append((studio_projects.new_project("Building", name, study), name))
    reopen(designs[0])
    lab.select("Building", "Plan")
    _finish(lab)

    steps = {}
    steps["generate_ms"] = [timed(lambda s=seed: generate(s)) for seed in (11, 12, 13)]
    # A fixed design from here on, so every later step times the same plant.
    lab.saved["Building"] = lab.draft
    reopen(designs[0])
    _finish(lab)
    pieces, moving = len(lab.draft.equipment), len(lab.anchors)
    steps["texture_ms"] = [timed(lambda s=seed: texture(s)) for seed in (101, 102, 103)]
    steps["switch_ms"] = []
    for _ in range(3):  # Back from the Texture tab to the plant.
        timed(lambda: lab.select("Texture"))
        steps["switch_ms"].append(timed(lambda: lab.select("Building")))
    lab.saved["Building"] = lab.draft
    steps["reopen_ms"] = [timed(lambda r=designs[i % 2]: reopen(r)) for i in (1, 2, 3)]
    lab.select("Building", "Plan")
    _finish(lab)
    steps["export_ms"] = [timed(export, lambda: not lab.busy) for _ in range(3)]
    if "Building" not in lab.exports:
        raise RuntimeError("the export failed")
    steps["frame_ms"] = [_ms(lambda: (lab.draw(), lab.update_idletasks())) for _ in range(10)]
    lab.plan.focus_set()
    steps["selection_ms"] = warm_selection(lab, edits)
    steps["ghost_ms"] = warm_ghost(lab, edits)
    return dict(pieces=pieces, moving_parts=moving, **{key: _stats(v) for key, v in steps.items()})


def run_case(bays, motion, edits=30):
    """Time one lot size in this process, off screen, with drafts and exports in a temporary folder."""
    import tkinter as tk
    from rust_engine_mcp import studio_projects
    from .design_lab import DesignLab

    errors = []
    with tempfile.TemporaryDirectory(prefix="studio_timing_") as folder, \
            mock.patch.object(studio_projects, "projects_root", lambda: Path(folder)):
        root = tk.Tk()
        try:
            root.report_callback_exception = lambda kind, value, trace: errors.append(value)
            root.attributes("-alpha", 0.0)
            root.geometry("1600x900+-20000+-20000")
            lab = DesignLab(root)
            lab.pack(fill="both", expand=True)
            lab.editor()
            root.update()
            if lab.animate.get() != motion:
                lab.toggle_motion()
            _finish(lab)
            result = _case_steps(lab, bays, edits)
            lab.destroy()
        finally:
            root.destroy()
    if errors:
        raise errors[0]
    return dict(bays=bays, motion=motion, **result, peak_memory_mb=round(peak_memory_mb(), 1))


def _spawn_case(bays, motion, edits):
    """``run_case`` in a fresh process. The report carries no traceback, since those hold local paths."""
    tools = Path(__file__).resolve().parents[1]
    paths = [str(tools), str(tools / "python"), os.environ.get("PYTHONPATH", "")]
    env = dict(os.environ, PYTHONUTF8="1", PYTHONPATH=os.pathsep.join(filter(None, paths)))
    command = [sys.executable, "-m", "art_pipeline_suite.studio_timing",
               "--case", f"{bays}:{'on' if motion else 'off'}", "--edits", str(edits)]
    try:
        done = subprocess.run(command, cwd=tools, env=env, stdout=subprocess.PIPE, encoding="utf-8",
                              timeout=CASE_TIMEOUT_S)
        if done.returncode == 0:
            return json.loads(done.stdout.splitlines()[-1])
        error = f"case failed with exit code {done.returncode}"
    except subprocess.TimeoutExpired:
        error = f"case took more than {CASE_TIMEOUT_S} s"
    except (ValueError, IndexError):
        error = "case gave no result"
    return dict(bays=bays, motion=motion, error=error)


def compare(cases, game_start_ms=None, budgets=None):
    """One row per step, size and motion setting: the value, its budget and pass or miss."""
    budgets = BUDGETS if budgets is None else budgets
    rows = []
    for case in cases:
        for step, budget in budgets.items():
            if step == "game_start_ms":
                continue
            value = case.get(step)
            if isinstance(value, dict):
                value = value[budget["stat"]]
            limit = budget["limit"].get(case["bays"])
            result = (NOT_MEASURED if value is None else "no budget" if limit is None
                      else "pass" if value <= limit else "miss")
            rows.append(dict(step=step, bays=case["bays"], motion=case["motion"], stat=budget["stat"],
                             value=value, budget=limit, result=result))
    limit = budgets.get("game_start_ms", {}).get("limit")
    rows.append(dict(step="game_start_ms", bays=None, motion=None, stat="given", value=game_start_ms, budget=limit,
                     result=NOT_MEASURED if game_start_ms is None else "no budget" if limit is None
                     else "pass" if game_start_ms <= limit else "miss"))
    return rows


def measure(edits=30, root=None, sizes=(), motions=(True, False), game_start_ms=None, provisional=True):
    """The default draft's interaction cost, plus every step at each of ``sizes`` against BUDGETS."""
    started = time.perf_counter()
    result = dict(provisional=provisional, **_measure_default(edits, root))
    result["cases"] = [_spawn_case(bays, motion, edits) for bays in sizes for motion in motions]
    result["game_start_ms"] = NOT_MEASURED if game_start_ms is None else game_start_ms
    result["rows"] = compare(result["cases"], game_start_ms)
    result["run_s"] = round(time.perf_counter() - started, 1)
    return result


def add_to(earlier, result):
    """``result`` plus the sizes that only ``earlier`` holds, compared again with today's budgets."""
    sizes = {case["bays"] for case in result["cases"]}
    kept = [case for case in earlier["cases"] if case["bays"] not in sizes]
    given = result["game_start_ms"]
    if given == NOT_MEASURED:
        given = earlier["game_start_ms"]
    cases = sorted(kept + result["cases"], key=lambda case: (case["bays"], not case["motion"]))
    return dict(result, cases=cases, game_start_ms=given,
                provisional=result["provisional"] or earlier["provisional"],
                rows=compare(cases, None if given == NOT_MEASURED else given))


def _measure_default(edits, root):
    import tkinter as tk
    from .design_lab import DesignLab

    own = root is None
    t0 = time.perf_counter()
    root = root or tk.Tk()
    if own:
        root.geometry("1600x900")
    lab = DesignLab(root)
    lab.pack(fill="both", expand=True)
    lab.editor()
    lab.select("Building", "Plan")
    root.update()
    cold_ui = (time.perf_counter() - t0) * 1000
    settle(lab)
    cold_preview = (time.perf_counter() - t0) * 1000
    lab.plan.focus_set()
    result = dict(
        edits=edits, cold_open_ms=round(cold_ui, 1), cold_first_preview_ms=round(cold_preview, 1),
        selection_ms=_stats(warm_selection(lab, edits)),
    )
    ghost = warm_ghost(lab, edits)
    result["ghost_ms"] = _stats(ghost) if ghost else None
    result["full_preview_ms"] = _stats(full_preview(lab))
    result["stale"] = stale_during_rebuild(lab)
    result["targets_ms"] = TARGETS_MS
    result["meets"] = dict(selection=result["selection_ms"]["p95"] < TARGETS_MS["selection_p95"],
                           ghost=bool(ghost) and result["ghost_ms"]["p95"] < TARGETS_MS["ghost_p95"],
                           stale=result["stale"]["stale_accepted"] == 0)
    if own:
        lab.destroy()
        root.destroy()
    return result


def _sizes(text):
    sizes = tuple(int(part) for part in text.split(",") if part.strip())
    if any(not 4 <= size <= 64 for size in sizes):
        raise argparse.ArgumentTypeError("sizes are 4 to 64 bays per side")
    return sizes


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--edits", type=int, default=30)
    parser.add_argument("--sizes", type=_sizes, default=SIZES, help="bays per side, such as 8,12,24")
    parser.add_argument("--game-start-ms", type=float, help="a game start time measured elsewhere")
    parser.add_argument("--quiet-machine", action="store_true", help="nothing else ran, so not provisional")
    parser.add_argument("--add", action="store_true", help="keep the other sizes already in the report")
    parser.add_argument("--out", default="", help="default: debug_runs/studio_timing/report.json")
    parser.add_argument("--case", default="", help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    if args.case:
        bays, motion = args.case.split(":")
        print(json.dumps(run_case(int(bays), motion == "on", args.edits)))
        return
    from rust_engine_mcp.paths import repo_root
    result = measure(args.edits, sizes=args.sizes, game_start_ms=args.game_start_ms,
                     provisional=not args.quiet_machine)
    out = Path(args.out) if args.out else repo_root() / "debug_runs" / "studio_timing" / "report.json"
    if args.add and out.is_file():
        result = add_to(json.loads(out.read_text(encoding="utf-8")), result)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    for row in result["rows"]:
        if row["bays"] is None:
            where = ""
        else:
            where = f"{row['bays']} x {row['bays']}, motion {'on' if row['motion'] else 'off'}"
        print(f"{row['result']:<13}{row['step']:<16}{where:<24}{row['value']} / {row['budget']}")
    for case in result["cases"]:
        if "error" in case:
            print(f"{case['bays']} x {case['bays']}: {case['error']}")
    print(f"{result['run_s']} s{', provisional' if result['provisional'] else ''}")


if __name__ == "__main__":
    main()
