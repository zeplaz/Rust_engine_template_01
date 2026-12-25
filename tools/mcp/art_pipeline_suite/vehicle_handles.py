"""Drag handles on the vehicle picture: arrows, the pivot ring and the range of a moving part.

Pure functions first, then ``Handles``, which draws on a canvas the page owns. Nothing here touches a
vehicle document: the page gets a ``Change`` and writes it itself with ``apply``.

Stored points are Forward, Up, Right metres with every moving part at 0 degrees. ``moves`` lists the
turns that carry such a point into the posed picture, nearest first.
"""
from __future__ import annotations

import math
import sys
from dataclasses import dataclass, replace

import numpy as np

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp.vehicle_geometry import WORK_TIP, implement_chain, on_house

AXES = "FUR"
STEP_M, BIG_STEP_M = 0.1, 0.5
STEP_DEG, BIG_STEP_DEG = 1.0, 5.0
ARROW_PX, ARC_PX, REST_PX, FLAT_PX = 36, 72, 56, 20
CARD_PX = (250, 46)  # the number card, at (8, 8); the page keeps the model clear of it.
ALT = 0x20000 if sys.platform == "win32" else 0x8  # event.state bit, for press(alt=...)
# Arrow keys on the ground for each quarter of the view: (Up, Right) as (stored axis, sign).
_GROUND = (((0, 1), (2, 1)), ((2, -1), (0, 1)), ((0, -1), (2, -1)), ((2, 1), (0, -1)))
_NUDGES = ("Up", "Down", "Left", "Right", "Prior", "Next")


# ---- pure ----------------------------------------------------------------------------------


def view_point(point, facing: int) -> np.ndarray:
    """Screen metres (right, down) of a point or direction; the same view as ``vd.project``."""
    turn = math.pi / 2 - 2 * math.pi * facing / 8
    cos, sin = math.cos(turn), math.sin(turn)
    f, u, r = (float(v) for v in point)
    return np.array([f * cos + r * sin, -(u * .866 + (f * sin - r * cos) * .5)])


def to_screen(point, facing: int, scale: float, origin) -> np.ndarray:
    return view_point(point, facing) * scale + np.asarray(origin, float)


def carriers(data: dict, part: str, angles: dict | None = None, yaw: float = 0.0, pitch: float = 0.0,
             own: bool = True) -> tuple:
    """Turns ``(pivot, axis, radians)`` that carry a stored point of ``part`` into the posed picture.

    ``part`` is a mesh part name (``implement:boom``, ``turret``). ``angles`` are degrees by moving-part
    name, ``yaw`` and ``pitch`` radians. ``own=False`` leaves out the part's own turn (its pivot, its swing).
    """
    moves = []
    if part.startswith(vd.IMPLEMENT):
        name = part[len(vd.IMPLEMENT):]
        for row in implement_chain(data, name)[0 if own else 1:]:
            deg = (angles or {}).get(row["name"], row["rest_deg"])
            moves.append((tuple(row["pivot_m"]), 2, math.radians(deg)))
        turned = on_house(data, name)
    else:
        if part == "barrel" and own:
            moves.append((tuple(data["barrel"]["elevation_pivot_m"]), 2, pitch))
        turned = part == "barrel" or (part == "turret" and own)
    if turned and data.get("turret"):
        moves.append((tuple(data["turret"]["pivot_m"]), 1, yaw))
    return tuple(m for m in moves if m[2])


def posed(point, moves) -> np.ndarray:
    point = np.asarray(point, float)
    for pivot, axis, angle in moves:
        point = vd._about(point, np.asarray(pivot, float), axis, angle)
    return point


def turn_forward(vector, moves) -> np.ndarray:
    """A stored direction as it lies in the posed picture."""
    vector = np.asarray(vector, float)
    for _pivot, axis, angle in moves:
        vector = vd._about(vector, 0.0, axis, angle)
    return vector


def turn_back(vector, moves) -> np.ndarray:
    """A movement seen in the posed picture as the movement to store at 0 degrees."""
    vector = np.asarray(vector, float)
    for _pivot, axis, angle in reversed(moves):
        vector = vd._about(vector, 0.0, axis, -angle)
    return vector


