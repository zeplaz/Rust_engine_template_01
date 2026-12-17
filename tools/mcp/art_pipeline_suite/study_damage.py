"""Damage-stage preview for Studio buildings. Mirrors the engine; never defines its own stages.

Engine sources (read-only):
- src/render/pixel_world/layers.rs  damage_stage_column_fracs: per-tile remaining height
- src/construction/damage_read.rs   site_structure_damage_read: operator status label

The engine damages one column per 16 m gameplay tile, so four 4 m bays share one fraction.
The pattern is seeded by world tile coordinates. ``offset`` is the world tile of the design's
upper-left tile: changing it previews another placement, as moving the building in game does.
"""

STAGES = ("Intact", "Scarred", "Compromised", "Collapsed")
# (share of tiles hit, lowest remaining fraction, highest remaining fraction)
STAGE_PATTERN = {"Scarred": (0.25, 0.70, 0.90), "Compromised": (0.55, 0.15, 0.55),
                 "Collapsed": (1.0, 0.0, 0.1)}
# Engine DESTRUCTIBLE_COLLAPSE_INTEGRITY; checked against Rust in tests.
COLLAPSE_INTEGRITY = 0.25
SALT = 0xD1
BAYS_PER_TILE = 4
MASK = (1 << 64) - 1


def mix64(x):
    """SplitMix64 finaliser, identical to layers.rs mix64 (wrapping u64)."""
    x = (x + 0x9E3779B97F4A7C15) & MASK
    x = ((x ^ (x >> 30)) * 0xBF58476D1CE4E5B9) & MASK
    x = ((x ^ (x >> 27)) * 0x94D049BB133111EB) & MASK
    return x ^ (x >> 31)


def _u32(v):
    return v & 0xFFFFFFFF


def tile_fraction(stage, tx, ty):
    """Remaining height fraction of one gameplay tile, or 1.0 when untouched."""
    if stage == "Intact":
        return 1.0
    share, lo, hi = STAGE_PATTERN[stage]
    h = mix64(_u32(tx) ^ ((_u32(ty) << 32) & MASK) ^ SALT)
    u = (h & 0xFFFF) / 65535.0
    v = ((h >> 16) & 0xFFFF) / 65535.0
    return lo + (hi - lo) * v if u < share else 1.0


