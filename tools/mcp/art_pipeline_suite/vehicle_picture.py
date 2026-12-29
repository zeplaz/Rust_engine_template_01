"""The Vehicles page's picture: the posed shape, what can be clicked, drag handles and sprite sheets.

A mixin of ``vehicle_editor.VehiclePage``. It reads the document and draws; the only writes are the
handles' finished drags, through the page's ``apply``.
"""
from __future__ import annotations

import json
import math
import sys
from copy import deepcopy

import numpy as np
from PIL import Image, ImageTk

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp.paths import repo_root

from . import vehicle_handles as vh
from . import vehicle_pose_strip as ps

STATES = {"Empty": "empty", "Loaded": "full", "Night": "night", "Night, loaded": "night_full",
          "Damaged": "damaged", "Burning": "burning", "Wreck": "wreck"}
FACINGS = ("Away", "Away, right", "Right", "Toward, right", "Toward", "Toward, left", "Left", "Away, left")
PIVOTS = {"turret": "pivot_m", "barrel": "elevation_pivot_m"}
SIDE = FACINGS.index("Right")
CARD_ROOM = vh.CARD_PX[1] + 10  # The handles' number card sits above the model.
_ALT = 0x20000 if sys.platform == "win32" else 0x8


def reach(data: dict, state: str, pose: dict, motion=()) -> np.ndarray:
    """Screen metres the vehicle covers at all eight angles, so turning never changes its size.

    A turret and gun count at their reach too. Moving parts count at rest and as posed: fitting every
    limit would shrink the vehicle to a third of the picture. A sweep passes its ``motion``, which counts too.
    """
    poses = [{}] + ([pose] if pose else []) + list(motion)
    if not data.get("implements"):
        for joint in ps.joints(data):
            for angle in ((-180, -90, 90) if joint.key == "turret" else (joint.high,)):
                poses.append({joint.key: angle})
    points = np.concatenate([q[0] for pose in poses for q in ps.posed_mesh(data, state, pose)]).astype(float)
    turn = math.pi / 2 - 2 * math.pi * np.arange(8)[:, None] / 8
    x = points[:, 0] * np.cos(turn) + points[:, 2] * np.sin(turn)
    away = points[:, 0] * np.sin(turn) - points[:, 2] * np.cos(turn)
    y = -(points[:, 1] * .866 + away * .5)
    return np.array([x.min(), y.min(), x.max(), y.max()])


