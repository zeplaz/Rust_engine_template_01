"""The pose strip under the vehicle picture: look at a vehicle with its joints turned.

A pose is ``{joint: degrees}``; a joint left out stands at rest. It is held here only: never saved,
never undone, and the vehicle document is only read.
"""
from __future__ import annotations

import json
import math
import os
import time
import tkinter as tk
from dataclasses import dataclass
from pathlib import Path

from rust_engine_mcp import ron_lite, vehicle_document as vd

from .scrollable import ScrollableFrame

LEG_S, TICK_MS = 1.5, 50
ROW_PX, ROWS_SHOWN = 30, 4


@dataclass(frozen=True)
class Joint:
    key: str     # "turret", "barrel", "implement:boom"
    title: str
    low: float
    high: float
    rest: float


def joints(data: dict) -> list[Joint]:
    """Every joint with a range: upper body, gun, then moving parts with their carriers first."""
    out = []
    if data.get("turret"):
        out.append(Joint("turret", "Upper body" if data.get("kind") in vd.MACHINE_KINDS else "Turret", -180, 180, 0))
    if data.get("barrel"):
        out.append(Joint("barrel", "Gun", -10, 45, 0))
    for row in data.get("implements") or []:
        low, high = row["range_deg"]
        if low < high:
            out.append(Joint(vd.IMPLEMENT + row["name"], vd.label(row["name"]), low, high, row["rest_deg"]))
    if (data.get("turret") or data.get("kind") == "truck") and (data.get("wheels") or data.get("tracks")) and data.get("kind") not in vd.MACHINE_KINDS:
        out.append(Joint("roll", "Wheel rotation", -180, 180, 0))
    return out


def pose_args(pose: dict) -> tuple[dict, float, float]:
    """``(angles by moving part, yaw radians, pitch radians)`` of a pose, for the handles."""
    angles = {k[len(vd.IMPLEMENT):]: v for k, v in pose.items() if k.startswith(vd.IMPLEMENT)}
    return angles, math.radians(pose.get("turret", 0)), math.radians(pose.get("barrel", 0))


_POSED: dict[tuple, list[tuple]] = {}


def posed_mesh(data: dict, state: str, pose: dict) -> list[tuple]:
    """``vd.mesh`` in a pose. Straight (0 degrees) may lie outside a joint's range, so it is widened here.

    The last few results are kept: one redraw asks for the same shape several times.
    """
    key = (json.dumps(data), state, json.dumps(pose))
    if key not in _POSED:
        if len(_POSED) >= 12:
            _POSED.pop(next(iter(_POSED)))
        _POSED[key] = _posed_mesh(data, state, pose)
    return list(_POSED[key])


def _posed_mesh(data: dict, state: str, pose: dict) -> list[tuple]:
    angles, yaw, pitch = pose_args(pose)
    rows = data.get("implements") or []
    angles = {k: v for k, v in angles.items() if any(r["name"] == k for r in rows)}
    if angles:
        data = {**data, "implements": [{**r, "range_deg": [-180, 180]} if r["name"] in angles else r for r in rows]}
    radius = (data.get("wheels") or {}).get("diameter_m", 0) * .5
    if track := data.get("tracks"):
        radius = track["height_m"] * .36
    distance = None if data.get("kind") in vd.MACHINE_KINDS else radius * math.radians(pose.get("roll", 0))
    return vd.pose(data, vd.mesh(data, state, angles, travel_m=distance), yaw, pitch)


def below_ground(data: dict, pose: dict, state: str = "empty") -> list[str]:
    """Names of the moving parts that reach under the ground in this pose."""
    floor = data["ground_contact_y"] - .05
    low = {q[3] for q in posed_mesh(data, state, pose)
           if q[3].startswith(vd.IMPLEMENT) and float(q[0][:, 1].min()) < floor}
    return [vd.label(r["name"]) for r in data.get("implements") or [] if vd.IMPLEMENT + r["name"] in low]


