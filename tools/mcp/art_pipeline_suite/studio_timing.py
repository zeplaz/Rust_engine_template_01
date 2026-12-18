"""Interaction-cost harness (W "Quality and refresh checks" · Interaction cost).

Records cold open, warm p50/p95 to a visible selection and to a placement ghost over N edits,
and full preview time separately. During slow rebuilds it switches drafts, undoes and changes
material, counting frames accepted as current while stale. It records numbers; it never fails
on slow hardware. Targets: p95 < 50 ms selection, < 100 ms ghost, zero stale frames.

    python -m art_pipeline_suite.studio_timing [--edits 30] [--out timing.json]
"""
from __future__ import annotations

import argparse
from dataclasses import replace
import json
import statistics
import time
from types import SimpleNamespace

TARGETS_MS = {"selection_p95": 50.0, "ghost_p95": 100.0}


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


def measure(edits=30, root=None):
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


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--edits", type=int, default=30)
    parser.add_argument("--out", default="")
    args = parser.parse_args(argv)
    result = measure(args.edits)
    text = json.dumps(result, indent=2)
    if args.out:
        with open(args.out, "w", encoding="utf-8") as fh:
            fh.write(text)
    print(text)


if __name__ == "__main__":
    main()