def damaged_heights(heights, stage, offset=(0, 0)):
    """Floors left standing per bay after the stage pattern (rounded down, engine cuts tops)."""
    if stage not in STAGES:
        raise ValueError(f"Unknown damage stage {stage}")
    out = {}
    for (x, y), floors in heights.items():
        frac = tile_fraction(stage, x // BAYS_PER_TILE + offset[0], y // BAYS_PER_TILE + offset[1])
        out[x, y] = int(floors * frac)
    return out


def tile_fractions(heights, stage, offset=(0, 0)):
    """Remaining fraction per local tile (x//4, y//4) at world placement ``offset``."""
    tiles = {(x // BAYS_PER_TILE, y // BAYS_PER_TILE) for x, y in heights}
    return {t: tile_fraction(stage, t[0] + offset[0], t[1] + offset[1]) for t in sorted(tiles)}


def breaking_offset(heights, stage, start=(0, 0), tries=64):
    """Next placement after ``start`` where this stage breaks at least one tile (or ``start``)."""
    if stage == "Intact":
        return start
    for i in range(1, tries + 1):
        offset = (start[0] + i, start[1])
        if any(f < 0.999 for f in tile_fractions(heights, stage, offset).values()):
            return offset
    return start


def damage_read(heights, stage, offset=(0, 0)):
    """Operator label as site_structure_damage_read computes it from stage + column integrity."""
    fracs = list(tile_fractions(heights, stage, offset).values()) or [1.0]
    mean = sum(fracs) / len(fracs)
    broken = sum(1 for f in fracs if f < 0.5)
    if stage == "Collapsed" or mean <= COLLAPSE_INTEGRITY:
        label = "Failed"
    elif stage == "Compromised" or (broken and mean < 0.7):
        label = "Breached"
    elif stage != "Intact" or mean < 0.98 or broken:
        label = "Damaged"
    else:
        label = "Operational"
    return dict(stage=stage, label=label, integrity=round(mean, 3), broken_tiles=broken, tiles=len(fracs))


def damage_note(heights, stage, offset=(0, 0)):
    read = damage_read(heights, stage, offset)
    if stage == "Intact":
        return "Damage preview · intact. Choose Damage under the preview to see how the game breaks this plan."
    lost = sum(heights.values()) - sum(damaged_heights(heights, stage, offset).values())
    text = (f"Damage preview · {stage} reads as {read['label']} in game: "
            f"{round(read['integrity']*100)}% integrity, {read['broken_tiles']} of {read['tiles']} tiles broken, "
            f"{lost} floors lost.")
    if not read["broken_tiles"]:
        text += " No tile breaks at this placement. Choose Another placement to see a hit."
    else:
        text += " Placement moves which tiles break."
    return text


# ---- Strikes: where a missile lands is where the building breaks ------------------------------
#
# Mirrors src/construction/blast.rs execute_blast_intents_system + carve_dam_columns: every 16 m
# footprint column loses integrity by its distance from the impact point. Linear falloff over the
# warhead radius (blast_radius_falloff), a spall rim out to 1.35 r, a seeded ragged factor per
# tile and impact (ragged_unit), then two overhang-settle passes in footprint order (row-major,
# footprint_rect_tiles). The stage pattern above is only the engine's fallback when fire or flood
# stamps a stage without a carve.

import re as _re

from rust_engine_mcp.paths import repo_root as _repo_root

TILE_M = 16.0
SPALL_SCALE = 1.35
OVERHANG_STEP = 0.22   # blast.rs DAM_OVERHANG_STEP
SITE_COLLAPSE_HIT_FRAC = 0.45   # blast.rs BLAST_SITE_COLLAPSE_HIT_FRAC
WARHEADS_RON = "assets/configs/combat/warheads_v1.ron"
BLAST_PROFILE_RON = "assets/configs/construction/blast_profile_v1.ron"
_U32 = 0xFFFFFFFF


def _ron_numbers(text):
    return {k: float(v) for k, v in _re.findall(r"\b([a-z_]+)\s*:\s*(-?[0-9.]+)", text)}


def warheads():
    """{id: dict(radius_m, damage, penetration_m)} from the game's warhead table."""
    text = (_repo_root()/WARHEADS_RON).read_text(encoding="utf-8")
    out = {}
    for block in _re.findall(r"\(\s*id:\s*\"([a-z0-9_]+)\"(.*?)\)", text, _re.S):
        nums = _ron_numbers(block[1])
        out[block[0]] = dict(radius_m=nums["blast_radius_m"], damage=nums["peak_damage"],
                             penetration_m=nums["penetration_m"])
    return out


def blast_profile():
    return _ron_numbers((_repo_root()/BLAST_PROFILE_RON).read_text(encoding="utf-8"))


def ragged_unit(tx, ty, cx, cy):
    """blast.rs ragged_unit: deterministic 0..1 per tile and impact centre (metres)."""
    h = ((tx & _U32) * 0x9E3779B1) & _U32
    h ^= ((ty & _U32) * 0x85EBCA77) & _U32
    h ^= ((int(cx * 100.0) & _U32) * 0xC2B2AE3D) & _U32
    h ^= int(cy * 100.0) & _U32
    h ^= h >> 16
    h = (h * 0x7FEB352D) & _U32
    h ^= h >> 15
    return h / float(_U32)


def strike_fractions(heights, strikes, offset=(0, 0)):
    """Remaining integrity per local tile after ``strikes`` [(x_m, y_m, warhead_id)] in local metres.

    Returns (fractions, read): read carries mean integrity, the engine stage and whether the
    whole site collapses (BLAST_SITE_COLLAPSE_HIT_FRAC of tiles at the demolish gate).
    """
    heads = warheads()
    prof = blast_profile()
    gate = max(prof.get("demolish_damage", 50.0), 1e-3)
    tiles = sorted({(x // BAYS_PER_TILE, y // BAYS_PER_TILE) for x, y in heights}, key=lambda t: (t[1], t[0]))
    cols = [1.0]*len(tiles)
    collapse = False
    ox, oy = offset
    for sx, sy, head in strikes:
        w = heads[head]
        r = max(w["radius_m"], 0.5)
        cx, cy = sx + ox*TILE_M, sy + oy*TILE_M
        pen = min(prof["penetration_mult_max"], max(prof["penetration_mult_min"],
                  1.0 + w["penetration_m"]*prof["penetration_scale"]))
        hit, dmg_sum = 0, 0.0
        for tx, ty in tiles:
            d = ((((tx+ox)+.5)*TILE_M - cx)**2 + (((ty+oy)+.5)*TILE_M - cy)**2) ** .5
            if d <= r:
                hit += 1
                dmg_sum += w["damage"]*max(0.0, 1.0 - d/r)
        if not hit:
            continue
        mean_dmg = dmg_sum / hit
        peak_loss = min(1.0, max(0.0, mean_dmg/gate*prof["dam_peak_loss_scale"]))
        spall = r*SPALL_SCALE
        for i, (tx, ty) in enumerate(tiles):
            wx, wy = ((tx+ox)+.5)*TILE_M, ((ty+oy)+.5)*TILE_M
            d = ((wx-cx)**2 + (wy-cy)**2) ** .5
            fall = max(0.0, 1.0 - d/r)
            ragged = 0.72 + 0.56*ragged_unit(tx+ox, ty+oy, cx, cy)
            if fall > 0:
                loss = min(1.0, max(0.0, peak_loss * fall**0.85 * pen * ragged))
            elif d <= spall:
                edge = min(1.0, max(0.0, 1.0 - min(1.0, max(0.0, (d-r)/max(spall-r, 0.25)))))
                loss = min(0.45, max(0.0, peak_loss*0.22*edge*pen*ragged))
            else:
                continue
            cols[i] = min(1.0, max(0.0, cols[i]-loss))
        for _ in range(2):
            for i in range(len(cols)):
                if cols[i] >= 0.999:
                    continue
                left = cols[i-1] if i > 0 else cols[i]
                right = cols[i+1] if i+1 < len(cols) else cols[i]
                cols[i] = min(cols[i], min(1.0, min(left, right) + OVERHANG_STEP))
        if hit/len(tiles) >= SITE_COLLAPSE_HIT_FRAC and mean_dmg >= gate:
            collapse = True
    mean = sum(cols)/len(cols) if cols else 1.0
    stage = integrity_stage(mean)
    if collapse or mean <= COLLAPSE_INTEGRITY:
        stage, collapse = "Collapsed", True
    return dict(zip(tiles, cols)), dict(integrity=round(mean, 3), stage=stage, collapse=collapse,
                                        broken_tiles=sum(1 for c in cols if c < 0.999), tiles=len(cols))


def integrity_stage(integrity):
    """demolish.rs destructible_stage_from_integrity."""
    i = min(1.0, max(0.0, integrity))
    if i <= min(0.5, max(0.05, COLLAPSE_INTEGRITY)):
        return "Collapsed"
    if i < 0.85:
        return "Compromised"
    if i < 0.98:
        return "Scarred"
    return "Intact"


def strike_note(heights, strikes, offset=(0, 0)):
    if not strikes:
        return "Strikes · click the plan to place an impact. Columns break by distance from it, as in game."
    _, read = strike_fractions(heights, strikes, offset)
    text = (f"Strikes · {len(strikes)} impact(s): {round(read['integrity']*100)}% integrity, "
            f"{read['broken_tiles']} of {read['tiles']} 16 m columns hit, stage {read['stage']}.")
    if read["collapse"]:
        text += " The whole site collapses and is demolished."
    return text
