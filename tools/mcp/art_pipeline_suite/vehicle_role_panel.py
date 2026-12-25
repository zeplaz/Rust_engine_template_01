"""Frame for the Vehicles page: which jobs the open vehicle can do, who holds them and how the two compare.

View layer over ``vehicle_roles.RoleDocument``. The page places it, calls ``show`` for the open vehicle and
hears back through ``on_changed`` and ``on_publish``.
"""
from __future__ import annotations

import tkinter as tk
from types import SimpleNamespace
from tkinter import messagebox

import numpy as np

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_roles as vr

from . import design_lab as ui
from . import vehicle_editor as ve

# A truck yard's parking bay: YARD_BAY_L and YARD_BAY_W in src/construction/site_staging.rs, in tiles of
# 16 m (TILE_METRES_GAMEPLAY).
BAY_LENGTH_M, BAY_WIDTH_M = 0.6875 * 16, 0.375 * 16
RAIL_KINDS = {"train_engine", "train_wagon"}  # They never park in a yard.


def panel_palette(mode=None):
    """Match the active Studio tools, including keyboard focus and selected text."""
    from . import aps_theme, studio_shell
    mode = mode or aps_theme.theme_mode()
    if mode == "dark":
        return ui
    tool = studio_shell.tool_colours(mode)
    return SimpleNamespace(BG=tool["panel"], CARD=tool["bg"], INK=tool["text"],
                           MUTED="#455669", ACCENT="#005c59", EDGE=tool["edge"],
                           WARN=tool["warn"], DISABLED_INK="#596776")


def sprite_factor(data):
    """Atlas padding and size limits from vehicle_atlas.rs::sprite_size_for_family."""
    p = data["proportions"]
    padded = max(p["length_m"], p["width_m"]) * 1.2
    return min(16.0, max(5.0, padded)) / padded if padded > 0 else 1.0


def outline(data: dict) -> list[np.ndarray]:
    """The faces of the empty vehicle, in metres."""
    return [quad[0] for quad in vd.mesh(data, "empty")]


def size(faces) -> tuple[float, float, float]:
    """Length, width and height of the shape."""
    points = np.concatenate(faces)
    long, tall, wide = points.max(0) - points.min(0)
    return float(long), float(wide), float(tall)


def too_big(data: dict) -> str:
    """A warning when the vehicle overhangs a parking bay. It never blocks a role."""
    if data.get("kind") in RAIL_KINDS:
        return ""
    long, wide, _ = size(outline(data))
    if long <= BAY_LENGTH_M + .01 and wide <= BAY_WIDTH_M + .01:
        return ""
    return (f"Larger than a parking bay: {long:.1f} × {wide:.1f} m against {BAY_LENGTH_M:g} × {BAY_WIDTH_M:g} m. "
            "It will overhang and can block a yard.")


