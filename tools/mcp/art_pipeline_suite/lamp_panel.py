"""The Street lamps page: pick a lamp from pictures, see it on its road or wall, and change it.

The four plain road lamps come from the styles file (``street_lamp_document``), every other kind from
``lamp_kinds.ron`` (``lamp_kinds_model``). Both are drawn by the same picture and share one set of buttons.
"""

import math
import tkinter as tk
from dataclasses import replace
from tkinter import colorchooser, messagebox, simpledialog, ttk
from tkinter import font as tkfont
from types import SimpleNamespace

from PIL import Image, ImageTk

from rust_engine_mcp import street_lamp_document as sd
from rust_engine_mcp.street_lamp_preview import STATE_WORDS, STATES, TIER_WORDS, TIERS

from . import lamp_kinds_model as lk
from .scrollable import ScrollableFrame
from .studio_fields import FieldPage, _text

SECTION = "Street lamps"
GROUPS = ("Plain road lamps", "Road lamps", "Wall lamps")
SHOWS = (("now", "As it is now"), ("before", "As in the game"), ("both", "Before and after"))
SUPPLY = {**STATE_WORDS, "short": "Power short", "dark": "Power cut off"}
SIZE_WORDS = dict(Marker="Marker, glows only", Small="Small", Normal="Normal", Large="Large", Flood="Flood")
TECHNOLOGY_WORDS = dict(Led="LED, at once", Discharge="Gas, warms up")
WHITES = (("#ffbe6e", "Very warm white"), ("#ffd08c", "Warm white"), ("#ffe2b8", "Soft white"),
          ("#fff0d6", "Neutral white"), ("#dfeaff", "Cool white"), ("#ff9a3c", "Amber"))
TILE, COLUMNS, LEFT, RIGHT = 74, 3, 272, 356
STILL_MS = 160  # After this long without a change the quick picture is drawn again in full.


class Number:
    """What a number row needs to know: caption, range and step of the slider, and how it is written."""

    def __init__(self, title, low, high, step, digits=2):
        self.title, self.low, self.high, self.step, self.digits = title, low, high, step, digits


