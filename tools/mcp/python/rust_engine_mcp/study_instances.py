"""C3 stable equipment identity, separate from coordinate keys.

``Study.equipment`` stays ``(x, y, piece_id, turn)`` and ``Study.finishes`` stays the coordinate-keyed
``(x, y, piece_id, material)`` mirror. The package exporter adds ``instance_id`` to each row.
Draft identity lives beside them:

* ``Study.equipment_ids`` — ``(instance_id, x, y, piece_id, turn)``: the last row each id was seen at.
* ``Study.instance_finishes`` — ``(instance_id, material)``: finish overrides keyed by instance.

``instances`` resolves ids for the current rows without mutating anything: an exact row match keeps its
id, a row that some other edit shifted (crop, reposition) keeps the id of the nearest unmatched record
of the same piece, and anything left over gets the next free id. ``reconcile`` writes that resolution
back and rebuilds the coordinate finish mirror, migrating legacy ``(x, y, piece)`` finish rows to their
instance on the first equipment edit (``finish_of`` already resolves them on load). Move, turn, swap and the sort after every edit keep the id (``study_equipment``).
"""
from __future__ import annotations

from dataclasses import replace

ID_PREFIX = "eq"
_ID_CHARS = set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-")


def _valid_id(iid) -> bool:
    return isinstance(iid, str) and 0 < len(iid) <= 32 and set(iid) <= _ID_CHARS


def check_fields(study) -> None:
    """Validation for the two identity fields (called from ``Study.__post_init__``)."""
    if len(study.equipment_ids) > 200 or len(study.instance_finishes) > 200:
        raise ValueError("Too many equipment instances")
    seen = set()
    for row in study.equipment_ids:
        if (not isinstance(row, tuple) or len(row) != 5 or not _valid_id(row[0]) or row[0] in seen
                or any(type(v) is not int for v in (row[1], row[2], row[4])) or not isinstance(row[3], str)):
            raise ValueError("Invalid equipment instance id")
        seen.add(row[0])
    owners = set()
    for row in study.instance_finishes:
        if (not isinstance(row, tuple) or len(row) != 2 or not _valid_id(row[0]) or row[0] in owners
                or not isinstance(row[1], str) or not 0 < len(row[1]) <= 64):
            raise ValueError("Invalid equipment instance finish")
        owners.add(row[0])


def _next_id(used: set[str]) -> str:
    n = 1
    for iid in used:
        if iid.startswith(ID_PREFIX) and iid[len(ID_PREFIX):].isdigit():
            n = max(n, int(iid[len(ID_PREFIX):]) + 1)
    candidate = f"{ID_PREFIX}{n:03d}"
    if _valid_id(candidate):
        return candidate
    n = 1
    while f"{ID_PREFIX}{n:03d}" in used:
        n += 1
    return f"{ID_PREFIX}{n:03d}"


def ensure_export_ids(rows) -> None:
    """Validate supplied IDs and fill legacy and painted rows in lot-space order."""
    used = set()
    missing = []
    for row in rows:
        if "instance_id" not in row:
            missing.append(row)
            continue
        iid = row["instance_id"]
        if not _valid_id(iid):
            raise ValueError(f"Invalid equipment instance ID {iid!r}.")
        if iid in used:
            raise ValueError(f"Duplicate equipment instance ID {iid!r}.")
        used.add(iid)
    for row in sorted(missing, key=lambda r: (r["y"], r["x"], r["piece_id"], r.get("turn", 0))):
        iid = _next_id(used)
        row["instance_id"] = iid
        used.add(iid)


def instances(study) -> list[tuple[str, tuple]]:
    """``(instance_id, row)`` for every row of ``study.equipment``, in equipment order."""
    return [(iid, row) for iid, row, _ in _resolve(study)]