class RolePanel(tk.Frame):
    """``on_publish`` replaces the Publish button's action, so the page can publish the vehicle first and
    then call ``publish``."""

    def __init__(self, parent, doc: vr.RoleDocument, *, on_changed=None, on_publish=None, on_picked=None,
                 publish_button=True):
        self.colours = c = panel_palette()
        super().__init__(parent, bg=c.BG)
        self.doc, self.on_changed, self.on_publish, self.on_picked = doc, on_changed, on_publish, on_picked
        self.family, self.data, self.fitting = "", None, []
        self.used = ui.label(self, "", color=c.INK, size=12, bold=True)
        self.used.pack(fill="x")
        ui.label(self, "Roles that fit", color=c.ACCENT, bold=True).pack(fill="x", pady=(6, 2))
        self.listing = tk.Listbox(self, bg=c.CARD, fg=c.INK, selectbackground=c.ACCENT, selectforeground=c.BG,
                                  exportselection=False, highlightthickness=2, highlightbackground=c.CARD,
                                  highlightcolor=c.ACCENT, borderwidth=0, height=4, font=("Segoe UI", 10),
                                  activestyle="none")
        self.listing.pack(fill="x")
        self.listing.bind("<<ListboxSelect>>", lambda _e: self.picked())
        self.listing.bind("<Return>", lambda _e: self.give())

        row = tk.Frame(self, bg=c.BG)
        row.pack(fill="x", pady=6)
        self.buttons = {}
        for key, title, action in (("give", "Give this role", self.give), ("undo", "Undo", lambda: self.travel(False)),
                                   ("redo", "Redo", lambda: self.travel(True)),
                                   ("draft", "Save draft", self.save_draft),
                                   ("publish", "Publish roles…", self.press_publish)):
            made = ui.button(row, title, action, primary=key == "give", pady=3)
            primary = key == "give"
            made.configure(bg=c.ACCENT if primary else c.CARD, fg=c.BG if primary else c.INK,
                           activebackground=c.INK, activeforeground=c.BG, disabledforeground=c.DISABLED_INK,
                           highlightbackground=getattr(c, "EDGE", ui.CONTROL_EDGE), highlightcolor=c.ACCENT)
            made.bind("<Return>", lambda e: e.widget.invoke())
            if key != "publish" or publish_button:  # A page with one Publish of its own hides this one.
                made.pack(side="left", padx=(0, 4))
            self.buttons[key] = made
        for widget in (self.listing, *self.buttons.values()):
            widget.bind("<Control-z>", lambda _e: self.travel(False))
            widget.bind("<Control-y>", lambda _e: self.travel(True))

        self.message = self._text(c.WARN)
        self.warning = self._text(c.WARN)
        self.game_size = tk.BooleanVar(self, value=False)
        tk.Checkbutton(self, text="Preview game sprite scale (bay warning uses actual size)",
                       variable=self.game_size, command=self.draw, anchor="w", bg=c.BG, fg=c.INK,
                       selectcolor=c.CARD, activebackground=c.CARD, activeforeground=c.INK,
                       highlightcolor=c.ACCENT, highlightbackground=c.BG, takefocus=True).pack(fill="x")
        self.canvas = tk.Canvas(self, bg=c.CARD, height=230, width=520, highlightthickness=0)
        self.canvas.pack(fill="x", pady=(4, 0))
        self.canvas.bind("<Configure>", lambda _e: self.draw())
        self.others = self._text(c.MUTED)

    def _text(self, colour):
        made = ui.label(self, "", color=colour, size=9, justify="left", wraplength=520)
        made.pack(fill="x", pady=(4, 0))
        return made

    # ---- state ---------------------------------------------------------------------------

    def show(self, family: str, data: dict):
        """Point the panel at the open vehicle, edited or not."""
        if family != self.family:
            self.message.configure(text="")
        self.family, self.data = family, data
        self.refresh()

    @property
    def role(self) -> str | None:
        picked = self.listing.curselection()
        return self.fitting[picked[0]] if picked else None

    def refresh(self):
        if self.data is None:
            return
        keep = self.role
        roles, kind = self.doc.roles, self.data.get("kind")
        self.fitting = [r for r in roles if not vr.refusal(roles[r], kind)]
        self.listing.delete(0, "end")
        for role in self.fitting:
            holder = self.doc.family(role)
            now = "this vehicle" if holder == self.family else ve.names(holder)
            if holder != self.family and not (vd.grammar_dir() / f"{holder}.ron").is_file():
                now += " (not published yet)"
            elif holder != self.family and vr.kind_of(holder) not in roles[role].kinds:
                now += " (cannot be used; the game draws its built-in one)"
            mark = "   · not published" if role in self.doc.value else ""
            self.listing.insert("end", f" {vr.role_label(role)}  —  {now}{mark}")
        if self.fitting:
            at = self.fitting.index(keep) if keep in self.fitting else 0
            self.listing.selection_set(at)
            self.listing.activate(at)
            self.listing.see(at)
        held = [vr.role_label(r) for r in self.doc.held_by(self.family)]
        self.used.configure(text=f"Used as: {', '.join(held)}" if held else "Not used in the game")
        out = [f"{vr.role_label(r)} ({vr.needs(roles[r])})" for r in roles if r not in self.fitting]
        self.others.configure(text=f"Does not fit, because this is {vr.a_kind(kind)}:\n{' · '.join(out)}" if out else "")
        self.warning.configure(text=too_big(self.data))
        self.picked()

    def picked(self):
        """Buttons and picture for the selected role."""
        role, doc = self.role, self.doc
        states = dict(give=role and doc.family(role) != self.family, undo=doc.can_undo, redo=doc.can_redo,
                      draft=doc.dirty, publish=doc.value)
        for key, ok in states.items():
            self.buttons[key].configure(state="normal" if ok else "disabled")
        self.buttons["give"].configure(bg=self.colours.ACCENT if states["give"] else self.colours.CARD)
        self.draw()
        if self.on_picked:
            self.on_picked()

    def draw(self):
        """This vehicle and the role's holder, from the side and from above, at one scale."""
        c = self.colours
        canvas = self.canvas
        canvas.delete("all")
        if self.data is None:
            return
        shown = [(f"This vehicle: {ve.names(self.family)}", self.data, "mine")]
        holder = self.doc.family(self.role) if self.role else self.family
        if holder != self.family:
            try:
                other = vd.parse((vd.grammar_dir() / f"{holder}.ron").read_text(encoding="utf-8"))
                shown.append((f"Now: {ve.names(holder)}", other, "other"))
            except (OSError, ValueError):
                canvas.create_text(8, 214, anchor="nw", text=f"{ve.names(holder)} has no file to draw.",
                                   fill=c.WARN, font=("Segoe UI", 9))
        try:
            shapes = []
            for title, data, tag in shown:
                faces = outline(data)
                if self.game_size.get():
                    factor = sprite_factor(data)
                    faces = [face * factor for face in faces]
                shapes.append((title, faces, tag))
        except (KeyError, TypeError, ValueError, IndexError) as err:
            canvas.create_text(8, 8, anchor="nw", text=f"No picture: {err}", fill=c.WARN)
            return
        wide = canvas.winfo_width() if canvas.winfo_width() > 1 else int(canvas.cget("width"))
        column = max(30, wide / len(shapes))
        sizes = [size(faces) for _, faces, _ in shapes]
        long = max(BAY_LENGTH_M, *(s[0] for s in sizes))
        across = max(BAY_WIDTH_M, *(s[1] for s in sizes))
        tall = max(s[2] for s in sizes)
        scale = min((column - 24) / long, 150 / (tall + across))
        probe = canvas.create_text(0, 0, anchor="nw", text="Ag", font=("Segoe UI", 9))
        _, top, _, bottom = canvas.bbox(probe)
        canvas.delete(probe)
        extra = max(0, 2 * (bottom - top) - 34)  # two caption lines of larger text push the drawing down
        canvas.configure(height=230 + extra)
        floor = 40 + extra + tall * scale
        middle = floor + 8 + across * scale / 2
        for i, ((title, faces, tag), (length, width, height)) in enumerate(zip(shapes, sizes)):
            centre = column * (i + .5)
            points = np.concatenate(faces)
            x0 = float(points[:, 0].max() + points[:, 0].min()) / 2
            y0 = float(points[:, 1].min())
            z0 = float(points[:, 2].max() + points[:, 2].min()) / 2
            head = canvas.create_text(centre, 4, anchor="n", text=title, fill=c.INK, font=("Segoe UI", 9, "bold"))
            canvas.create_text(centre, max(20, canvas.bbox(head)[3]), anchor="n", fill=c.MUTED, font=("Segoe UI", 9),
                               text=f"{length:.1f} long · {width:.1f} wide · {height:.1f} m high")
            ink = c.ACCENT if tag == "mine" else c.INK
            for face in faces:
                for up, ys in (("side", floor - (face[:, 1] - y0) * scale), ("top", middle + (face[:, 2] - z0) * scale)):
                    xy = np.stack([centre + (face[:, 0] - x0) * scale, ys], 1)
                    canvas.create_polygon(*map(float, xy.ravel()), outline=ink, fill=c.CARD, tags=(tag, up))
            canvas.create_line(centre - column / 2 + 12, floor, centre + column / 2 - 12, floor, fill=c.MUTED)
            canvas.create_rectangle(centre - BAY_LENGTH_M * scale / 2, middle - BAY_WIDTH_M * scale / 2,
                                    centre + BAY_LENGTH_M * scale / 2, middle + BAY_WIDTH_M * scale / 2,
                                    outline=c.WARN, dash=(4, 3), tags="bay")
        canvas.create_line(12, 222 + extra, 12 + 5 * scale, 222 + extra, fill=c.INK, width=2)
        canvas.create_text(18 + 5 * scale, 222 + extra, anchor="w", fill=c.MUTED, font=("Segoe UI", 9),
                           text="5 m · dashed: parking bay")

    # ---- actions -------------------------------------------------------------------------

    def _done(self, note=""):
        self.message.configure(text=note)
        self.refresh()
        # A button that just went grey would leave the keyboard nowhere.
        focus = self.focus_get()
        if focus in self.buttons.values() and str(focus.cget("state")) == "disabled":
            self.listing.focus_set()
        if self.on_changed:
            self.on_changed()

    def _apply(self, action, note=""):
        try:
            action()
        except (OSError, ValueError) as err:
            self.message.configure(text=str(err))
            return False
        self._done(note)
        return True

    def give(self):
        if self.role:
            self._apply(lambda: self.doc.give(self.role, self.family, self.data.get("kind")))
        return "break"

    def travel(self, redo):
        if self.doc.redo() if redo else self.doc.undo():
            self._done()
        return "break"

    def save_draft(self):
        self._apply(self.doc.save_draft, "Draft saved.")

    def press_publish(self):
        (self.on_publish or self.publish)()

    def publish(self) -> bool:
        """Ask, then write the role file. True when nothing is left to publish."""
        changes = self.doc.changes()
        if not changes:
            return True
        newer = self.doc.changed_elsewhere
        text = "\n".join(f"{vr.role_label(r)}: {ve.names(old)} → {ve.names(new)}" for r, old, new in changes)
        if newer:
            text += "\n\nThe role file changed after you started. Your roles replace what it says for them."
        if not messagebox.askokcancel("Publish vehicle roles", text + "\n\nThe game shows it after a restart.",
                                      default="cancel" if newer else "ok", parent=self):
            return False
        return self._apply(lambda: self.doc.publish(replace_newer=newer), "Published. Restart the game to see it.")
