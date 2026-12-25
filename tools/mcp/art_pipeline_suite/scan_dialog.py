"""Mark swatches on a scanned sheet and bring them in as one pack of materials.

The Studio proposes a square per coloured patch. Click a square to drop it, drag to add one.
"""
from __future__ import annotations

import re
import tkinter as tk
from pathlib import Path
from tkinter import ttk

from PIL import Image, ImageTk

from rust_engine_mcp import texture_scan as ts

VIEW = (900, 640)


class ScanDialog(tk.Toplevel):
    def __init__(self, page, path: Path):
        ui = page.ui
        super().__init__(page, bg=ui.BG, padx=12, pady=10)
        self.page, self.path, self.sheet, self.boxes, self.start = page, path, None, [], None
        self.scale = 1.0
        self.title(f"Import scan   /   {path.name}")
        self.transient(page.winfo_toplevel())
        row = tk.Frame(self, bg=ui.BG)
        row.pack(fill="x", pady=(0, 6))
        ui.label(row, "Pack name").pack(side="left")
        self.name = tk.StringVar(self, re.sub(r"[^a-z0-9]+", "_", path.stem.lower()).strip("_")[:60])
        self.entry = ttk.Entry(row, textvariable=self.name, width=32)
        self.entry.pack(side="left", padx=8)
        self.canvas = tk.Canvas(self, width=VIEW[0], height=VIEW[1], bg=ui.CARD, highlightthickness=0, cursor="cross")
        self.canvas.pack()
        self.message = ui.label(self, "Reading the sheet…", color=ui.WARN, justify="left", wraplength=VIEW[0])
        self.message.pack(fill="x", pady=6)
        row = tk.Frame(self, bg=ui.BG)
        row.pack(fill="x")
        self.go = ui.button(row, "Import", self.finish, primary=True)
        self.go.pack(side="right")
        ui.button(row, "Cancel", self.destroy).pack(side="right", padx=4)
        self.again = ui.button(row, "Find swatches again", self.find)
        self.again.pack(side="left")
        self.clear = ui.button(row, "Clear", lambda: self.show([]))
        self.clear.pack(side="left", padx=4)
        self.canvas.bind("<ButtonPress-1>", self.press)
        self.canvas.bind("<B1-Motion>", self.drag)
        self.canvas.bind("<ButtonRelease-1>", self.release)
        self.bind("<Escape>", lambda _e: self.destroy())
        self.entry.bind("<Return>", lambda _e: self.finish())
        self.ready(False)
        page._background(self.read, self.loaded)

    def ready(self, on):
        for item in (self.go, self.again, self.clear):
            item.configure(state="normal" if on else "disabled")

    def read(self):
        sheet = ts.read_scan(self.path)
        view = sheet.copy()
        view.thumbnail(VIEW, Image.Resampling.BOX)
        return sheet, view, ts.find_swatches(sheet)

    def loaded(self, result, error):
        if not self.winfo_exists():
            return
        if error:
            self.message.configure(text=str(error))
            return
        self.sheet, view, boxes = result
        self.scale = self.sheet.width / view.width
        self.photo = ImageTk.PhotoImage(view, master=self)
        self.canvas.create_image(0, 0, image=self.photo, anchor="nw")
        self.ready(True)
        self.show(boxes)

    def find(self):
        self.show(ts.find_swatches(self.sheet))

    def show(self, boxes):
        self.boxes = sorted(boxes, key=lambda b: (b[1], b[0]))
        self.canvas.delete("box")
        for i, (x, y, side) in enumerate(self.boxes, 1):
            a, b, c, d = (v / self.scale for v in (x, y, x + side, y + side))
            self.canvas.create_rectangle(a, b, c, d, outline="black", width=4, tags="box")
            self.canvas.create_rectangle(a, b, c, d, outline="white", width=2, tags="box")
            self.canvas.create_text((a + c) / 2, (b + d) / 2, text=str(i), fill="white", tags="box",
                                    font=("Segoe UI", 11, "bold"))
        self.message.configure(text=f"{len(self.boxes)} swatches. Click a square to drop it. Drag to add one.")

    def press(self, event):
        self.start = (event.x, event.y) if self.sheet else None

    def _dragged(self, event):
        """The square between the press and the pointer, kept on the sheet."""
        x, y = self.start
        side = max(abs(event.x - x), abs(event.y - y))
        right, down = event.x >= x, event.y >= y
        width, height = self.sheet.width / self.scale, self.sheet.height / self.scale
        side = min(side, width - x if right else x, height - y if down else y)
        return tuple(int(v * self.scale) for v in (x if right else x - side, y if down else y - side, max(0, side)))

    def drag(self, event):
        if self.start:
            self.canvas.delete("new")
            x, y, side = (v / self.scale for v in self._dragged(event))
            self.canvas.create_rectangle(x, y, x + side, y + side, outline="white", dash=(4, 2), tags="new")

    def release(self, event):
        if not self.start:
            return
        self.canvas.delete("new")
        box, (px, py) = self._dragged(event), (v * self.scale for v in self.start)
        self.start = None
        if box[2] >= max(ts.MIN_SIDE, 6 * self.scale):
            self.show([*self.boxes, box])
        else:
            self.show([b for b in self.boxes if not (b[0] <= px <= b[0] + b[2] and b[1] <= py <= b[1] + b[2])])

    def finish(self):
        if not self.sheet:
            return
        page, pack, boxes, sheet, source = self.page, self.name.get().strip(), self.boxes, self.sheet, self.path.name
        if not boxes or not re.fullmatch(r"[a-z0-9_]{1,61}", pack):
            self.message.configure(text="Mark at least one swatch." if not boxes else
                                   "Name the pack with lower-case letters, numbers and underscores.")
            return
        if pack in page.library.packs():
            self.message.configure(text=f"A pack named {pack} already exists.")
            return
        if page.busy or not page.flush():
            self.message.configure(text="Finish the open edit on the Materials page first.")
            return
        self.destroy()
        page.write(lambda: page.library.import_pack(pack, sheet, boxes, source), f"{pack}_01",
                   f"Imported {len(boxes)} materials as {pack}. Search for the name to see the pack.")
