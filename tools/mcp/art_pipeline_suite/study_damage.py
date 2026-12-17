"""Damage-stage preview for Studio buildings. Mirrors the engine; never defines its own stages.

Engine sources (read-only):
- src/render/pixel_world/layers.rs  damage_stage_column_fracs: per-tile remaining height
- src/construction/damage_read.rs   site_structure_damage_read: operator status label

The engine damages one column per 16 m gameplay tile, so four 4 m bays share one fraction.
The pattern is seeded by world tile coordinates. The preview assumes the site sits at the
local origin, so the broken tiles move when the building is placed elsewhere.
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


def damaged_heights(heights, stage):
    """Floors left standing per bay after the stage pattern (rounded down, engine cuts tops)."""
    if stage not in STAGES:
        raise ValueError(f"Unknown damage stage {stage}")
    out = {}
    for (x, y), floors in heights.items():
        frac = tile_fraction(stage, x // BAYS_PER_TILE, y // BAYS_PER_TILE)
        out[x, y] = int(floors * frac)
    return out


def tile_fractions(heights, stage):
    tiles = {(x // BAYS_PER_TILE, y // BAYS_PER_TILE) for x, y in heights}
    return {t: tile_fraction(stage, *t) for t in sorted(tiles)}


def damage_read(heights, stage):
    """Operator label as site_structure_damage_read computes it from stage + column integrity."""
    fracs = list(tile_fractions(heights, stage).values()) or [1.0]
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


def damage_note(heights, stage):
    read = damage_read(heights, stage)
    if stage == "Intact":
        return "Damage preview · intact. Pick a stage to see how the game breaks this plan."
    lost = sum(heights.values()) - sum(damaged_heights(heights, stage).values())
    return (f"Damage preview · {stage} reads as {read['label']} in game: "
            f"{round(read['integrity']*100)}% integrity, {read['broken_tiles']} of {read['tiles']} tiles broken, "
            f"{lost} floors lost. Placement moves which tiles break.")
