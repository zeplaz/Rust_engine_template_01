"""Inspect and export independent wave and highlight traces without editing the original."""
import tkinter as tk
from pathlib import Path
from tkinter import filedialog, ttk
from dataclasses import replace
import math
import time

import numpy as np
from rust_engine_mcp.water_motion import Motion, LIMITS

from PIL import Image, ImageTk

from rust_engine_mcp import wave_flow
from rust_engine_mcp import wave_layers as wl


class Compass(tk.Frame):
    """Clockwise in picture coordinates. Detection uses an unoriented axis."""
    def __init__(self, parent, ui, value, changed=None, axis=False):
        super().__init__(parent, bg=ui.BG)
        self.period, self.changed = (180 if axis else 360), changed
        self.dial = tk.Canvas(self, width=74, height=74, highlightthickness=1,
                              highlightbackground=ui.CARD, highlightcolor=ui.ACCENT,
                              bg=ui.BG, cursor="crosshair", takefocus=True)
        self.dial.pack(side="left")
        self.dial.create_oval(6, 6, 68, 68, fill=ui.CARD, outline=ui.MUTED)
        for d in range(0, 360, 45):
            x, y = math.cos(math.radians(d)), math.sin(math.radians(d))
            self.dial.create_line(37+x*26, 37+y*26, 37+x*31, 37+y*31, fill=ui.MUTED)
        self.arrow = self.dial.create_line(37, 37, 63, 37, fill=ui.ACCENT, width=3,
                                           arrow="both" if axis else "last")
        self.dial.create_oval(34, 34, 40, 40, fill=ui.INK, outline="")
        self.readout = ui.label(self, "", bold=True)
        self.readout.pack()
        if axis:
            ui.button(self, "Horizontal", lambda: self.set(0), pady=1).pack(fill="x")
            ui.button(self, "Vertical", lambda: self.set(90), pady=1).pack(fill="x")
        else:
            ui.button(self, "Reverse", self.reverse, pady=2).pack(fill="x")
        self.dial.bind("<Button-1>", self.turn)
        self.dial.bind("<B1-Motion>", self.turn)
        for key, delta in (("Left", -1), ("Right", 1), ("Up", 15), ("Down", -15)):
            self.dial.bind("<" + key + ">", lambda _, step=delta: self.set(self.value+step))
        self.set(value, notify=False)

    def turn(self, event):
        self.dial.focus_set()
        x, y = event.x-37, event.y-37
        if math.hypot(x, y) > 4:
            angle = math.degrees(math.atan2(y, x))
            snap = round(angle/45)*45
            self.set(snap if abs(angle-snap) <= 4 else angle)

    def reverse(self):
        self.set(self.value+180)

    def get(self):
        return self.value

    def set(self, value, notify=True):
        self.value = round(value) % self.period
        a = math.radians(self.value)
        x, y = 26*math.cos(a), 26*math.sin(a)
        back = int(self.period == 180)
        self.dial.coords(self.arrow, 37-x*back, 37-y*back, 37+x, 37+y)
        self.readout.configure(text=("Curve angle  " if back else "") + f"{self.value}°")
        if notify and self.changed:
            self.changed()