def axis_drag(delta_px, facing: int, scale: float, axis: int, moves=()) -> float:
    """Stored metres along one axis for a screen drag. 0 when the axis points at the viewer."""
    along = view_point(turn_forward(np.eye(3)[axis], moves), facing)
    length = float(along @ along)
    return 0.0 if length < .04 else float(np.asarray(delta_px, float) @ along) / (length * scale)


def ground_drag(delta_px, facing: int, scale: float, moves=()) -> np.ndarray:
    """Stored movement for a screen drag over level ground."""
    basis = np.column_stack([view_point((1, 0, 0), facing), view_point((0, 0, 1), facing)])
    f, r = np.linalg.solve(basis, np.asarray(delta_px, float) / scale)
    return turn_back((f, 0.0, r), moves)


def _side(facing: int, moves) -> np.ndarray:
    return np.column_stack([view_point(turn_forward(np.eye(3)[k], moves), facing) for k in (0, 1)])


def arc_width(facing: int, moves=(), radius_px: float = ARC_PX) -> float:
    """Pixels across the narrow side of the range circle. Small when seen edge-on."""
    return 2 * radius_px * float(np.linalg.svd(_side(facing, moves), compute_uv=False)[-1])


def pointer_angle(pointer, pivot, facing: int, scale: float, origin, moves=(), near: float = 0.0):
    """Degrees of the pointer around a pivot, in the side plane, on the turn closest to ``near``.

    None when the plane is seen edge-on or the pointer sits on the pivot. ``moves`` are the carriers'.
    """
    if arc_width(facing, moves) < FLAT_PX:
        return None
    off = (np.asarray(pointer, float) - to_screen(posed(pivot, moves), facing, scale, origin)) / scale
    u, v = np.linalg.solve(_side(facing, moves), off)
    if math.hypot(u, v) < 1e-6:
        return None
    deg = math.degrees(math.atan2(v, u))
    return deg + 360 * round((near - deg) / 360)


def snap(value: float, step: float) -> float:
    return round(round(value / step) * step, 3) + 0.0


def limit(swing, which: str, value: float, step: float = STEP_DEG) -> tuple:
    """``(lowest, rest, highest)`` with one of ``low``, ``rest``, ``high`` set. A limit never crosses rest."""
    low, rest, high = swing
    value = min(180.0, max(-180.0, snap(value, step)))
    if which == "low":
        low = min(value, rest)
    elif which == "high":
        high = max(value, rest)
    else:
        rest = min(high, max(low, value))
    return low, rest, high


# ---- what is selected ----------------------------------------------------------------------


@dataclass(frozen=True)
class Target:
    part: str                  # "chassis", "turret", "implement:boom", "socket:hatch"
    box: int | None            # a box of a moving part
    at: tuple                  # stored point the arrows sit on
    moves: tuple = ()          # carriers of ``at``
    body_moves: tuple = ()     # carriers of a whole-part drag
    ring: bool = False         # the arrows move a moving part's pivot
    swing: tuple | None = None  # (lowest, rest, highest)


@dataclass(frozen=True)
class Change:
    part: str
    box: int | None
    kind: str                  # "move": value is the new stored point; "body": a movement; "range"
    value: tuple               # (F, U, R) metres, or (lowest, rest, highest) degrees
    alone: bool = False        # a body drag that leaves what the part carries where it is


def _implement(data: dict, part: str) -> dict:
    name = part[len(vd.IMPLEMENT):]
    return next(row for row in data["implements"] if row["name"] == name)


def target(data: dict, part: str, box: int | None = None, angles: dict | None = None, yaw: float = 0.0,
           pitch: float = 0.0) -> Target | None:
    """The handles of a selection, or None for a part with no place to drag (wheels, tracks)."""
    def moves(name, own=True):
        return carriers(data, name, angles, yaw, pitch, own)

    if part.startswith("socket:"):
        at = next(s["translation_m"] for s in data["sockets"] if s["name"] == part[7:])
        rows = data.get("implements")
        carried = moves(vd.IMPLEMENT + rows[-1]["name"]) if part[7:] == WORK_TIP and rows else ()
        return Target(part, None, tuple(at), carried, carried)
    if part.startswith(vd.IMPLEMENT):
        row = _implement(data, part)
        if box is not None:
            own = moves(part)
            return Target(part, box, tuple(row["parts"][box]["center_m"]), own, own)
        low, high = row["range_deg"]
        parent = moves(part, own=False)
        return Target(part, None, tuple(row["pivot_m"]), parent, parent, True,
                      (low, row["rest_deg"], high) if low < high else None)
    spec = data.get(part)
    if not spec or "center_m" not in spec:
        return None
    body = moves("barrel", own=False) if part == "barrel" else ()
    return Target(part, None, tuple(spec["center_m"]), moves(part), body)


