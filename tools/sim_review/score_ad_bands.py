#!/usr/bin/env python3
"""Score a sim_run_dump.json against tools/sim_review/expected/ad_bands_v1.json (AD-9).

Usage:
  python tools/sim_review/score_ad_bands.py --placement good path/to/sim_run_dump.json
  python tools/sim_review/score_ad_bands.py --placement bad dump.json
  python tools/sim_review/score_ad_bands.py --placement good --multi debug_runs/sim_review

Kill rate = intercepted / (intercepted + leaked) per class from dump fidelity AD series
or AirDefenseCounters-shaped fields when present.
"""
from __future__ import annotations

import argparse
import json
import statistics
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BANDS_PATH = ROOT / "tools" / "sim_review" / "expected" / "ad_bands_v1.json"

CLASS_KEYS = (
    "cruise_subsonic",
    "srbm_ballistic",
    "quasi_ballistic",
    "hypersonic_glide",
)


def _series_last(v) -> int | None:
    """Fidelity series are `{first,last,max,min}` dicts; also accept bare numbers."""
    if v is None:
        return None
    if isinstance(v, dict):
        if "last" in v:
            return int(float(v["last"]))
        return None
    return int(float(v))


def _counter_maps(dump: dict) -> tuple[dict[str, int], dict[str, int]]:
    """Return (intercepted_by_class, leaked_by_class)."""
    fid = dump.get("fidelity") or dump.get("sim_fidelity") or {}
    if isinstance(fid, dict):
        ix = {}
        leak = {}
        for k in CLASS_KEYS:
            ik = _series_last(fid.get(f"ad_intercepted_{k}"))
            lk = _series_last(fid.get(f"ad_leaked_{k}"))
            if ik is not None:
                ix[k] = ik
            if lk is not None:
                leak[k] = lk
        if not leak:
            total_leak = _series_last(fid.get("ad_leaked_total"))
            total_ix = _series_last(fid.get("ad_intercepted_total"))
            if total_leak is not None:
                leak["cruise_subsonic"] = total_leak
            if total_ix is not None:
                ix.setdefault("cruise_subsonic", total_ix)
        if ix or leak:
            return ix, leak

    ad = dump.get("air_defense") or dump.get("ad") or {}
    if isinstance(ad, dict):
        ix = {k: int(v) for k, v in (ad.get("intercepted_by_class") or {}).items()}
        leak = {k: int(v) for k, v in (ad.get("leaked_by_class") or {}).items()}
        if ix or leak:
            return ix, leak

    ix, leak = {}, {}
    for k in CLASS_KEYS:
        if f"ad_intercepted_{k}" in dump:
            ix[k] = int(dump[f"ad_intercepted_{k}"])
        if f"ad_leaked_{k}" in dump:
            leak[k] = int(dump[f"ad_leaked_{k}"])
    return ix, leak


def kill_rate(ix: int, leaked: int) -> float | None:
    denom = ix + leaked
    if denom <= 0:
        return None
    return ix / denom


def score_one(dump: dict, bands_doc: dict, placement: str) -> tuple[int, int, dict[str, float | None], list[str]]:
    """Return (failed, checked, rates_by_class, lines)."""
    ix_map, leak_map = _counter_maps(dump)
    lines = [
        f"intercepted={ix_map}",
        f"leaked={leak_map}",
    ]
    failed = 0
    checked = 0
    rates: dict[str, float | None] = {}
    for cls, band in bands_doc.get("bands", {}).items():
        lo, hi = band[placement]
        ix = int(ix_map.get(cls, 0))
        leaked = int(leak_map.get(cls, 0))
        rate = kill_rate(ix, leaked)
        rates[cls] = rate
        if rate is None:
            lines.append(f"  {cls}: skip (no samples)")
            continue
        checked += 1
        ok = lo <= rate <= hi
        mark = "OK" if ok else "FAIL"
        lines.append(f"  {cls}: rate={rate:.3f} band=[{lo:.2f},{hi:.2f}] → {mark}")
        if not ok:
            failed += 1
    return failed, checked, rates, lines