class _Panel(FieldPage):
    """The settings of the picked lamp. A subclass fills ``fields`` from its own document."""

    def __init__(self, page, doc, key):
        from . import design_lab

        super().__init__(page.right, bg=design_lab.CARD)
        self.page, self.lab, self.doc, self.key, self.ui, self.pending = page, page.lab, doc, key, design_lab, {}
        self.picture, self.status, self.publish_button = page.picture, page.status, page.buttons["Publish"]
        scroll = self.scroll = ScrollableFrame(self)
        scroll.pack(fill="both", expand=True)
        scroll._canvas.configure(bg=self.ui.CARD)
        self.fields = tk.Frame(scroll.interior, bg=self.ui.CARD, padx=10, pady=6)
        self.fields.pack(fill="both", expand=True)

    # ---- what a subclass answers ---------------------------------------------------------

    def row(self) -> dict:
        """The lamp as a row of the kinds table, for the picture."""

    def before(self) -> dict:
        """The same lamp as the game has it."""

    def fill(self):
        """Put the settings into ``fields``."""

    # ---- rows ----------------------------------------------------------------------------

    def _number(self, spec: Number, value, apply, *, merge=None):
        """Caption, slider and box in one line. ``apply(value, merge)`` makes the change."""
        def make():
            ui = self.ui
            line = tk.Frame(self.fields, bg=ui.CARD)
            line.pack(fill="x", pady=2)
            ui.label(line, spec.title, size=9, width=18).pack(side="left")
            var = tk.StringVar(self)
            entry = ttk.Entry(line, textvariable=var, width=7, justify="right")
            entry.pack(side="right")
            slider = tk.Scale(line, from_=spec.low, to=spec.high, resolution=spec.step, showvalue=0, orient="horizontal",
                              takefocus=1, bg=ui.MUTED, troughcolor=ui.BG, activebackground=ui.INK, bd=0,
                              highlightthickness=1, highlightbackground=ui.CARD, highlightcolor=ui.ACCENT,
                              width=12, sliderlength=12)
            slider.pack(side="left", fill="x", expand=True, padx=(2, 8))
            error = ui.label(self.fields, "", color=ui.WARN, size=9)
            now = {"shown": "", "apply": None, "value": 0.0, "held": False}

            def commit(_event=None):
                raw = var.get().strip()
                if raw == now["shown"]:
                    self.pending.pop(entry, None)
                    error.pack_forget()
                    return True
                try:
                    typed = float(raw.rstrip("%°"))
                    if not math.isfinite(typed):
                        raise ValueError
                except ValueError:
                    error.configure(text=f"{spec.title} needs a number.")
                    error.pack(fill="x", after=line)
                    self.pending[entry] = commit
                    return False
                self.pending.pop(entry, None)
                self.apply(lambda: now["apply"](typed, None))
                return True

            def typing(*_):
                if var.get().strip() != now["shown"]:
                    self.pending[entry] = commit

            def slide(text):
                # tk also calls this for our own ``set``: only a real move differs from the value.
                there = min(max(now["value"], spec.low), spec.high)
                if abs(float(text) - there) <= spec.step * .51:
                    return
                self.apply(lambda: now["apply"](float(text), merge or spec.title), moving=now["held"])
                if not now["held"]:
                    self.doc.seal()

            def hold(_event):
                now["held"] = True

            def release(_event):
                now["held"] = False
                self.doc.seal()
                self.after_idle(self.settled)

            def fill(value, apply):
                now.update(shown=_text(round(float(value), spec.digits)), apply=apply, value=float(value))
                var.set(now["shown"])
                slider.set(value)
                error.pack_forget()

            var.trace_add("write", typing)
            entry.bind("<Return>", commit)
            entry.bind("<FocusOut>", commit)
            entry.bind("<Escape>", lambda _e: var.set(now["shown"]))
            slider.configure(command=slide)
            slider.bind("<ButtonPress-1>", hold, add="+")
            slider.bind("<ButtonRelease-1>", release, add="+")
            return (line, error), entry, fill

        return self._slot(self.fields, ("number", spec.title, spec.low, spec.high, spec.step), make, value, apply)

    def _colours(self, value, apply):
        """The colour as text, and ready colours beside a picker."""
        self._entry(self.fields, "Light colour", value, apply, kind=str)

        def make():
            line = tk.Frame(self.fields, bg=self.ui.CARD)
            line.pack(fill="x", pady=(0, 2))
            pick = self.ui.button(line, "Pick a colour", None, pady=1, padx=6, selected=True)
            pick.configure(font=("Segoe UI", 9))
            pick.pack(side="right")
            now = {}
            for colour, words in WHITES:
                swatch = tk.Button(line, bg=colour, activebackground=colour, relief="flat", bd=0, width=2, cursor="hand2",
                                   highlightthickness=2, highlightbackground=self.ui.CARD, highlightcolor=self.ui.ACCENT,
                                   command=lambda c=colour: self.apply(lambda: now["apply"](c)))
                swatch.pack(side="left", padx=(0, 3))
                swatch.bind("<Return>", lambda e: e.widget.invoke())
                swatch.bind("<Enter>", lambda _e, w=words: self.page.hint(w), add="+")
                swatch.bind("<Leave>", lambda _e: self.page.hint(), add="+")

            def choose():
                good = now["value"] if not sd.reason("colour", now["value"]) else None
                picked = colorchooser.askcolor(good, parent=self.lab)[1]
                if picked:
                    self.apply(lambda: now["apply"](picked.lower()))

            pick.configure(command=choose)
            return (line,), pick, lambda value, apply: now.update(value=value, apply=apply)

        self._slot(self.fields, ("colours",), make, value, apply)

    def note(self, text):
        self._note(self.fields, text, color=self.ui.MUTED, size=9, justify="left", wraplength=RIGHT - 44)

    # ---- edits ---------------------------------------------------------------------------

    def apply(self, action, moving=False):
        try:
            action()
        except ValueError as err:
            self.refresh(str(err), warn=True, moving=moving)
        else:
            self.refresh(moving=moving)

    def settled(self):
        """After a drag: the marks and lists that were left alone while it ran."""
        if self.winfo_exists():
            self.refresh()

    def refresh(self, message="", *, warn=False, moving=False):
        with self.reusing(self.fields):
            self.fill()
        self.page.show_state(self, message, warn, moving)

    def travel(self, redo):
        if self.flush():
            (self.doc.redo if redo else self.doc.undo)()
            self.page.travelled()

    def save_draft(self):
        if not self.flush():
            return
        try:
            self.doc.save_draft()
        except OSError as err:
            self.refresh(f"The draft was not saved: {err}", warn=True)
        else:
            self.refresh()

    def press_publish(self):
        if not self.flush():
            return
        if not self.doc.changes():
            self.refresh("Nothing to publish: the lamps match the game.")
            return
        newer = False
        if not self.doc.problems() and self.doc.changed_elsewhere:
            newer = messagebox.askyesno("The game file changed", "Someone changed the lamp file after you "
                                        "started. Put your changes on top of it?", parent=self.lab)
            if not newer:
                self.refresh("Not published. The game file is as it was.", warn=True)
                return
        try:
            self.doc.publish(replace_newer=newer)
        except (OSError, ValueError) as err:
            self.refresh(f"Not published. The game file is as it was.\n{'' if self.doc.problems() else err}".strip(),
                         warn=True)
        else:
            self.page.travelled(self.published_words)

    published_words = "Published. The game uses it the next time it starts."

    def press_undo_publish(self):
        if self.doc.changes() and not messagebox.askyesno(
                "Unpublished changes", "Undoing the publish also drops your unpublished changes. Go on?",
                parent=self.lab):
            return
        try:
            self.doc.undo_publish()
        except (OSError, ValueError) as err:
            self.refresh(str(err), warn=True)
        else:
            self.drop_draft()
            self.page.travelled("The last publish is undone.")

    def drop_draft(self):
        """The draft belonged to the publish that is gone."""