def sweep_pose(moving: list[Joint], seconds: float) -> dict | None:
    """Rest, lowest, highest, rest for one joint after another; None when done."""
    leg = int(seconds // LEG_S)
    if leg >= 3 * len(moving):
        return None
    joint = moving[leg // 3]
    a, b = ((joint.rest, joint.low), (joint.low, joint.high), (joint.high, joint.rest))[leg % 3]
    return {joint.key: a + (b - a) * (seconds / LEG_S - leg)}


def limit_poses(moving: list[Joint]) -> list[dict]:
    """The same round as still positions, for reduced motion."""
    return [{}] + [{j.key: v} for j in moving for v in (j.low, j.high, j.rest)]


def reduced_motion(lab=None) -> bool:
    """The Studio's Pause motion, or the game's saved Reduced motion option."""
    animate = getattr(lab, "animate", None)
    if animate is not None and not animate.get():
        return True
    # src/gui/input_bindings.rs user_options_root
    if os.environ.get("APPDATA"):
        root = Path(os.environ["APPDATA"]) / "proc_A_dine01"
    elif os.environ.get("HOME"):
        root = Path(os.environ["HOME"]) / ".local/share/proc_A_dine01"
    else:
        root = Path("user_settings")
    try:
        return bool(ron_lite.load_path(root / "reduced_motion.ron").get("enabled"))
    except (OSError, ValueError, AttributeError):
        return False


class PoseStrip(tk.Frame):
    """``on_pose(pose, moving)``: ``moving`` while a slider is held or a sweep runs (redraw the main
    picture only), False when it settles (redraw the eight angles too)."""

    def __init__(self, parent, on_pose, *, reduced=reduced_motion):
        from . import design_lab as ui

        super().__init__(parent, bg=ui.BG)
        self.ui, self.on_pose, self.reduced = ui, on_pose, reduced
        self.clock = time.monotonic
        self.data, self.joints, self.rows = None, [], {}
        self.selected = self._only = None
        self._pose: dict[str, float] = {}
        self._before = self._job = None
        self._queue: list[dict] = []
        head = tk.Frame(self, bg=ui.BG)
        head.pack(fill="x")
        self.buttons = {}
        for key, name, action in (("rest", "Rest", self.rest), ("straight", "Straight (0°)", self.straight),
                                  ("sweep", "▶ Sweep", self._sweep_button)):
            self.buttons[key] = ui.button(head, name, action, pady=2)
            self.buttons[key].pack(side="left", padx=(0, 6))
        said = ui.label(head, "Looking only. Never saved.", color=ui.MUTED, size=9, justify="left")
        said.pack(side="left", fill="x", expand=True, padx=(4, 0))
        said.bind("<Configure>", lambda e: said.configure(wraplength=max(90, e.width - 6)))
        self.ground = ui.label(self, "", color=ui.WARN, size=9)
        self.ground.pack(side="bottom", fill="x")
        self.scroll = ScrollableFrame(self)
        self.scroll.pack(fill="x", pady=(4, 0))
        self.scroll._canvas.configure(bg=ui.BG, height=ROW_PX)
        self.grid_frame = tk.Frame(self.scroll.interior, bg=ui.BG)
        self.grid_frame.pack(fill="x")
        for column in (0, 1):
            self.grid_frame.columnconfigure(column, weight=1, uniform="joint")
        self._watch_window()

    def _watch_window(self):
        """One set of bindings per window, for whichever strip is newest: pages are rebuilt often."""
        top = self.winfo_toplevel()
        watched = getattr(top, "_pose_strip", None)
        top._pose_strip = self
        if watched is not None:
            return

        def interrupt(event):
            top._pose_strip._interrupt(event)

        top.bind("<Button>", interrupt, add="+")
        top.bind("<Escape>", interrupt, add="+")

    # ---- pose ------------------------------------------------------------------------------

    def pose(self) -> dict:
        return dict(self._pose)

    @property
    def sweeping(self) -> bool:
        return self._before is not None

    def load(self, data: dict | None) -> None:
        """Follow the vehicle, also after every edit: stops a sweep and keeps the pose that still fits."""
        self.stop()
        self.data = data
        found = joints(data) if data else []
        rebuild = [(j.key, j.title, j.low, j.high) for j in found] != [
            (j.key, j.title, j.low, j.high) for j in self.joints]
        self.joints = found
        self._pose = {j.key: min(max(j.high, 0), max(min(j.low, 0), self._pose[j.key]))
                      for j in found if j.key in self._pose}
        if rebuild:
            self._build()
        self._show()
        self._label_sweep()

    def set(self, key: str, degrees: float, moving: bool = False) -> None:
        """Turn one joint, held inside its range."""
        self.stop()
        joint = next(j for j in self.joints if j.key == key)
        self._pose[key] = min(joint.high, max(joint.low, float(degrees)))
        self._changed(moving)

    def rest(self) -> None:
        self.stop()
        self._pose = {}
        self._changed(False)

    def straight(self) -> None:
        """The shape as written: every joint at 0 degrees, inside its range or not."""
        self.stop()
        self._pose = {j.key: 0.0 for j in self.joints}
        self._changed(False)

    def select(self, key: str | None) -> None:
        """Mark the selected joint; a sweep then turns only that one."""
        if key != self.selected:
            self.stop()
            self.selected = key
            self._arrange()

    def only(self, key: str | None) -> None:
        """Small window: show one joint's row, or all with None."""
        self._only = key
        self._arrange()

    def _changed(self, moving: bool) -> None:
        self._show()
        self.on_pose(self.pose(), moving)

    # ---- sweep -----------------------------------------------------------------------------

    def _moving(self) -> list[Joint]:
        return [j for j in self.joints if j.key == self.selected] or self.joints

    def motion(self) -> list[dict]:
        """Positions all along the running sweep, so the picture can fit the whole of it."""
        if not self.sweeping:
            return []
        # A turning arm can reach furthest between its limits, so the way there is sampled too.
        return [{j.key: j.low + (j.high - j.low) * i / 8} for j in self._swept for i in range(9)]

    def sweep(self) -> None:
        """Start a sweep; with reduced motion, step to the next limit."""
        if not self.joints:
            return
        if self.reduced():
            if not self.sweeping:
                self._swept = self._moving()
                self._before, self._queue = self.pose(), limit_poses(self._swept)
            if not self._queue:
                self.stop()
                return
            self._pose = self._queue.pop(0)
            self._changed(False)
            return
        self.stop()
        self._before, self._started, self._swept = self.pose(), self.clock(), self._moving()
        self._label_sweep()
        self._tick()

    def _sweep_button(self) -> None:
        if self.sweeping and not self.reduced():
            self.stop()
        else:
            self.sweep()

    def _tick(self) -> None:
        self._job = None
        pose = sweep_pose(self._swept, self.clock() - self._started)
        if pose is None:
            self.stop()
            return
        self._pose = pose
        self._changed(True)
        self._job = self.after(TICK_MS, self._tick)

    def stop(self) -> bool:
        """End a sweep and return to the pose before it. True when one was running."""
        if not self.sweeping:
            return False
        if self._job is not None:
            self.after_cancel(self._job)
            self._job = None
        self._pose, self._before, self._queue = self._before, None, []
        self._label_sweep()
        self._changed(False)
        return True

    def destroy(self) -> None:
        if self._job is not None:
            self.after_cancel(self._job)
        self._job = self._before = None
        super().destroy()

    def _interrupt(self, event) -> None:
        if self.winfo_exists() and str(event.widget) != str(self.buttons["sweep"]):
            self.stop()

    def _label_sweep(self) -> None:
        text = "Next limit" if self.reduced() else "■ Stop" if self.sweeping else "▶ Sweep"
        self.buttons["sweep"].configure(text=text, state="normal" if self.joints else "disabled")

    # ---- rows ------------------------------------------------------------------------------

    def _build(self) -> None:
        ui = self.ui
        for child in self.grid_frame.winfo_children():
            child.destroy()
        self.rows = {}
        for joint in self.joints:
            row = tk.Frame(self.grid_frame, bg=ui.BG)
            name = ui.label(row, joint.title, size=9, width=11)
            name.pack(side="left")
            box = tk.Entry(row, width=6, justify="right", bg=ui.BG, fg=ui.INK, insertbackground=ui.INK,
                           relief="flat", highlightthickness=1, highlightcolor=ui.ACCENT,
                           highlightbackground=ui.ACTIVE)
            box.pack(side="right", padx=(4, 8))
            slider = tk.Scale(row, from_=min(joint.low, 0), to=max(joint.high, 0), resolution=.001, showvalue=0,
                              orient="horizontal", takefocus=1, bg=ui.MUTED, troughcolor=ui.CARD,
                              activebackground=ui.INK, highlightthickness=1, highlightbackground=ui.BG,
                              highlightcolor=ui.ACCENT, width=12, sliderlength=12)
            slider.pack(side="left", fill="x", expand=True)
            key = joint.key
            slider.configure(command=lambda v, key=key: self._slid(key, float(v)))
            slider.bind("<ButtonRelease-1>", lambda _e: self._changed(False), add="+")
            for sequence, by in (("<Left>", -1), ("<Down>", -1), ("<Right>", 1), ("<Up>", 1),
                                 ("<Shift-Left>", -5), ("<Shift-Down>", -5), ("<Shift-Right>", 5),
                                 ("<Shift-Up>", 5)):
                slider.bind(sequence, lambda _e, key=key, by=by: self._step(key, by))
            slider.bind("<Home>", lambda _e, key=key: self._to_rest(key))
            for sequence in ("<Return>", "<KP_Enter>", "<FocusOut>"):
                box.bind(sequence, lambda _e, key=key: self._typed(key))
            self.rows[key] = (row, name, slider, box)
        self._arrange()

    def _arrange(self) -> None:
        shown = 0
        for joint in self.joints:
            row, name, *_ = self.rows[joint.key]
            picked = joint.key == self.selected
            name.configure(fg=self.ui.INK,
                           font=("Segoe UI", 9, "bold underline" if picked else "normal"))
            if self._only not in (None, joint.key):
                row.grid_forget()
                continue
            row.grid(row=shown // 2, column=shown % 2, sticky="ew", pady=3)
            shown += 1
        lines = min(ROWS_SHOWN, max(1, (shown + 1) // 2))
        self.scroll._canvas.configure(height=lines * ROW_PX)
        if shown > 2 * ROWS_SHOWN:
            self.scroll._vscroll.pack(side="right", fill="y", before=self.scroll._canvas)
        else:
            self.scroll._vscroll.pack_forget()

    def _value(self, key: str) -> float:
        return self._pose.get(key, next(j.rest for j in self.joints if j.key == key))

    def _show(self) -> None:
        for key, (_row, _name, slider, box) in self.rows.items():
            value = self._value(key)
            slider.set(value)
            box.delete(0, "end")
            box.insert(0, f"{round(value, 1):g}°")
        under = below_ground(self.data, self._pose) if self.data else []
        self.ground.configure(text=f"{', '.join(under)} is below the ground here." if under else "")

    def _slid(self, key: str, value: float) -> None:
        # tk calls this for our own ``set`` too, later: only a real move differs from the pose.
        if key in self.rows and abs(value - self._value(key)) > .002:
            self.set(key, value, moving=True)

    def _step(self, key: str, by: float) -> str:
        self.set(key, self._value(key) + by)
        return "break"

    def _to_rest(self, key: str) -> str:
        self.stop()
        self._pose.pop(key, None)
        self._changed(False)
        return "break"

    def _typed(self, key: str) -> None:
        text = self.rows[key][3].get().strip().rstrip("°")
        if text == f"{round(self._value(key), 1):g}":
            return
        try:
            value = float(text)
            if not math.isfinite(value):
                raise ValueError
        except ValueError:
            self._show()
            return
        self.set(key, value)