class Picture:
    def init_picture(self):
        self.main_photos, self.angle_photos, self.part_at, self.part_names = [], [], None, []
        self.preview, self.frame, self._reach, self.posing = None, None, (None, None), False
        self.drawn_size, self._draw_job, self._strip_job, self._shown = None, None, None, None

    @property
    def photos(self) -> list:
        return self.main_photos + self.angle_photos

    # ---- what is drawn -------------------------------------------------------------------

    def pose_values(self) -> dict:
        return self.poser.pose() if self.poser else {}

    def posed(self, data=None):
        """The preview's quads at rest and as posed. The pose never reaches the document."""
        data, state = data or self.doc.value, STATES[self.state.get()]
        return vd.mesh(data, state), ps.posed_mesh(data, state, self.pose_values())

    def shown_quads(self, data) -> list[tuple]:
        """Posed quads without the hidden rows, each named by its tree row."""
        state = STATES[self.state.get()]
        moving = {row.ref.name: row.key for row in self.tree_rows.values() if row.ref.kind == "moving"}
        counts, out = {}, []
        boxes = {name: [i for i, n in enumerate(faces) for _ in range(n)]
                 for name, faces in vd.implement_faces(data, state).items()}
        for corners, normal, colour, part in ps.posed_mesh(data, state, self.pose_values()):
            if part.startswith(vd.IMPLEMENT):
                name = part[len(vd.IMPLEMENT):]
                at = counts[name] = counts.get(name, -1) + 1
                key = f"{moving.get(name)}/box{boxes[name][at]}"  # each box's faces come in order
            elif part in ("cargo", "lights"):
                key = None
                host = "part:bed_or_hull" if part == "cargo" and data.get("bed_or_hull") else "part:chassis"
                if not self.layers.hidden(host):
                    out.append((corners, normal, colour, part))
            else:
                key = f"part:{part}"
            if key and not self.layers.hidden(key):
                out.append((corners, normal, colour, key))
        return out

    def selected_keys(self) -> set:
        sel = self.view_state.sel
        return {key for key in self.tree_rows if key == sel or key.startswith(f"{sel}/box")}

    # ---- drawing -------------------------------------------------------------------------

    def request_draw(self, _event=None):
        if self._draw_job is None:
            self._draw_job = self.after_idle(self.draw)

    def canvas_resized(self, event):
        if (event.width, event.height) != self.drawn_size:
            self.request_draw()

    def cancel_jobs(self):
        for name in ("_draw_job", "_strip_job", "_check_job"):
            if job := getattr(self, name, None):
                self.after_cancel(job)
            setattr(self, name, None)

    def draw(self, strip=True):
        """The main picture; with ``strip`` the eight angles too, else they follow shortly."""
        if self._draw_job:
            self.after_cancel(self._draw_job)
            self._draw_job = None
        if self._strip_job:
            self.after_cancel(self._strip_job)
            self._strip_job = None
        self.canvas.delete("all")
        self._shown = None
        wide, tall = self.canvas.winfo_width(), self.canvas.winfo_height()
        if wide <= 1:
            if self.winfo_toplevel().winfo_ismapped():  # Not laid out yet; <Configure> draws it.
                return
            wide, tall = self.canvas.winfo_reqwidth(), self.canvas.winfo_reqheight()
        self.drawn_size = (wide, tall)
        self.main_photos = []
        if strip:
            self.angles.delete("all")
            self.angle_photos = []
        if self.view.get() == "Sprite sheets":
            self.draw_sheet()
        else:
            self.draw_shape(strip)
        if strip:
            self.mark_facing()
        elif self.view.get() == "3D shape" and self.angles.winfo_ismapped() and self._shown:
            self._strip_job = self.after(150, self.draw_strip)

    def draw_strip(self):
        """Only the eight angles, from the shape the main picture already shows."""
        self._strip_job = None
        if not self._shown:
            return
        self.angles.delete("all")
        self.angle_photos = []
        self.draw_angles(*self._shown)
        self.mark_facing()

    def mark_facing(self):
        self.angles.delete("facing")
        cell = max(1, self.angles.winfo_width()) / 8
        self.angles.create_rectangle(self.facing * cell + 2, 2, (self.facing + 1) * cell - 2,
                                     self.angles.winfo_height() - 3, outline=self.ui.INK, width=2, tags="facing")

    def _image(self, canvas, pixels, x, y):
        photos = self.main_photos if canvas is self.canvas else self.angle_photos
        photos.append(ImageTk.PhotoImage(Image.fromarray(pixels), master=self))
        canvas.create_image(x, y, image=photos[-1], anchor="nw")

    def fit(self, data, wide, tall):
        """Scale and origin of the main picture. Held still while a handle is dragged."""
        state = STATES[self.state.get()]
        motion = self.poser.motion() if self.poser else []
        if motion or not ((self.handles.busy or self.posing) and self.frame):
            pose = {} if motion else self.pose_values()  # A sweep's changing pose must not move the picture.
            key = (json.dumps(data), state, json.dumps(pose), json.dumps(motion))
            if self._reach[0] != key:
                self._reach = (key, reach(data, state, pose, motion))
            x0, y0, x1, y1 = self._reach[1]
            room = max(8, tall - CARD_ROOM)
            scale = .9 * min(wide / max(x1 - x0, .1), room / max(y1 - y0, .1))
            self.frame = (scale, (wide / 2 - (x0 + x1) / 2 * scale, CARD_ROOM + room / 2 - (y0 + y1) / 2 * scale))
        return self.frame

    def draw_shape(self, strip):
        if self.doc is None:
            self.handles.show(None)
            return
        data = self.preview or self.doc.value
        try:
            quads = self.shown_quads(data)
            wide, tall = self.drawn_size
            scale, origin = self.fit(data, wide, tall)
        except (KeyError, TypeError, ValueError, IndexError) as err:
            self.note.configure(text=f"No picture: {err}")
            return
        faces = vd.project(quads, self.facing)
        pixels, self.part_at = vd.render(faces, (wide, tall), origin, scale)
        self.part_names = [*vd.PARTS, "cargo", "lights"]
        self.part_names += dict.fromkeys(f[2] for f in faces if f[2] not in self.part_names)
        self.outline(pixels)
        self._image(self.canvas, pixels, 0, 0)
        self.canvas.create_line(16, tall - 14, 16 + scale, tall - 14, fill=self.ui.INK, width=2)
        self.canvas.create_text(16, tall - 18, text="1 m", anchor="sw", fill=self.ui.INK, font=("Segoe UI", 9))
        self.draw_pivot(scale, origin)
        self.handles.show(self.handle_target(), self.facing, scale, origin)
        self._shown = (data, quads)
        if strip:
            self.draw_angles(data, quads)
        hit = " The gun is inside the hull in this pose." if data.get("barrel") and vd.gun_in_hull(
            ps.posed_mesh(data, "empty", self.pose_values())) else ""
        hint = self.handles.hint or "Click a part to edit it, or an angle below to turn."
        self.note.configure(text=f"{FACINGS[self.facing]}. {hint}{hit}")

    def draw_angles(self, data, quads):
        if not quads:
            return
        x0, y0, x1, y1 = self._reach[1]
        cell, tall = self.angles.winfo_width() / 8, self.angles.winfo_height()
        size = max(8, int(cell)), max(8, int(tall))
        scale = .92 * min(size[0] / max(x1 - x0, .1), size[1] / max(y1 - y0, .1))
        origin = size[0] / 2 - (x0 + x1) / 2 * scale, size[1] / 2 - (y0 + y1) / 2 * scale
        for f in range(8):
            self._image(self.angles, vd.render(vd.project(quads, f), size, origin, scale)[0], f * cell, 0)

    def outline(self, pixels):
        """An accent line round the selection, all boxes of a moving part together."""
        wanted = [i for i, name in enumerate(self.part_names) if name in self.selected_keys()]
        mask = np.isin(self.part_at, wanted)
        if not mask.any():
            return
        edge = np.zeros_like(mask)
        for axis in (0, 1):
            step = np.diff(mask.astype(np.int8), axis=axis) != 0
            edge[(slice(1, None), slice(None)) if axis == 0 else (slice(None), slice(1, None))] |= step
            edge[(slice(None, -1), slice(None)) if axis == 0 else (slice(None), slice(None, -1))] |= step
        pixels[edge & mask] = (237, 243, 252, 255)

    def draw_pivot(self, scale, origin):
        """A cross where the picked turret or gun turns."""
        ref, data = self.ref(), self.preview or self.doc.value
        if not ref or ref.kind != "part" or ref.name not in PIVOTS or self.layers.hidden(self.view_state.sel):
            return
        angles, yaw, pitch = ps.pose_args(self.pose_values())
        at = vh.posed(data[ref.name][PIVOTS[ref.name]], vh.carriers(data, ref.name, angles, yaw, pitch, own=False))
        x, y = vh.to_screen(at, self.facing, scale, origin)
        for line in ((x - 8, y, x + 8, y), (x, y - 8, x, y + 8)):
            self.canvas.create_line(*map(float, line), fill=self.ui.WARN, width=2, tags="pivot")

    # ---- handles -------------------------------------------------------------------------

    def handle_target(self):
        ref, sel = self.ref(), self.view_state.sel
        if not ref or (self.poser and self.poser.sweeping):
            return None
        if ref.kind != "point" and (self.layers.hidden(sel) or self.layers.locked(sel)):
            return None
        part = {"part": ref.name, "moving": vd.IMPLEMENT + ref.name, "box": vd.IMPLEMENT + ref.name,
                "point": f"socket:{ref.name}"}.get(ref.kind)
        if part is None:
            return None
        angles, yaw, pitch = ps.pose_args(self.pose_values())
        return vh.target(self.doc.value, part, ref.index, angles, yaw, pitch)

    def drag_preview(self, change):
        self.preview = deepcopy(self.doc.value)
        vh.apply(self.preview, change)
        self.draw(strip=False)
        if self._strip_job:  # The angles wait for the release.
            self.after_cancel(self._strip_job)
            self._strip_job = None

    def drag_commit(self, change):
        self.preview = None
        self.apply(lambda: self.doc.change(lambda data: vh.apply(data, change)))

    def drag_cancel(self):
        self.preview = None
        self.draw()

    # ---- pose ----------------------------------------------------------------------------

    def load_pose(self):
        """The strip follows the vehicle. It is built for the first vehicle that has a joint."""
        data = self.doc.value if self.doc else None
        if self.poser is None:
            if not (data and ps.joints(data)):
                return
            self.poser = ps.PoseStrip(self.center, self.posed_to,
                                      reduced=lambda: ps.reduced_motion(self.lab))
            self.poser.lower(self.angles)  # keyboard order: picture, pose, angles
        self.poser.load(data)
        ref = self.ref()
        joint = None
        if ref and ref.kind in ("moving", "box"):
            joint = vd.IMPLEMENT + ref.name
        elif ref and ref.kind == "part" and ref.name in PIVOTS:
            joint = ref.name
        self.poser.select(joint)
        self.poser.only(joint if self.size_class == "narrow" else None)
        if self.poser.joints and self.view.get() == "3D shape":
            self.poser.pack(side="bottom", fill="x", after=self.angles_row)
        else:
            self.poser.pack_forget()

    def posed_to(self, _pose, moving):
        if self.winfo_exists() and self.doc is not None:
            self.posing = moving  # A held slider or a sweep keeps the picture's size.
            self.draw(strip=not moving)
            if moving and self._strip_job:
                self.after_cancel(self._strip_job)
                self._strip_job = None

    # ---- clicks and turning --------------------------------------------------------------

    def key_at(self, x, y) -> str | None:
        inside = self.part_at is not None and 0 <= y < self.part_at.shape[0] and 0 <= x < self.part_at.shape[1]
        index = self.part_at[y, x] if inside else -1
        if not 0 <= index < len(self.part_names):
            return None
        name = self.part_names[index]
        return f"part:{name}" if name in vd.PARTS else name

    def pick_part(self, event):
        """A press on the picture: a handle of the selection first, else what is under the pointer."""
        if self.view.get() != "3D shape" or self.doc is None:
            return
        self.canvas.focus_set()
        on_selection = self.key_at(event.x, event.y) in self.selected_keys()
        alt = bool(getattr(event, "state", 0) & _ALT) if isinstance(getattr(event, "state", 0), int) else False
        if not self.handles.press(event.x, event.y, body=on_selection, alt=alt):
            self.click_at(event.x, event.y)

    def click_at(self, x, y):
        """First click on a moving part selects the part, a second one the box. Empty ground keeps."""
        key = self.key_at(x, y)
        if key not in self.tree_rows:
            return
        row, sel = self.tree_rows[key], self.view_state.sel
        if row.ref.kind == "box" and not (sel == row.parent or sel.startswith(f"{row.parent}/box")):
            key = row.parent
        if key != sel:
            self.select(key)

    def step_part(self, by):
        keys = [r.key for r in self.tree_rows.values() if r.toggles and not self.layers.hidden(r.key)]
        if keys:
            at = keys.index(self.view_state.sel) + by if self.view_state.sel in keys else 0
            self.select(keys[at % len(keys)])
        return "break"

    def turn(self, by):
        self.face((self.facing + by) % 8)
        return "break"

    def face(self, facing):
        self.facing = facing
        self.draw()

    def pick_facing(self, event):
        self.angles.focus_set()
        self.face(min(7, max(0, event.x * 8 // max(1, self.angles.winfo_width()))))

    # ---- sprite sheets -------------------------------------------------------------------

    def draw_sheet(self):
        self.handles.show(None)
        index = self.sheet_box.current()
        if not self.rows or index < 0:
            self.note.configure(text=self.sheet_error or "This vehicle has no sprite sheets.")
            return
        row = self.rows[index]
        try:
            with Image.open(repo_root() / row["path"]) as picture:
                sheet = picture.convert("RGBA")
        except OSError as err:
            self.note.configure(text=f"The sheet cannot be opened: {err}")
            return
        cols, lines = row["grid"]["columns"], row["grid"]["rows"]
        w, h = sheet.width // cols, sheet.height // lines
        cells = [sheet.crop((f % cols * w, f // cols * h, (f % cols + 1) * w, (f // cols + 1) * h)) for f in range(8)]
        boxes = [c.getbbox() for c in cells if c.getbbox()]
        if boxes:  # The same crop for every angle, so sizes stay comparable.
            frame = (min(b[0] for b in boxes), min(b[1] for b in boxes), max(b[2] for b in boxes),
                     max(b[3] for b in boxes))
            cells = [c.crop(frame) for c in cells]

        def place(canvas, image, x, wide, tall):
            image = image.copy()
            image.thumbnail((max(8, int(wide) - 8), max(8, int(tall) - 8)))
            photos = self.main_photos if canvas is self.canvas else self.angle_photos
            photos.append(ImageTk.PhotoImage(image, master=self))
            canvas.create_image(x, tall / 2, image=photos[-1])

        wide, tall = self.drawn_size
        place(self.canvas, cells[self.facing], wide / 2, wide, tall)
        self.angles.delete("all")
        self.angle_photos = []
        cell = self.angles.winfo_width() / 8
        for f, image in enumerate(cells):
            place(self.angles, image, (f + .5) * cell, cell, self.angles.winfo_height())
        self.mark_facing()
        self.note.configure(text=f"{FACINGS[self.facing]}. {row['note']}")