def _shift(spec: dict, delta, *keys) -> None:
    for key in keys:
        if key in spec:
            spec[key] = [round(a + b, 3) + 0.0 for a, b in zip(spec[key], delta)]


def apply(data: dict, change: Change) -> None:
    """Write one change into a vehicle record: a copy for the preview, ``doc.change`` for the commit."""
    part, box, value = change.part, change.box, change.value
    implement = part.startswith(vd.IMPLEMENT)
    socket = next(s for s in data["sockets"] if s["name"] == part[7:]) if part.startswith("socket:") else None
    if change.kind == "range":
        row = _implement(data, part)
        row["range_deg"], row["rest_deg"] = [value[0], value[2]], value[1]
    elif change.kind == "move":
        if socket:
            socket["translation_m"] = list(value)
        elif not implement:
            data[part]["center_m"] = list(value)
        elif box is None:
            _implement(data, part)["pivot_m"] = list(value)
        else:
            _implement(data, part)["parts"][box]["center_m"] = list(value)
    elif socket:
        _shift(socket, value, "translation_m")
    elif box is not None:
        _shift(_implement(data, part)["parts"][box], value, "center_m")
    else:
        rows = data.get("implements") or []
        moved = {part[len(vd.IMPLEMENT):]} if implement else set()
        if not implement:
            _shift(data[part], value, "center_m", "pivot_m", "elevation_pivot_m")
        if not change.alone:
            if part == "turret":
                if data.get("barrel"):
                    _shift(data["barrel"], value, "center_m", "elevation_pivot_m")
                moved |= {r["name"] for r in rows if on_house(data, r["name"])}
            for row in rows:  # parents come first
                if row.get("parent") in moved:
                    moved.add(row["name"])
        for row in rows:
            if row["name"] in moved:
                _shift(row, value, "pivot_m")
                for spec in row["parts"]:
                    _shift(spec, value, "center_m")
        if rows and rows[-1]["name"] in moved:
            for s in data["sockets"]:
                if s["name"] == WORK_TIP:
                    _shift(s, value, "translation_m")


# ---- on the canvas -------------------------------------------------------------------------


def _away(p, a, b) -> float:
    """Distance from ``p`` to the segment ``a``-``b``."""
    p, a, b = (np.asarray(v, float) for v in (p, a, b))
    along = b - a
    t = min(1.0, max(0.0, float((p - a) @ along) / max(float(along @ along), 1e-9)))
    return float(np.linalg.norm(p - a - along * t))


