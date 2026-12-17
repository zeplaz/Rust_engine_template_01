"""Nonblocking Cycles preview for the current building study."""
import tkinter as tk
from tkinter import ttk

from PIL import Image, ImageTk

from rust_engine_mcp.study_render import render_building
from .aps_headless import apply_headless_root, headless_tests_enabled

# Render backdrop behind the Blender frame.
RENDER_BG = "#131d29"


class BlenderPreview(tk.Toplevel):
    def __init__(self, lab):
        super().__init__(lab)
        apply_headless_root(self)
        self.lab = lab
        self.title("Artist Studio   /   Blender preview")
        self.geometry("860x720")
        self.minsize(530, 390)
        self.protocol("WM_DELETE_WINDOW", self.withdraw)
        self.frame = None
        self.snapshot = None
        self.busy = False
        self.status = tk.StringVar(self)
        bar = ttk.Frame(self, padding=8)
        bar.pack(fill="x")
        ttk.Label(bar, text="Building   /   Cycles").pack(side="left")
        self.view = ttk.Combobox(bar, state="readonly", width=10, values=("Street", "Rear", "Roof"))
        self.view.current(0)
        self.view.pack(side="left", padx=10)
        self.view.bind("<<ComboboxSelected>>", self.changed)
        self.button = ttk.Button(bar, text="Render draft", command=self.render)
        self.button.pack(side="right")
        ttk.Button(bar, text="Edit rules", command=lab.lift).pack(side="right", padx=5)
        ttk.Label(self, textvariable=self.status, wraplength=500, padding=8).pack(side="bottom", fill="x")
        self.canvas = tk.Canvas(self, bg=RENDER_BG, highlightthickness=0)
        self.canvas.pack(fill="both", expand=True)
        self.canvas.bind("<Configure>", self.draw)

    def show(self):
        if not headless_tests_enabled():
            self.deiconify()
            self.lift()
        self.render()

    def render(self):
        if self.busy:
            return
        try:
            study = self.lab.recipe()
        except ValueError as exc:
            self.status.set(f"Check draft fields · {exc}")
            return
        view = self.view.get()
        self.busy = True
        self.button.configure(state="disabled")
        self.status.set(f"Rendering {view} in Blender…  {study.shape}  /  {study.sky}  /  seed {study.surface.seed}")
        future = self.lab.pool.submit(render_building, study, view)

        def finish():
            if not future.done():
                self.after(100, finish)
                return
            self.busy = False
            self.button.configure(state="normal")
            try:
                self.frame = future.result()
            except Exception as exc:
                self.status.set(f"Render failed · {exc}")
                return
            self.snapshot = (study, view)
            self.draw()
            self.changed()
        finish()

    def changed(self, *_):
        if self.busy or self.snapshot is None:
            return
        study, view = self.snapshot
        try:
            current = self.snapshot == (self.lab.recipe(), self.view.get())
        except ValueError:
            current = False
        label = "Current draft" if current else "Previous render · select Render draft to update"
        self.status.set(f"{label}  /  {view}  /  {study.shape}  /  {study.sky}  /  {study.power}  /  seed {study.surface.seed}")

    def draw(self, *_):
        if self.frame is None:
            return
        image = self.frame.copy()
        image.thumbnail((max(1, self.canvas.winfo_width()), max(1, self.canvas.winfo_height())),
                        Image.Resampling.LANCZOS)
        self.photo = ImageTk.PhotoImage(image, master=self)
        self.canvas.delete("all")
        self.canvas.create_image(self.canvas.winfo_width()//2, self.canvas.winfo_height()//2, image=self.photo)