def _resolve(study) -> list[tuple[str, tuple, bool]]:
    """``(instance_id, row, exact)``; ``exact`` is False for a shifted or new row.

    Only an exact match trusts its own instance finish; a shifted row takes the coordinate mirror at its
    new place (the edit that moved it moved the mirror too), so a stale record never resurrects a finish.
    """
    rows = list(study.equipment)
    ids: list[str | None] = [None] * len(rows)
    records = [(r[0], tuple(r[1:])) for r in study.equipment_ids]
    left = []
    pinned = {pin[0] for row in study.connectors if len(row) == 4 for pin in row[3]}
    for iid, rec in records:
        hit = next((i for i, row in enumerate(rows) if ids[i] is None and tuple(row) == rec), None)
        if hit is None and iid not in pinned:
            left.append((iid, rec))
        elif hit is not None:
            ids[hit] = iid
    exact = [i is not None for i in ids]
    for iid, rec in left:  # shifted by an edit outside study_equipment: nearest same piece
        free = [i for i, row in enumerate(rows) if ids[i] is None and row[2] == rec[2]]
        if free:
            best = min(free, key=lambda i: (abs(rows[i][0] - rec[0]) + abs(rows[i][1] - rec[1]), i))
            ids[best] = iid
    used = {i for i in ids if i}
    for i, value in enumerate(ids):
        if value is None:
            ids[i] = _next_id(used | pinned | {r[0] for r in study.equipment_ids})
            used.add(ids[i])
    return [(iid, tuple(row), exact[i]) for i, (iid, row) in enumerate(zip(ids, rows))]


def id_at(study, index: int) -> str:
    return instances(study)[index][0]


def index_of_id(study, iid: str) -> int | None:
    """Equipment row index of an instance (reselect after any sort)."""
    return next((i for i, (j, _) in enumerate(instances(study)) if j == iid), None)


def row_of(study, iid: str) -> tuple | None:
    i = index_of_id(study, iid)
    return None if i is None else tuple(study.equipment[i])


def finish_of(study, iid: str) -> str | None:
    """Finish override of an instance, or None for the kit default."""
    hit = next(((row, exact) for j, row, exact in _resolve(study) if j == iid), None)
    if hit is None:
        return None
    row, exact = hit
    own = dict(study.instance_finishes)
    if exact and iid in own:
        return own[iid]
    return next((f[3] for f in study.finishes if tuple(f[:3]) == tuple(row[:3])), None)


def reconcile(study, *, finishes: dict[str, str | None] | None = None):
    """Write resolved ids back and rebuild the coordinate finish mirror from instance finishes.

    ``finishes`` overrides per instance id (None clears). Legacy coordinate rows without an instance
    entry migrate to the instance at that row. Finishes of removed instances are dropped.
    """
    detail = _resolve(study)
    pairs = [(iid, row) for iid, row, _ in detail]
    own = dict(study.instance_finishes)
    legacy = {tuple(f[:3]): f[3] for f in study.finishes}
    resolved: dict[str, str] = {}
    for iid, row, exact in detail:
        if finishes is not None and iid in finishes:
            value = finishes[iid]
        elif exact and iid in own:
            value = own[iid]
        else:
            value = legacy.get(tuple(row[:3]))
        if value:
            resolved[iid] = value
    rows = dict(pairs)
    mirror = tuple(sorted((rows[i][0], rows[i][1], rows[i][2], m) for i, m in resolved.items()))
    out = replace(study,
                  equipment_ids=tuple(sorted((iid, *row) for iid, row in pairs)),
                  instance_finishes=tuple(sorted(resolved.items())),
                  finishes=mirror)
    return out if out != study else study


def with_row(study, iid: str, row: tuple):
    """Record that ``iid`` now sits at ``row`` (move, turn, swap) before rows are re-sorted."""
    recs = [r for r in study.equipment_ids if r[0] != iid]
    return replace(study, equipment_ids=tuple(sorted((*recs, (iid, *row)))))


def without(study, iid: str):
    return replace(study,
                   equipment_ids=tuple(r for r in study.equipment_ids if r[0] != iid),
                   instance_finishes=tuple(r for r in study.instance_finishes if r[0] != iid))