class Handles:
    """Handles of one selection on the page's picture canvas.

    ``on_preview(change)`` follows a drag or a held key, ``on_commit(change)`` ends it once,
    ``on_cancel()`` asks for the unchanged picture again, ``on_click(x, y)`` is a body press that never moved.
    The page calls ``show`` after each redraw and ``press`` from its own click; the rest is bound here.
    """

    def __init__(self, canvas, *, on_preview, on_commit, on_cancel=lambda: None, on_click=lambda x, y: None):
        from . import design_lab as ui

        self.ui, self.canvas = ui, canvas
        self.on_preview, self.on_commit, self.on_cancel, self.on_click = on_preview, on_commit, on_cancel, on_click
        self.target, self.view, self.picked = None, (0, 1.0, (0.0, 0.0)), "move"
        self._held = None  # the gesture in progress
        canvas.configure(takefocus=1, highlightthickness=2, highlightcolor=ui.ACCENT, highlightbackground=ui.CARD)
        canvas.bind("<B1-Motion>", lambda e: self.drag(e.x, e.y, bool(e.state & 1)), add="+")
        canvas.bind("<ButtonRelease-1>", lambda _e: self.release(), add="+")
        canvas.bind("<Escape>", lambda _e: "break" if self.cancel() else None, add="+")
        canvas.bind("<KeyPress>", lambda e: "break" if self.key(e.keysym, bool(e.state & 1)) else None, add="+")
        canvas.bind("<KeyRelease>", lambda e: self.key_release(e.keysym), add="+")
        canvas.bind("<FocusOut>", lambda _e: self._held and self._held["keys"] and self._finish(), add="+")

    @property
    def busy(self) -> bool:
        return self._held is not None

    @property
    def hint(self) -> str:
        shown = self._shown()
        if shown is None:
            return ""
        if shown.swing and arc_width(self.view[0], shown.moves) < FLAT_PX:
            return "The range is seen edge-on. Press Side view to drag it."
        if shown.swing:
            return "Drag an arrow to move the pivot; drag a square to set a limit. Esc cancels."
        return "Drag an arrow to move it. Esc cancels."

    def show(self, target: Target | None, facing: int = 0, scale: float = 1.0, origin=(0.0, 0.0)) -> None:
        """Draw for a selection. Pass None for nothing, a hidden or a locked part."""
        old = self.target
        if old and (target is None or (target.part, target.box) != (old.part, old.box)):
            self.cancel()
            self.picked = "move"
        self.target, self.view = target, (facing, scale, (float(origin[0]), float(origin[1])))
        self._draw()

    # ---- geometry on screen ----------------------------------------------------------------

    def _shown(self) -> Target | None:
        """The selection with the gesture's values."""
        held = self._held
        if held is None:
            return self.target
        start, change = held["start"], held["change"]
        if change is None:
            return start
        if change.kind == "range":
            return replace(start, swing=change.value)
        at = change.value if change.kind == "move" else tuple(np.add(start.at, change.value))
        return replace(start, at=at)

    def _points(self, shown: Target) -> dict:
        """Screen places of every handle."""
        facing, scale, origin = self.view
        at = lambda p: to_screen(posed(p, shown.moves), facing, scale, origin)
        out = {"pivot": at(shown.at)}
        for i, name in enumerate(AXES):
            along = view_point(turn_forward(np.eye(3)[i], shown.moves), facing)
            if np.linalg.norm(along) >= .2:
                out[name] = out["pivot"] + along * ARROW_PX
        if shown.swing:
            for name, deg, far in zip(("low", "rest", "high"), shown.swing, (ARC_PX, REST_PX, ARC_PX)):
                out[name] = at(self._spoke(shown, deg, far))
        return out

    def _spoke(self, shown: Target, deg: float, far_px: float) -> tuple:
        far = far_px / self.view[1]
        a = math.radians(deg)
        return shown.at[0] + far * math.cos(a), shown.at[1] + far * math.sin(a), shown.at[2]

    def hit(self, x, y) -> str | None:
        """``low``, ``rest``, ``high``, ``F``, ``U``, ``R``, ``pivot`` or None."""
        shown = self._shown()
        if shown is None:
            return None
        points, here = self._points(shown), np.array([x, y], float)
        near = lambda name: float(np.linalg.norm(points[name] - here))
        swings = ("rest", "low", "high") if shown.swing and arc_width(self.view[0], shown.moves) >= FLAT_PX else ()
        for names, reach in ((swings, 8), ([n for n in AXES if n in points], 8), (["pivot"], 8)):
            found = [n for n in names if near(n) <= reach]
            if found:
                return min(found, key=near)
        lines = {n: _away(here, points["pivot"], points[n]) for n in AXES if n in points}
        best = min(lines, key=lines.get, default=None)
        return best if best and lines[best] <= 6 else None

    # ---- gestures --------------------------------------------------------------------------

    def _begin(self, handle, keys=False, at=(0.0, 0.0), alone=False) -> None:
        self._held = dict(start=self.target, view=self.view, handle=handle, keys=keys, at=at, alone=alone,
                          change=None, angle=None, turned=0.0, moved=False, previewed=False)

    def press(self, x, y, *, body: bool = False, alt: bool = False) -> bool:
        """Start a drag. ``body`` says the pointer is on the selected part itself. False: nothing held."""
        if self.target is None:
            return False
        self.cancel()
        handle = self.hit(x, y) or ("body" if body else None)
        if handle is None:
            return False
        self.canvas.focus_set()
        self._begin(handle, at=(x, y), alone=alt)
        if handle in ("low", "rest", "high"):
            self.picked = handle
            swing = self.target.swing
            facing, scale, origin = self.view
            self._held["angle"] = pointer_angle(
                (x, y), self.target.at, facing, scale, origin, self.target.moves,
                near=swing[("low", "rest", "high").index(handle)])
        else:
            self.picked = "move"
        self._draw()
        return True

    def drag(self, x, y, shift: bool = False) -> None:
        held = self._held
        if held is None or held["keys"]:
            return
        delta = (x - held["at"][0], y - held["at"][1])
        if not held["moved"] and math.hypot(*delta) < 3:
            return
        held["moved"] = True
        start, handle = held["start"], held["handle"]
        facing, scale, origin = held["view"]
        step = BIG_STEP_M if shift else STEP_M
        if handle in ("low", "rest", "high"):
            now = pointer_angle((x, y), start.at, facing, scale, origin, start.moves,
                                near=(held["angle"] or 0.0) + held["turned"])
            if now is None or held["angle"] is None:
                return
            held["turned"] = now - held["angle"]
            i = ("low", "rest", "high").index(handle)
            swing = limit(start.swing, handle, start.swing[i] + held["turned"],
                          BIG_STEP_DEG if shift else STEP_DEG)
            self._set("range", swing)
        elif handle in AXES:
            axis = AXES.index(handle)
            at = list(start.at)
            at[axis] = round(at[axis] + snap(axis_drag(delta, facing, scale, axis, start.moves), step), 3)
            self._set("move", tuple(at))
        else:
            moves = start.moves if handle == "pivot" else start.body_moves
            by = tuple(snap(float(v), step) for v in ground_drag(delta, facing, scale, moves))
            if handle == "pivot":
                self._set("move", tuple(round(a + b, 3) for a, b in zip(start.at, by)))
            else:
                self._set("body", by)

    def _set(self, kind: str, value: tuple) -> None:
        held = self._held
        start = held["start"]
        change = Change(start.part, start.box, kind, value, held["alone"])
        if change == held["change"] or (not held["previewed"] and value == self._unchanged(start, kind)):
            return
        held["change"], held["previewed"] = change, True
        self.on_preview(change)
        self._draw()

    @staticmethod
    def _unchanged(start: Target, kind: str) -> tuple:
        return start.swing if kind == "range" else start.at if kind == "move" else (0.0, 0.0, 0.0)

    def release(self) -> None:
        held = self._held
        if held is None or held["keys"]:
            return
        if held["handle"] == "body" and not held["moved"]:
            self._held = None
            self.on_click(*held["at"])
            return
        self._finish()

    def _finish(self) -> None:
        held, shown = self._held, self._shown()
        self._held = None
        change = held["change"]
        if change and change.value != self._unchanged(held["start"], change.kind):
            self.target = shown
            self.on_commit(change)
        elif held["previewed"]:
            self.on_cancel()
        self._draw()

    def cancel(self) -> bool:
        """Drop the gesture in progress. True when there was one."""
        held, self._held = self._held, None
        if held is None:
            return False
        self.target = held["start"]
        if held["previewed"]:
            self.on_cancel()
        self._draw()
        return True

    def key(self, keysym: str, shift: bool = False) -> bool:
        """H picks the next handle; arrows and PgUp/PgDn nudge it. False: not used here."""
        if self.target is None:
            return False
        if keysym.lower() == "h":
            order = ("move", "low", "rest", "high") if self.target.swing else ("move",)
            self.picked = order[(order.index(self.picked) + 1) % len(order)] if self.picked in order else "move"
            self._draw()
            return True
        if keysym not in _NUDGES or (self._held and not self._held["keys"]):
            return False
        if self.picked != "move" and keysym in ("Prior", "Next"):
            return False
        if self._held is None:
            self._begin(self.picked, keys=True)
        shown = self._shown()
        sign = 1 if keysym in ("Up", "Right", "Prior") else -1
        if self.picked != "move":
            i = ("low", "rest", "high").index(self.picked)
            by = sign * (BIG_STEP_DEG if shift else STEP_DEG)
            self._set("range", limit(shown.swing, self.picked, shown.swing[i] + by))
            return True
        if keysym in ("Prior", "Next"):
            axis = 1
        else:
            up, right = _GROUND[((self.view[0] + 1) // 2) % 4]
            axis, toward = up if keysym in ("Up", "Down") else right
            sign *= toward
        at = list(shown.at)
        at[axis] = round(at[axis] + sign * (BIG_STEP_M if shift else STEP_M), 3)
        self._set("move", tuple(at))
        return True

    def key_release(self, keysym: str) -> None:
        if keysym in _NUDGES and self._held and self._held["keys"]:
            self._finish()

    # ---- drawing ---------------------------------------------------------------------------

    def card(self) -> tuple[str, ...]:
        shown = self._shown()
        if shown is None:
            return ()
        name = "Pivot" if shown.ring else "Point" if shown.part.startswith("socket:") else "Centre"
        lines = [f"{name}  " + " · ".join(f"{a} {v:.3f}" for a, v in zip(AXES, shown.at)) + " m"]
        if shown.swing:
            low, rest, high = shown.swing
            lines.append(f"Angle  {low:g}°  rest {rest:g}°  {high:g}°")
        elif shown.ring:
            lines.append("does not move")
        return tuple(lines)

    def _draw(self) -> None:
        canvas, ui, shown = self.canvas, self.ui, self._shown()
        canvas.delete("handle")
        if shown is None:
            return
        points = self._points(shown)
        cx, cy = points["pivot"]

        def mark(maker, *coords, name="", **kw):
            return maker(*coords, tags=("handle", f"handle:{name}") if name else ("handle",), **kw)

        def words(x, y, text, **kw):
            item = canvas.create_text(x, y, text=text, fill=ui.INK, font=("Segoe UI", 9), tags="handle", **kw)
            box = canvas.create_rectangle(canvas.bbox(item), fill=ui.BG, outline="", tags="handle")
            canvas.tag_lower(box, item)

        if shown.swing:
            facing, scale, origin = self.view
            low, rest, high = shown.swing
            arc = [to_screen(posed(self._spoke(shown, low + (high - low) * i / 36, ARC_PX), shown.moves),
                             facing, scale, origin) for i in range(37)]
            mark(canvas.create_line, *np.concatenate(arc).tolist(), fill=ui.WARN, width=2, name="arc")
            for name, deg in (("low", low), ("high", high)):
                x, y = points[name]
                mark(canvas.create_line, cx, cy, x, y, fill=ui.WARN)
                r = 7 if self.picked == name else 5
                mark(canvas.create_rectangle, x - r, y - r, x + r, y + r, name=name, width=2, outline=ui.WARN,
                     fill=ui.WARN if self.picked == name else ui.BG)
                out = np.array([x - cx, y - cy])
                out = points[name] + out / max(float(np.linalg.norm(out)), 1e-6) * 22
                words(out[0], out[1], f"{deg:g}°")
            x, y = points["rest"]
            r = 7 if self.picked == "rest" else 5
            mark(canvas.create_line, cx, cy, x, y, fill=ui.ACCENT, width=2)
            mark(canvas.create_oval, x - r, y - r, x + r, y + r, fill=ui.ACCENT, outline=ui.BG, name="rest")
        for name in AXES:
            if name not in points:
                continue
            x, y = points[name]
            mark(canvas.create_line, cx, cy, x, y, fill=ui.INK, width=3 if self.picked == "move" else 2,
                 arrow="last", name=name)
            tip = points[name] + (points[name] - points["pivot"]) * .28
            words(tip[0], tip[1], name)
        if shown.ring:
            mark(canvas.create_oval, cx - 7, cy - 7, cx + 7, cy + 7, outline=ui.INK, width=2, name="pivot")
        card = mark(canvas.create_rectangle, 8, 8, 8 + CARD_PX[0], 8 + CARD_PX[1], fill=ui.BG, outline=ui.MUTED,
                    name="card")
        right, below = 8 + CARD_PX[0], 12
        for line in self.card():  # Larger text grows the card; it never spills out of it.
            item = mark(canvas.create_text, 16, below, text=line, anchor="nw", fill=ui.INK, font=("Segoe UI", 9))
            _, _, x1, y1 = canvas.bbox(item)
            right, below = max(right, x1 + 8), max(below + 18, y1)
        canvas.coords(card, 8, 8, right, max(8 + CARD_PX[1], below + 2))