class LampPanel(_Panel):
    """One of the four plain road lamps."""

    NUMBERS = {key: Number(f"{words} ({unit})" if unit else words, low, high,
                           {"pole_h_m": .1, "spacing_m": 1, "bulb_half": .005, "on_from_night": .01}[key], 3)
               for key, words, unit, low, high in sd.FIELDS if key != "colour"}

    def style(self, published=False):
        return (self.doc.published if published else self.doc.styles()).get(self.key, {})

    def row(self):
        style = self.style()
        if any(sd.reason(k, v) for k, v in style.items() if k in sd.KEYS):
            return None  # Keep the last good picture while a value cannot be used.
        return lk.plain_row(self.key, style, self.page.sizes)

    def before(self):
        return lk.plain_row(self.key, self.style(True), self.page.sizes)

    def fill(self):
        row = self.style()
        for key, words, _unit, _low, _high in sd.FIELDS:
            if key not in row:
                self.note(f"{words}: not set in the game file.")
            elif key == "colour":
                self._colours(row[key], lambda v: self.doc.set(self.key, "colour", v))
            else:
                self._number(self.NUMBERS[key], row[key], lambda v, merge, k=key: self.set(k, v, merge))
        for key, value in self.doc.others(self.key).items():
            self.note(f"Read only, kept as it is: {key} = {value}")
        self.note("Night level is how dark it is when the lamps come on: 0 is day, 1 is full night.")
        self.note("If the player changes lamp spacing in Options, that replaces the distance here.")
        self.note("A plain lamp is a post with a bulb. For arms, beams and sizes pick one of the road lamps.")

    def set(self, key, value, merge):
        """As ``LampDocument.set``, but a drag stays one undo step."""
        if merge is None:
            self.doc.set(self.key, key, value)
            return

        def mutate(changes):
            row = {**changes.pop(self.key, {}), key: value}
            if value == self.doc.published[self.key][key]:
                del row[key]
            if row:
                changes[self.key] = row
        self.doc.change(mutate, merge=(self.key, merge))

    def drop_draft(self):
        sd.draft_path().unlink(missing_ok=True)


class KindPanel(_Panel):
    """One lamp of the kinds table."""

    def row(self):
        row = self.doc.row(self.key)
        return None if lk.problem(row) else row

    def before(self):
        return self.doc.base(self.key)

    def change(self, mutate, merge=None):
        self.doc.edit(self.key, mutate, merge=(self.key, merge) if merge else None)

    def _set(self, spec, value, mutate):
        self._number(spec, value, lambda v, merge: self.change(lambda row: mutate(row, v), merge))

    def _pick(self, title, value, choices, mutate):
        self._choice(self.fields, title, value, choices,
                     lambda v: self.change(lambda row: mutate(row, v)))

    def fill(self):
        row = self.doc.row(self.key)
        beam, mount, wall = row["beam"], row["mount"], row["mount"]["type"] == "Wall"

        def put(where, key, factor=1.0):
            return lambda row, v: (row if where is None else row[where]).__setitem__(key, v * factor)

        self._heading("Light")
        self._pick("Size", row["size"], [(words, key) for key, words in SIZE_WORDS.items()],
                   lambda row, v: row.update(size=v))
        if row["size"] != "Marker":
            self._set(Number("Brightness (%)", 5, 500, 5), row["brightness"] * 100, put(None, "brightness", .01))
        self._set(Number("Reach (%)", 25, 300, 5), row["reach"] * 100, put(None, "reach", .01))
        self._set(Number("Glow (%)", 0, 300, 5), row["glow"] * 100, put(None, "glow", .01))
        if wall:
            self.note("Colour: each light on a building keeps its own. The picture uses warm white.")
        else:
            self._colours(mount["colour"], lambda v: self.change(lambda row: row["mount"].update(colour=v)))
        self._pick("After a power cut", row["technology"], [(w, k) for k, w in TECHNOLOGY_WORDS.items()],
                   lambda row, v: row.update(technology=v))

        self._heading("Direction")
        if row["size"] == "Marker":
            self.note("A marker only glows. Give it a larger size to light the ground.")
        else:
            self._pick("Shines", bool(beam), [("In a beam", True), ("All round", False)], lk.set_aimed)
            if beam:
                self._set(Number("Beam tilt (°)", 3 if wall else -90, 177 if wall else 90, 1, 1), lk.tilt(beam), lk.set_tilt)
                self._set(Number("Beam width (°)", 20, 160, 2, 1), beam["half_angle_deg"] * 2,
                          put("beam", "half_angle_deg", .5))
                self.note("Tilt 0 points straight down, 90 level, " + ("180 straight up." if wall else "below 0 away from the road."))

        self._heading("Shape")
        if wall:
            self._set(Number("Fitting size (m)", .05, 2, .01), lk.extent(row), lk.set_extent)
            self._number(Number("Hung at (m)", .1, 4, .1), self.page.hang(row), self.page.set_hang)
            self.note("Hung at is for this picture only. In the game the building's own plan places the lamp.")
        else:
            low = lk.lowest(row)
            if low is not None:
                self._set(Number("Height (m)", math.ceil(low * 10) / 10, 30, .1), lk.height(row), lk.set_height)
            if lk.arm(row) >= .5:
                self._set(Number("Arm (m)", .5, 8, .1), lk.arm(row), lk.set_arm)
            if wide := lk.post_width(row):
                self._set(Number("Post width (m)", .05, 1.5, .01), wide, lk.set_post_width)
            if lk.arm(row) < .5:
                self.note("This lamp has no arm. To get one, start a new kind from Town or Main road.")
            self._heading("On the road")
            self._set(Number("Post spacing (m)", 5, 120, 1), mount["spacing_m"], put("mount", "spacing_m"))
            self._set(Number("Night level", 0, 1, .01), mount["on_from_night"], put("mount", "on_from_night"))
            self.note("Night level is how dark it is when the lamps come on: 0 is day, 1 is full night.")
            self._pick("On a motorway", mount["middle"], [("At the side", False), ("In the middle", True)],
                       lambda row, v: row["mount"].update(middle=v))
        self._heading("Name")
        self._entry(self.fields, "Name", row["name"], lambda v: self.change(lambda row: row.update(name=v)), kind=str)
        self.note(f"Saved games know this lamp as {row['id']}. That never changes.")