class WaveDialog(tk.Toplevel):
    def __init__(self, page, pid, source):
        ui = page.ui
        super().__init__(page, bg=ui.BG, padx=14, pady=12)
        self.title(f"Wave finder and game motion  /  {pid}")
        self.transient(page.winfo_toplevel())
        self.page, self.pid, self.source = page, pid, source
        self.layers, self.hidden, self.pending, self.serial = {}, set(), None, 0
        self.settings = wl.Settings()
        self.bind("<Escape>", lambda _: self.destroy())
        side = max(280, min(680, self.winfo_screenheight()-230, self.winfo_screenwidth()-840))
        self.scale = side / max(source.size)
        self.size = tuple(max(1, round(self.scale*n)) for n in source.size)
        self.canvas = tk.Canvas(self, width=self.size[0], height=self.size[1], bg=ui.CARD,
                                cursor="crosshair", highlightthickness=0)
        self.canvas.pack(side="left", padx=(0, 16))
        self.canvas.bind("<Button-1>", self.toggle)
        panel = tk.Frame(self, bg=ui.BG)
        panel.pack(side="left", fill="both", expand=True)
        def label(text, **kwargs):
            item = ui.label(panel, text, justify="left", wraplength=300, **kwargs)
            item.pack(fill="x", pady=3)
            return item
        label("Wave extraction", size=15, bold=True)
        label("Cyan follows dark strokes. Gold follows bright crests. In line view, click a mark to exclude or restore it.",
              color=ui.MUTED)
        self.direction = Compass(panel, ui, 0, self.request, axis=True)
        self.direction.pack(fill="x", pady=2)
        self.sliders = {}
        tabs = ttk.Notebook(panel)
        tabs.pack(fill="x")
        for name, fields in (
            ("Detection", [("width", "Detection scale (px)", 2, 64),
                           ("contrast", "Wave threshold (%)", 1, 100),
                           ("highlight", "Highlight threshold (%)", 1, 100)]),
            ("Continuity", [("follow", "Continue at % of threshold", 1, 100),
                            ("gap", "Bridge gaps up to (px)", 0, 64),
                            ("reach", "Side tolerance (px)", 1, 32)]),
            ("Length & thickness", [("minimum", "Minimum length (px)", 3, max(source.size)*2),
                                    ("maximum", "Maximum (0 = unlimited)", 0, max(source.size)*2),
                                    ("thickness", "Output thickness (px)", 1, 128)])):
            tab = tk.Frame(tabs, bg=ui.BG)
            tabs.add(tab, text=name)
            for key, title, low, high in fields:
                slider = tk.Scale(tab, from_=low, to=high, orient="horizontal", label=title,
                                  bg=ui.BG, fg=ui.INK, troughcolor=ui.CARD, activebackground=ui.ACCENT,
                                  highlightthickness=0)
                slider.set(getattr(self.settings, key) if key != "highlight" else self.settings.contrast)
                slider.pack(fill="x")
                slider.configure(command=self.request)
                self.sliders[key] = slider
        ui.button(panel, "Recover faint long curves", self.recover, pady=3).pack(fill="x")
        label("Retracing resets exclusions. Changing thickness keeps them.", color=ui.MUTED, size=9)
        self.count = label("Reading marks…", color=ui.ACCENT, bold=True)
        self.enabled = {}
        checks = tk.Frame(panel, bg=ui.BG)
        checks.pack(fill="x")
        for key, title in (("waves", "Waves"), ("highlights", "Highlights")):
            self.enabled[key] = tk.BooleanVar(self, True)
            ttk.Checkbutton(checks, text=title, variable=self.enabled[key], command=self.draw).pack(side="left")
        self.masks = tk.BooleanVar(self, False)
        ttk.Checkbutton(checks, text="Soft masks", variable=self.masks, command=self.draw).pack(side="left")
        self.reset = ui.button(panel, "Restore excluded lines", self.restore, pady=3)
        self.reset.pack(anchor="w", pady=4)
        self.format = tk.StringVar(self, "Curves and layers")
        ttk.Combobox(panel, state="readonly", textvariable=self.format,
                     values=("Curves and layers", "SVG curves only", "PNG + GIMP layers only")).pack(fill="x")
        self.save = ui.button(panel, "Export to folder…", self.export)
        self.save.pack(fill="x", pady=7)
        self.note = label("SVG paths, transparent PNGs and a layered OpenRaster file. Your original stays intact.",
                          color=ui.MUTED, size=9)
        self.motion_panel()
        self.request()

    def recover(self):
        for key, value in dict(width=18, contrast=16, highlight=16, follow=25, gap=22, reach=6).items():
            self.sliders[key].set(value)
        self.request()

    def options(self):
        return wl.Settings(angle=self.direction.get(),
                           **{k: s.get() for k, s in self.sliders.items()})

    def request(self, *_):
        self.publish.configure(state="disabled")
        self.serial += 1
        self.save.configure(state="disabled")
        if self.pending:
            self.after_cancel(self.pending)
        self.pending = self.after(140, self.trace)

    def trace(self):
        self.pending = None
        serial = self.serial
        settings = self.options()
        def done(result, error):
            if not self.winfo_exists() or serial != self.serial:
                return
            if error:
                self.note.configure(text=str(error))
                return
            self.note.configure(text="Longest before filtering  " + "   ".join(
                f"{key} {layer.longest} px" for key, layer in result.items()))
            if replace(self.settings, thickness=settings.thickness) != settings:
                self.hidden.clear()
            self.settings, self.layers = settings, result
            self.draw()
        self.count.configure(text="Tracing…")
        self.page._background(lambda: wl.extract(self.source, settings), done)

    def restore(self):
        self.hidden.clear()
        self.draw()

    def draw(self):
        self.canvas.delete("all")
        source = self.source
        shown = {k: v for k, v in self.layers.items() if self.enabled[k].get()}
        selected = wl.selection(source, shown, self.settings, self.hidden)
        self.selected = {k: v for k, v in selected.items() if v.paths}
        if self.masks.get():
            source = wl.overlay(source, selected)
        base = source.resize(self.size, Image.Resampling.LANCZOS)
        self.photo = ImageTk.PhotoImage(base, master=self)
        self.canvas.create_image(0, 0, image=self.photo, anchor="nw")
        self.lines = {}
        counts = {}
        for name, layer in self.layers.items():
            counts[name] = 0
            if not self.enabled[name].get():
                continue
            for i, path in enumerate(layer.paths):
                key = (name, i)
                off = key in self.hidden
                counts[name] += int(not off)
                if self.masks.get():
                    continue
                points = [v*self.scale for xy in path for v in xy]
                line = self.canvas.create_line(*points, smooth=True, width=2 if off else max(1, self.settings.thickness*self.scale), capstyle="round",
                                               fill=self.page.ui.MUTED if off else wl.COLOURS[name], dash=(3, 4) if off else ())
                self.lines[line] = key
        self.count.configure(text="    ".join(f"{n} {name}" for name, n in counts.items()) or "Tracing…")
        self.reset.configure(state="normal" if self.hidden else "disabled")
        ready = self.settings == self.options()
        self.sync_motion(ready)
        self.save.configure(state="normal" if ready and sum(counts.values()) else "disabled")

    def toggle(self, event):
        x, y = event.x, event.y
        if self.masks.get():
            return
        for item in reversed(self.canvas.find_overlapping(x-4, y-4, x+4, y+4)):
            if item in self.lines:
                self.hidden.symmetric_difference_update([self.lines[item]])
                self.draw()
                break

    def export(self):
        folder = filedialog.askdirectory(parent=self, title="Choose a parent folder for the extraction")
        if not folder:
            return
        selected = {k: v for k, v in self.layers.items() if self.enabled[k].get()}
        settings, hidden, mode = self.settings, self.hidden.copy(), self.format.get()
        def work():
            layers = wl.selection(self.source, selected, settings, hidden)
            return wl.export(Path(folder), self.pid, self.source, layers, settings,
                             curves=not mode.startswith("PNG"), pixels=not mode.startswith("SVG"))
        def done(path, error):
            if self.winfo_exists():
                self.note.configure(text=str(error) if error else f"Saved in {path}")
                self.draw()
        self.save.configure(state="disabled")
        self.note.configure(text="Writing layers…")
        self.page._background(work, done)


    def motion_panel(self):
        ui = self.page.ui
        box = tk.Frame(self, bg=ui.BG)
        box.pack(side="left", padx=(16, 0))
        ui.label(box, "Game layer motion", size=15, bold=True).pack(anchor="w")
        self.saved = tk.BooleanVar(self, False)
        ttk.Checkbutton(box, text="Use saved masks instead of current curves",
                        variable=self.saved, command=self.draw).pack(anchor="w")
        self.preview = tk.Label(box, bg=ui.BG)
        self.preview.pack(pady=4)
        ui.label(box, "16 tiles across. The compasses set still water. A current carries both layers.",
                 color=ui.MUTED, size=9).pack()
        self.river = tk.BooleanVar(self, False)
        ttk.Checkbutton(box, text="Preview a river flowing down", variable=self.river).pack(anchor="w")
        body = tk.Frame(box, bg=ui.BG)
        body.pack(fill="x")
        self.controls, self.live = {}, {}
        self.selected = {}
        self.model = Motion(allow_empty=True)
        for key in wl.COLOURS:
            column = tk.Frame(body, bg=ui.BG, padx=4)
            column.pack(side="left", fill="both", expand=True)
            row = self.model.config.get(key, dict(speed=.5, direction=0, strength=.6, repeat=16))
            ui.label(column, key.title(), bold=True, size=12).pack(anchor="w")
            self.controls[key] = {}
            for field, title, step in (("speed", "Speed (tiles/s)", .01), ("direction", "Direction (°)", 1),
                                       ("strength", "Strength (0 = off)", .01), ("repeat", "Repeat (tiles)", 1)):
                if field == "direction":
                    dial = Compass(column, ui, row[field])
                    dial.pack(fill="x")
                    self.controls[key][field] = dial
                    continue
                low, high = LIMITS[field]
                scale = tk.Scale(column, label=title, from_=low, to=high, resolution=step,
                                 length=165, orient="horizontal", highlightthickness=0,
                                 bg=ui.BG, fg=ui.INK, troughcolor=ui.CARD, activebackground=ui.ACCENT)
                scale.set(row[field])
                scale.pack(fill="x", pady=1)
                self.controls[key][field] = scale
        self.status = ui.label(box, "", color=ui.MUTED, size=9, wraplength=350)
        self.status.pack(pady=3)
        self.publish = ui.button(box, "Save game layers", self.save_motion, primary=True)
        self.publish.pack(fill="x")
        # Half size, 11 pixels to a tile. The game draws this per pixel on the graphics card.
        self.tiles = np.mgrid[:108, :176].astype(np.float32) / 11
        self.started = time.monotonic()
        self.animate()

    def sync_motion(self, ready):
        if self.saved.get():
            self.live = self.model.masks.copy()
            sources = [f"{k}  {self.model.config[k]['source']}" for k in self.live]
            text = "   ".join(sources) or "No saved masks"
        else:
            self.live = {k: wl.tile_mask(v, self.settings) for k, v in self.selected.items()}
            text = ("Live curves   •   Save " + " + ".join(self.live) if self.live else "No curves selected")
            if len(self.live) == 1:
                text += " only. Other saved layer stays unchanged."
        self.status.configure(text=text)
        self.publish.configure(state="normal" if ready and self.live else "disabled")

    def save_motion(self):
        try:
            if self.saved.get():
                model = self.model
            else:
                model = Motion(self.pid, self.live)
                if model.original != self.model.original:
                    raise ValueError("Water layers changed elsewhere. Reopen the finder.")
            for key in self.live:
                model.config[key].update({k: v.get() for k, v in self.controls[key].items()})
            model.save()
            self.model = model
            self.status.configure(text="Saved. Restart the game to load these layers.")
        except (ValueError, KeyError, OSError) as err:
            self.status.configure(text=str(err))

    def frame(self, seconds):
        """The moving layers over plain water, as the game's shader draws them."""
        y, x = self.tiles
        out = Image.new("RGB", (x.shape[1], x.shape[0]), "#317698")
        for key, knobs in self.controls.items():
            if key not in self.live:
                continue
            angle, speed = math.radians(knobs["direction"].get()), knobs["speed"].get()
            marks = wave_flow.drift(self.live[key], x, y, seconds, (math.cos(angle)*speed, math.sin(angle)*speed),
                                    knobs["repeat"].get(), (0, .3) if self.river.get() else (0, 0))
            alpha = Image.fromarray((marks * knobs["strength"].get() * 255).astype(np.uint8))
            out.paste("#083348" if key == "waves" else "#ecfaff", (0, 0, *out.size), alpha)
        return out.resize((352, 216), Image.Resampling.BICUBIC)

    def animate(self):
        began = time.monotonic()
        self.preview.photo = ImageTk.PhotoImage(self.frame(began - self.started), master=self)
        self.preview.configure(image=self.preview.photo)
        # Leave as much time for the controls as the picture took.
        self.after(max(30, round((time.monotonic() - began) * 1000)), self.animate)