def _dump_paths(multi_dir: Path) -> list[Path]:
    paths = sorted(multi_dir.glob("dump_*.json"))
    shared = multi_dir.parent.parent / "sim_run_dump.json"
    # Also accept dumps living next to matrix under sim_review, or the live dump.
    if not paths:
        live = ROOT / "debug_runs" / "sim_run_dump.json"
        if live.is_file():
            paths = [live]
        elif shared.is_file():
            paths = [shared]
    return paths


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument(
        "dump",
        type=Path,
        nargs="?",
        help="sim_run_dump.json (omit when using --multi)",
    )
    ap.add_argument(
        "--placement",
        choices=("good", "bad"),
        required=True,
        help="which ad_bands_v1 family to check",
    )
    ap.add_argument("--bands", type=Path, default=BANDS_PATH)
    ap.add_argument(
        "--multi",
        type=Path,
        default=None,
        metavar="DIR",
        help="score every dump_*.json in DIR; print per-seed + mean rates vs bands",
    )
    a = ap.parse_args()

    bands_doc = json.loads(a.bands.read_text(encoding="utf-8"))

    if a.multi is not None:
        dumps = _dump_paths(a.multi)
        if not dumps:
            print(f"no dump_*.json under {a.multi}", file=sys.stderr)
            return 2
        print(f"placement={a.placement}  multi={a.multi}  n={len(dumps)}")
        per_class: dict[str, list[float]] = {k: [] for k in CLASS_KEYS}
        seed_fails = 0
        seed_checked = 0
        for path in dumps:
            dump = json.loads(path.read_text(encoding="utf-8"))
            failed, checked, rates, lines = score_one(dump, bands_doc, a.placement)
            print(f"## {path.name}")
            for line in lines:
                print(line)
            if checked == 0:
                print("  (no AD class samples)")
                continue
            seed_checked += 1
            if failed:
                seed_fails += 1
            for cls, rate in rates.items():
                if rate is not None:
                    per_class.setdefault(cls, []).append(rate)

        print("## mean")
        mean_failed = 0
        mean_checked = 0
        for cls, band in bands_doc.get("bands", {}).items():
            samples = per_class.get(cls) or []
            if not samples:
                print(f"  {cls}: skip (no samples)")
                continue
            lo, hi = band[a.placement]
            mean = statistics.fmean(samples)
            mean_checked += 1
            ok = lo <= mean <= hi
            mark = "OK" if ok else "FAIL"
            stderr = (
                statistics.stdev(samples) / (len(samples) ** 0.5)
                if len(samples) > 1
                else 0.0
            )
            print(
                f"  {cls}: mean={mean:.3f} n={len(samples)} stderr={stderr:.3f} "
                f"band=[{lo:.2f},{hi:.2f}] → {mark}"
            )
            if not ok:
                mean_failed += 1

        if seed_checked == 0 or mean_checked == 0:
            print("no AD class samples found in dumps — not scored", file=sys.stderr)
            return 2
        if seed_fails or mean_failed:
            print(
                f"{seed_fails}/{seed_checked} seeds out of band; "
                f"{mean_failed}/{mean_checked} class means out of band",
                file=sys.stderr,
            )
            return 1
        print(f"all {seed_checked} seeds and {mean_checked} class means in band")
        return 0

    if a.dump is None:
        ap.error("dump path required unless --multi is set")
    dump = json.loads(a.dump.read_text(encoding="utf-8"))
    print(f"placement={a.placement}  dump={a.dump}")
    failed, checked, _rates, lines = score_one(dump, bands_doc, a.placement)
    for line in lines:
        print(line)
    if checked == 0:
        print("no AD class samples found in dump — not scored", file=sys.stderr)
        return 2
    if failed:
        print(f"{failed}/{checked} classes out of band", file=sys.stderr)
        return 1
    print(f"all {checked} classes in band")
    return 0


if __name__ == "__main__":
    sys.exit(main())