class LampPage(tk.Frame):
    """Pictures of all lamps on the left, the picked one in the middle, its settings on the right."""

    def __init__(self, lab, looks, kinds, failures):
        from . import design_lab as ui

        super().__init__(lab.page, bg=ui.BG)
        self.lab, self.ui, self.looks, self.kinds, self.failures = lab, ui, looks, kinds, failures
        self.sizes = kinds.table.sizes if kinds else FALLBACK_SIZES
        self.tiles, self.panel, self.lamps, self._listed = {}, None, [], None
        self.hangs, self.jobs, self.grip = lab.lamp_hangs, {}, None
        self._build()
        self.bind("<Destroy>", lambda e: e.widget is self and self._stop(), add="+")
        self.fill_list()
        self.open(lab.lamp_pick if self._has(lab.lamp_pick) else self._first())

    @property
    def view(self) -> lk.View:
        return self.lab.lamp_view

    @view.setter
    def view(self, value):
        self.lab.lamp_view = value

    def _has(self, pick):
        kind, key = pick
        return (self.looks is not None and key in self.looks.published) if kind == "plain" else (
            self.kinds is not None and key in self.kinds.rows())

    def _first(self):
        return ("plain", next(iter(self.looks.published))) if self.looks else ("kind", next(iter(self.kinds.rows())))

    # ---- building ------------------------------------------------------------------------

    def _build(self):
        ui = self.ui
        bar = tk.Frame(self, bg=ui.BG)
        bar.pack(fill="x")
        ui.label(bar, "Street lamps", size=16, bold=True).pack(side="left")
        self.buttons = {}
        for title, action in (("Publish", lambda: self.panel.press_publish()),
                              ("Undo last publish", lambda: self.panel.press_undo_publish()),
                              ("Save draft", lambda: self.panel.save_draft()),
                              ("Redo", lambda: self.panel.travel(True)), ("Undo", lambda: self.panel.travel(False))):
            made = self.buttons[title] = self._button(bar, title, action, padx=8, pady=4)
            made.pack(side="right", padx=(4, 0))
        self.status = ui.label(self, "", justify="left", size=9)
        self.status.pack(fill="x", pady=(2, 6))
        self.status.bind("<Configure>", lambda e: self.status.configure(wraplength=max(200, e.width - 8)))
        body = tk.Frame(self, bg=ui.BG)
        body.pack(fill="both", expand=True)
        unit = self.unit = max(1.0, self.winfo_fpixels("1i") / 96)  # Text size against 100 percent.
        self.tile = round(TILE * min(unit, 1.15))
        left = tk.Frame(body, bg=ui.BG, width=round(LEFT * min(unit, 1.15)))
        left.pack(side="left", fill="y")
        left.pack_propagate(False)
        self.right = tk.Frame(body, bg=ui.CARD, width=round(RIGHT * min(unit, 1.3)))
        centre = tk.Frame(body, bg=ui.BG)
        centre.pack(side="left", fill="both", expand=True, padx=12)
        self.right.pack(side="right", fill="y", before=centre)
        self.right.pack_propagate(False)
        self._build_centre(centre)

        foot = tk.Frame(left, bg=ui.BG)
        foot.pack(side="bottom", fill="x", pady=(6, 0))
        self.copy_button = self._button(foot, "New kind from this…", self.new_kind, pady=4)
        self.copy_button.pack(fill="x")
        self.reset_button = self._button(foot, "Put this lamp back", self.reset, pady=4)
        self.reset_button.pack(fill="x", pady=(4, 0))
        self.list = ScrollableFrame(left)
        self.list.pack(fill="both", expand=True)
        self.list._canvas.configure(bg=ui.BG)

    def _button(self, parent, title, action, **kw):
        made = self.ui.button(parent, title, action, **kw)
        made.configure(takefocus=1)
        made.bind("<Return>", lambda _e: made.invoke())
        return made

    def _build_centre(self, centre):
        ui, view = self.ui, self.view
        top = tk.Frame(centre, bg=ui.BG)
        top.pack(fill="x")
        words = dict(SHOWS)
        self.show_box = ttk.Combobox(top, state="readonly", values=list(words.values()), width=15)
        self.show_box.set(words[self.lab.lamp_show])
        self.show_box.bind("<<ComboboxSelected>>", self.pick_show)
        self.show_box.pack(side="left")
        self.state_box = ttk.Combobox(top, state="readonly", values=list(SUPPLY.values()), width=15, height=len(SUPPLY))
        self.state_box.set(SUPPLY.get(self.lab.lamp_state.get(), ""))
        self.state_box.bind("<<ComboboxSelected>>", self.pick_state)
        self.state_box.pack(side="left", padx=6)
        if self.unit > 1.2:  # Large text: the view buttons need a line of their own.
            top = tk.Frame(centre, bg=ui.BG)
            top.pack(fill="x", pady=(4, 0))
        for title, action in (("+", lambda: self.zoom(1.25)), ("−", lambda: self.zoom(.8)),
                              ("▸", lambda: self.turn(15)), ("◂", lambda: self.turn(-15))):
            self._button(top, title, action, padx=7, pady=2).pack(side="right", padx=(4, 0))
        self.far_button = self._button(top, "", self.toggle_street, padx=8, pady=2)
        self.far_button.pack(side="right")

        light = tk.Frame(centre, bg=ui.BG)
        light.pack(fill="x", pady=(6, 4))
        self._button(light, "Day", lambda: self.set_night(0), padx=8, pady=1).pack(side="left")
        self.night = tk.Scale(light, from_=0, to=1, resolution=.01, showvalue=0, orient="horizontal", takefocus=1,
                              bg=ui.MUTED, troughcolor=ui.CARD, activebackground=ui.INK, bd=0, width=12, sliderlength=14,
                              highlightthickness=1, highlightbackground=ui.BG, highlightcolor=ui.ACCENT)
        self.night.set(view.night)
        self.night.configure(command=lambda v: abs(float(v) - self.view.night) > .005 and self.look(night=float(v), quick=True))
        self.night.pack(side="left", fill="x", expand=True, padx=6)
        self._button(light, "Night", lambda: self.set_night(1), padx=8, pady=1).pack(side="left")
        self.beam = tk.BooleanVar(self, view.beam)
        tk.Checkbutton(light, text="Show the beam", variable=self.beam, command=lambda: self.look(beam=self.beam.get()),
                       bg=ui.BG, fg=ui.INK, selectcolor=ui.CARD, activebackground=ui.BG, activeforeground=ui.INK,
                       highlightthickness=1, highlightbackground=ui.BG, highlightcolor=ui.ACCENT,
                       font=("Segoe UI", 9)).pack(side="left", padx=(10, 0))

        foot = tk.Frame(centre, bg=ui.BG)
        foot.pack(side="bottom", fill="x", pady=(4, 0))
        self.back_button = self._button(foot, "Put the lamps back", self.stand_up, padx=8, pady=1)
        self.facts = ui.label(foot, "", size=9)
        self.facts.pack(fill="x")
        self.hints = ui.label(foot, "", size=9, color=ui.MUTED, justify="left")
        self.hints.pack(fill="x")
        foot.bind("<Configure>", lambda e: self.hints.configure(wraplength=max(200, e.width - 8)))
        self.hint()
        heads = self.heads = tk.Frame(centre, bg=ui.BG)
        for column, text in enumerate(("Before, as in the game", "After, as it is now")):
            heads.columnconfigure(column, weight=1, uniform="heads")
            ui.label(heads, text, size=9, bold=True).grid(row=0, column=column, sticky="w", padx=4)
        self.holder = tk.Frame(centre, bg=ui.CARD, width=200, height=120)
        self.holder.pack(fill="both", expand=True)
        self.holder.pack_propagate(False)
        self.picture = tk.Label(self.holder, bg=ui.CARD, bd=0, cursor="fleur", takefocus=1, highlightthickness=1,
                                highlightbackground=ui.CARD, highlightcolor=ui.ACCENT)
        self.picture.pack(fill="both", expand=True)
        self.holder.bind("<Configure>", lambda _e: self.draw(quick=True))
        for sequence, action in (("<ButtonPress-1>", self.grab), ("<B1-Motion>", self.pull),
                                 ("<ButtonRelease-1>", self.let_go), ("<Double-Button-1>", self.level),
                                 ("<MouseWheel>", lambda e: self.zoom(1.1 if e.delta > 0 else 1 / 1.1)),
                                 ("<Left>", lambda _e: self.turn(-15)), ("<Right>", lambda _e: self.turn(15)),
                                 ("<plus>", lambda _e: self.zoom(1.25)), ("<minus>", lambda _e: self.zoom(.8))):
            self.picture.bind(sequence, action)

    # ---- the list of lamps ---------------------------------------------------------------

    def lamps_by_group(self):
        """``(group, [((source, key), name, row, changed)])``."""
        plain = [(("plain", tier), TIER_WORDS.get(tier, tier), lk.plain_row(tier, style, self.sizes),
                  tier in self.looks.value) for tier, style in self.looks.styles().items()] if self.looks else []
        road, wall = [], []
        for lid, row in (self.kinds.rows() if self.kinds else {}).items():
            (wall if row["mount"]["type"] == "Wall" else road).append(
                (("kind", lid), row["name"], row, self.kinds.changed(lid)))
        return list(zip(GROUPS, (plain, road, wall)))

    def fill_list(self):
        groups = self.lamps_by_group()
        wanted = [(group, [item[0] for item in items]) for group, items in groups]
        if self._listed != wanted:
            self._listed = wanted
            self._make_tiles(groups)
        for _group, items in groups:
            for pick, name, row, changed in items:
                tile = self.tiles[pick]
                sign = name, changed, repr(row["parts"]), row["mount"].get("colour")
                if tile.sign != sign:
                    tile.sign = sign
                    if not lk.problem({**row, "id": "x"}):  # Else the last good picture stays.
                        tile.photo = ImageTk.PhotoImage(
                            lk.portrait(row, (self.tile - 8, self.tile - 12), self.ui.CARD), master=self)
                    tile.item.configure(image=tile.photo or "", text=self._short(("● " if changed else "") + name))

    def _short(self, name):
        """A name that fits under its picture."""
        font = tkfont.Font(self, font=("Segoe UI", 8))
        if font.measure(name) <= self.tile:
            return name
        while name and font.measure(name + "…") > self.tile:
            name = name[:-1]
        return name.rstrip() + "…"

    def _make_tiles(self, groups):
        ui, inside = self.ui, self.list.interior
        for child in inside.winfo_children():
            child.destroy()
        self.tiles, line = {}, 0
        for group, items in groups:
            if not items:
                continue
            tk.Label(inside, text=group, fg=ui.MUTED, bg=ui.BG, anchor="w", font=("Segoe UI", 9, "bold")).grid(row=line, column=0, columnspan=COLUMNS, sticky="w", pady=(6 if line else 0, 2))
            line += 1
            for i, (pick, name, _row, _changed) in enumerate(items):
                item = tk.Button(inside, compound="top", relief="flat", bd=0, bg=ui.CARD, fg=ui.INK, cursor="hand2",
                                 activebackground=ui.CARD_PRESSED, activeforeground=ui.INK, font=("Segoe UI", 8),
                                 padx=0, pady=2, width=self.tile, highlightthickness=2, highlightbackground=ui.BG,
                                 highlightcolor=ui.INK, command=lambda p=pick: self.choose(p))
                item.grid(row=line + i // COLUMNS, column=i % COLUMNS, padx=2, pady=2, sticky="nsew")
                item.bind("<Return>", lambda e: e.widget.invoke())
                item.bind("<FocusIn>", lambda e: self._reveal(e.widget))
                item.bind("<Enter>", lambda _e, n=name: self.hint(n), add="+")
                item.bind("<Leave>", lambda _e: self.hint(), add="+")
                self.tiles[pick] = SimpleNamespace(item=item, sign=None, photo=None)
            line += (len(items) + COLUMNS - 1) // COLUMNS
        for why in self.failures:
            tk.Label(inside, text=why, fg=ui.WARN, bg=ui.BG, wraplength=LEFT - 30, justify="left").grid(
                row=line, column=0, columnspan=COLUMNS, sticky="w", pady=6)
            line += 1
        self._mark()

    def _mark(self):
        for pick, tile in self.tiles.items():
            on = self.panel is not None and pick == self.lab.lamp_pick
            tile.item.configure(bg=self.ui.ACTIVE if on else self.ui.CARD,
                                highlightbackground=self.ui.ACCENT if on else self.ui.BG)

    def _reveal(self, item):
        """Bring a tile reached by keyboard into sight."""
        canvas, inside = self.list._canvas, self.list.interior
        tall, seen = inside.winfo_height(), canvas.winfo_height()
        if tall <= seen:
            return
        top, low = item.winfo_y(), item.winfo_y() + item.winfo_height()
        now = canvas.canvasy(0)
        if top < now:
            canvas.yview_moveto(top / tall)
        elif low > now + seen:
            canvas.yview_moveto((low - seen) / tall)

    def choose(self, pick):
        if self.panel is None or pick != self.lab.lamp_pick:
            if self.panel is not None and not self.panel.flush():
                return
            self.open(pick)

    def open(self, pick):
        """Show one lamp."""
        source, key = pick
        if source == "plain" and self.lab.lamp_tier.get() != key:
            self.lab.lamp_tier.set(key)
        self.lab.lamp_pick = pick
        if self.panel is not None:
            self.panel.destroy()
        kind, doc = (LampPanel, self.looks) if source == "plain" else (KindPanel, self.kinds)
        self.panel = kind(self, doc, key)
        self.panel.pack(fill="both", expand=True)
        self._mark()
        self.panel.refresh()
        if self.tiles[pick].item.winfo_ismapped():
            self._reveal(self.tiles[pick].item)

    def travelled(self, message=""):
        """After undo, redo or publish: the picked lamp may be gone."""
        if not self._has(self.lab.lamp_pick):
            self.open(self._first())
        self.panel.refresh(message)

    def new_kind(self):
        if not self.panel.flush():
            return
        source, key = self.lab.lamp_pick
        if source == "plain":
            self.say("A plain road lamp cannot be copied. Pick one of the road or wall lamps to start from.")
            return
        name = simpledialog.askstring("New kind of lamp", f"Name of the new lamp, made from "
                                      f"{self.kinds.row(key)['name']}:", parent=self.lab)
        if name is None:
            return
        try:
            made = self.kinds.copy(key, name)
        except ValueError as err:
            self.say(str(err))
            return
        self.fill_list()
        self.update_idletasks()
        self.open(("kind", made))
        self.say("New lamp. Publish puts it into the game and on the list of road lamps there."
                 if self.kinds.row(made)["mount"]["type"] == "Road" else "New lamp. Publish puts it into the game.", warn=False)

    def reset(self):
        """The picked lamp as the game has it; Undo brings the changes back."""
        source, key = self.lab.lamp_pick
        if source == "plain":
            self.looks.change(lambda value: value.pop(key, None))
        else:
            base = self.kinds.base(key)["id"]
            self.kinds.reset(key)
            if not self._has(("kind", key)):
                self.fill_list()
                self.open(("kind", base))
                return
        self.panel.pending.clear()
        self.panel.refresh()

    def say(self, text, warn=True):
        self.status.configure(text=text, fg=self.ui.WARN if warn else self.ui.INK)

    def show_state(self, panel, message, warn, moving):
        """Everything around the settings that follows from the document."""
        self.draw(quick=moving)
        if moving and not warn:
            return
        ui, doc = self.ui, panel.doc
        for title, on in (("Undo", doc.can_undo), ("Redo", doc.can_redo), ("Undo last publish", doc.can_undo_publish())):
            self.buttons[title].configure(state="normal" if on else "disabled")
        count, problems = doc.changes(), doc.problems()
        # Dimmed, not disabled: a value still being typed is only taken over when the button is pressed.
        self.buttons["Publish"].configure(bg=ui.ACCENT if count else ui.CARD, fg=ui.BG if count else ui.INK,
                                          activebackground=ui.ACCENT_PRESSED if count else ui.CARD_PRESSED,
                                          activeforeground=ui.BG if count else ui.INK)
        state = ("Matches the game." if not count else
                 f"● {count} change{'s' * (count > 1)} not published yet"
                 f"{'' if doc.dirty else ' (saved as a draft)'}.")
        self.status.configure(text="\n".join(filter(None, [message or state, *problems])),
                              fg=ui.WARN if warn or problems else ui.INK)
        source, key = self.lab.lamp_pick
        new = source == "kind" and self.kinds.is_new(key)
        changed = key in self.looks.value if source == "plain" else self.kinds.changed(key)
        self.reset_button.configure(text="Remove this new lamp" if new else "Put this lamp back",
                                    state="normal" if changed else "disabled")
        self.fill_list()
        self.lab.shell.refresh_marks(force=True)

    # ---- the picture ---------------------------------------------------------------------

    def look(self, quick=False, **changes):
        self.view = replace(self.view, **changes)
        self.draw(quick=quick)

    def set_night(self, night):
        self.look(night=float(night))
        self.night.set(night)

    def turn(self, by):
        self.look(yaw=self._yaw(self.view.yaw + by))

    def _yaw(self, yaw):
        if self.lab.lamp_pick[0] == "kind" and self.kinds.row(self.lab.lamp_pick[1])["mount"]["type"] == "Wall":
            return min(max(yaw, 25), 155)  # Never behind the wall.
        return yaw % 360

    def zoom(self, by):
        self.look(zoom=min(max(self.view.zoom * by, .3), 8), quick=True)

    def toggle_street(self):
        self.look(street=not self.view.street, zoom=1.0)

    def pick_show(self, _event=None):
        self.lab.lamp_show = SHOWS[self.show_box.current()][0]
        self.draw()

    def pick_state(self, _event=None):
        pick = self.lab.lamp_pick
        self.lab.lamp_state.set(list(SUPPLY)[self.state_box.current()])
        self.lab.lamp_pick = pick  # Only a link from elsewhere moves to a plain lamp.
        self.draw()

    def hang(self, row):
        """Height of a wall lamp in the picture: one that shines up starts low."""
        up = row["beam"] and row["beam"]["up"] > 0
        return self.hangs.get(row["id"], .3 if up else 1.3 if row["size"] == "Marker" else 2.2)

    def set_hang(self, value, _merge):
        if not .1 <= value <= 4:
            raise ValueError("Hung at must be between 0.1 and 4 m.")
        self.hangs[self.lab.lamp_pick[1]] = value

    def grab(self, event):
        self.picture.focus_set()
        self.grip = event.x, event.y, self.view.yaw, self.view.pitch, False

    def pull(self, event):
        if self.grip is None:
            return
        x, y, yaw, pitch, moved = self.grip
        if moved or abs(event.x - x) + abs(event.y - y) > 4:
            self.grip = x, y, yaw, pitch, True
            self.look(yaw=self._yaw(yaw - (event.x - x) * .4), pitch=min(max(pitch + (event.y - y) * .25, 12), 70), quick=True)

    def let_go(self, event):
        grip, self.grip = self.grip, None
        if grip is not None and not grip[4]:
            self.knock(event.x, event.y)

    def level(self, _event=None):
        self.look(yaw=lk.View.yaw, pitch=lk.View.pitch, zoom=1.0)

    def knock(self, x, y):
        """Knock down the road lamp under the pointer, in this picture only."""
        if self.lab.lamp_show != "now":
            return
        for number, (x0, y0, x1, y1) in self.lamps:
            if x0 - 6 <= x <= x1 + 6 and y0 - 6 <= y <= y1 + 6:
                self.look(punched=self.view.punched | {number})
                return

    def stand_up(self):
        self.look(punched=frozenset())

    def hint(self, text=""):
        if self.hints.winfo_exists():
            self.hints.configure(text=text or "Drag turns, the wheel zooms, a double click resets. Click a road lamp to knock it down.")

    def _stop(self):
        for job in self.jobs.values():
            self.after_cancel(job)
        self.jobs.clear()

    def draw(self, quick=False):
        """Draw soon. A quick picture is followed by a full one when things come to rest."""
        if "sharp" in self.jobs:
            self.after_cancel(self.jobs.pop("sharp"))
        if "draw" not in self.jobs:
            self.jobs["draw"] = self.after_idle(self._draw)
        self._quick = quick

    def _draw(self):
        self.jobs.pop("draw", None)
        if self._quick:
            self.jobs["sharp"] = self.after(STILL_MS, self._sharpen)
        self._render(not self._quick)

    def _sharpen(self):
        self.jobs.pop("sharp", None)
        self._render(True)

    def _render(self, fine):
        panel, view, show = self.panel, self.view, self.lab.lamp_show
        row, before = panel.row(), panel.before()
        if row is None and show != "before":
            return  # Keep the last good picture while a value cannot be used.
        row = row or before
        wall = row["mount"]["type"] == "Wall"
        view = replace(view, state=self.lab.lamp_state.get(), hang=self.hang(row))
        wide, tall = self.holder.winfo_width() - 2, self.holder.winfo_height() - 2
        if wide < 80 or tall < 80:
            wide, tall = 640, 360  # Not on screen yet.
        if show == "both":
            if not self.heads.winfo_manager():
                self.heads.pack(fill="x", before=self.holder)
                self.draw()  # The picture has less room now.
                return
            half = (wide - 6) // 2
            left, _ = lk.scene(before, self.sizes, (half, tall), view, frame_with=(row,), fine=fine)
            right, self.lamps = lk.scene(row, self.sizes, (half, tall), view, frame_with=(before,), fine=fine)
            image = Image.new("RGB", (wide, tall), self.ui.BG)
            image.paste(left, (0, 0))
            image.paste(right, (wide - half, 0))
        else:
            self.heads.pack_forget()
            image, self.lamps = lk.scene(before if show == "before" else row, self.sizes, (wide, tall), view, fine=fine)
        photo = ImageTk.PhotoImage(image, master=self)
        self.picture.configure(image=photo)
        self.picture.image = photo
        self.far_button.configure(text="Show one lamp" if view.street else "Show the street",
                                  state="disabled" if wall else "normal")
        if view.punched:
            self.back_button.pack(side="right", before=self.facts)
        else:
            self.back_button.pack_forget()
        self.facts.configure(text=self.describe(before if show == "before" else row))

    def describe(self, row):
        size = self.sizes[row["size"]]
        reach = size["range"] * row["reach"] * lk.TILE_M
        words = [f"{lk.extent(row):.2g} m long" if row["mount"]["type"] == "Wall" else f"{lk.height(row):.3g} m tall"]
        if row["mount"]["type"] == "Road":
            words.append(f"one every {row['mount']['spacing_m']:g} m")
            if self.view.night < row["mount"]["on_from_night"]:
                words.append("off: not dark enough yet")
        words.append(f"light reaches {reach:.0f} m" if size["lumens"] else "glows, throws no light")
        return ", ".join(words).capitalize().replace(" M ", " m ") + "."


FALLBACK_SIZES = {name: dict(zip(lk.MEASURES, values)) for name, values in dict(
    Marker=(.015, .09, .2, 0, 0), Small=(.04, .24, .55, 1800, 1.6), Normal=(.06, .36, 1.0, 3000, 2.2),
    Large=(.12, .72, 1.4, 3500, 2.6), Flood=(.18, 1.08, 2.2, 6000, 3.6)).items()}


class LampWork:
    """Both lamp documents, as the rest of the Studio asks about them."""

    def __init__(self):
        self.looks = self.kinds = None

    def open(self) -> list[str]:
        """Read what is not open yet. Returns why a file cannot be edited."""
        failures = []
        for name, kind, words in (("looks", sd.LampDocument, "The plain road lamps"),
                                  ("kinds", lk.KindsDocument, "The other lamps")):
            if getattr(self, name) is None:
                try:
                    setattr(self, name, kind.open())
                except (OSError, ValueError, KeyError, TypeError, AttributeError) as err:
                    failures.append(f"{words} cannot be edited: {err}")
        return failures

    @property
    def docs(self):
        return [doc for doc in (self.looks, self.kinds) if doc is not None]

    @property
    def dirty(self) -> bool:
        return any(doc.dirty for doc in self.docs)


def _page(lab):
    return next((w for w in lab.page.winfo_children() if isinstance(w, LampPage)), None)


def current(lab):
    """The settings on the open page, if there are any."""
    page = _page(lab)
    return page and page.panel


def _shortcut(lab, event):
    panel = current(lab) if lab.section == SECTION else None
    if panel is None:
        return None
    key = event.keysym.lower()
    panel.save_draft() if key == "s" else panel.travel(key == "y")
    return "break"


def _prepare(lab):
    """What the page remembers between visits."""
    for name, start in (("lamp_tier", TIERS[1]), ("lamp_state", STATES[0])):
        if not hasattr(lab, name):
            setattr(lab, name, tk.StringVar(lab, start))
        var = getattr(lab, name)
        if not getattr(var, "lamp_watched", False):  # A link from elsewhere names a plain road lamp.
            var.lamp_watched = True
            var.trace_add("write", lambda *_: setattr(lab, "lamp_pick", ("plain", lab.lamp_tier.get())))
    for name, start in (("lamp_pick", ("plain", lab.lamp_tier.get())), ("lamp_view", lk.View()),
                        ("lamp_show", "now"), ("lamp_hangs", {})):
        if not hasattr(lab, name):
            setattr(lab, name, start)
    if not getattr(lab, "lamp_keys", False):
        for sequence in ("<Control-z>", "<Control-y>", "<Control-s>"):
            lab.winfo_toplevel().bind(sequence, lambda event: _shortcut(lab, event), add="+")
        lab.lamp_keys = True


def attach(lab):
    """Put the page up. Safe to call twice."""
    if panel := current(lab):
        return panel
    _prepare(lab)
    work = lab.lamp_doc = getattr(lab, "lamp_doc", None) or LampWork()
    failures = work.open()
    if not work.docs:
        from .design_lab import WARN

        tk.Label(lab.page, text="\n".join(failures), fg=WARN, bg=lab.page.cget("bg"), wraplength=700,
                 justify="left").pack(anchor="w")
        return None
    page = LampPage(lab, work.looks, work.kinds, failures)
    page.pack(fill="both", expand=True)
    return page.panel


def confirm_leave(lab) -> bool:
    """Offer to keep unsaved lamp changes. True when it is safe to close."""
    panel = current(lab)
    if panel is not None and not panel.flush():
        return messagebox.askyesno("Unfinished value", "A field holds a value that cannot be used. Leave without it?",
                                   parent=lab)
    work = getattr(lab, "lamp_doc", None)
    if work is None or not work.dirty:
        return True
    choice = messagebox.askyesnocancel("Unsaved lamps", "Save the lamp changes as a draft first?", parent=lab)
    if not choice:
        return choice is False
    try:
        for doc in work.docs:
            if doc.dirty:
                doc.save_draft()
    except OSError as err:
        messagebox.showerror("Draft not saved", str(err), parent=lab)
        return False
    return True
