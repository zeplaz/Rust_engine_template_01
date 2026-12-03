#!/usr/bin/env python3
"""Score a sim_run_dump.json against tools/sim_review/expected/ad_bands_v1.json (AD-9).

Usage:
  python tools/sim_review/score_ad_bands.py --placement good path/to/sim_run_dump.json
  python tools/sim_review/score_ad_bands.py --placement bad dump.json

Kill rate = intercepted / (intercepted + leaked) per class from dump fidelity AD series
or AirDefenseCounters-shaped fields when present.
"""
from __future__ import annotations

import argparse
import json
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
    # Prefer fidelity AD series if present.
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
        # Total-only dumps: synthesize cruise leak when class leaks absent.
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

    # Flattened top-level keys from dump_air_defense.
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


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("dump", type=Path, help="sim_run_dump.json")
    ap.add_argument(
        "--placement",
        choices=("good", "bad"),
        required=True,
        help="which ad_bands_v1 family to check",
    )
    ap.add_argument("--bands", type=Path, default=BANDS_PATH)
    a = ap.parse_args()

    bands_doc = json.loads(a.bands.read_text(encoding="utf-8"))
    dump = json.loads(a.dump.read_text(encoding="utf-8"))
    ix_map, leak_map = _counter_maps(dump)

    print(f"placement={a.placement}  dump={a.dump}")
    print(f"intercepted={ix_map}")
    print(f"leaked={leak_map}")

    failed = 0
    checked = 0
    for cls, band in bands_doc.get("bands", {}).items():
        lo, hi = band[a.placement]
        ix = int(ix_map.get(cls, 0))
        leaked = int(leak_map.get(cls, 0))
        rate = kill_rate(ix, leaked)
        if rate is None:
            print(f"  {cls}: skip (no samples)")
            continue
        checked += 1
        ok = lo <= rate <= hi
        mark = "OK" if ok else "FAIL"
        print(f"  {cls}: rate={rate:.3f} band=[{lo:.2f},{hi:.2f}] → {mark}")
        if not ok:
            failed += 1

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
