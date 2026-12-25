"""Nonblocking Cycles preview for the current building study."""
import tkinter as tk
from tkinter import ttk

from PIL import Image, ImageTk

from rust_engine_mcp.study_render import render_building
from rust_engine_mcp.study_rig import FPS, LOOP_S
from .aps_headless import apply_headless_root, headless_tests_enabled
from .aps_tooltips import bind_aps_tooltip
from .studio_shell import follow_popup_rules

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
        self.protocol("WM_DELETE_WINDOW", self.hide)
        self.bind("<Escape>", self.hide)
        self.give_back = None
        self.frame = None
        self.frames = []
        self.play_index = 0
        self.play_job = None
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
        self.mode = ttk.Combobox(bar, state="readonly", width=24,
                                 values=("Still", f"Animated · {LOOP_S:g} s loop"))
        self.mode.current(0)
        self.mode.pack(side="left")
        self.mode.bind("<<ComboboxSelected>>", self.changed)
        bind_aps_tooltip(self.mode, "studio_blender_mode")
        self.button = ttk.Button(bar, text="Render draft", command=self.render)
        self.button.pack(side="right")
        ttk.Button(bar, text="Edit rules", command=lab.lift).pack(side="right", padx=5)
        ttk.Label(self, textvariable=self.status, wraplength=500, padding=8).pack(side="bottom", fill="x")
        self.canvas = tk.Canvas(self, bg=RENDER_BG, highlightthickness=0)
        self.canvas.pack(fill="both", expand=True)
        self.canvas.bind("<Configure>", self.draw)

    def show(self):
        if not self.winfo_viewable():  # an open preview stays where the artist put it
            self.give_back = follow_popup_rules(self, size=(860, 720))
        if not headless_tests_enabled():
            self.deiconify()
            self.lift()
            self.button.focus_force()
        self.render()

    def hide(self, _event=None):
        self.withdraw()
        if self.give_back:
            self.give_back()

    def render(self):
        if self.busy:
            return
        try:
            study = self.lab.recipe()
        except ValueError as exc:
            self.status.set(f"Check draft fields · {exc}")
            return
        view = self.view.get()
        operating = self.lab.operating.get()
        animated = self.mode.current() == 1
        self.busy = True
        self.button.configure(state="disabled")
        what = f"{int(LOOP_S*FPS)} frames" if animated else "a still"
        self.status.set(f"Rendering {what} of {view} in Blender…  {operating}  /  {study.sky}"
                        + ("  ·  about a minute" if animated else ""))
        future = self.lab.pool.submit(render_building, study, view, operating, animated,
                                      self.lab.motion_time())

        def finish():
            if not future.done():
                self.after(100, finish)
                return
            self.busy = False
            self.button.configure(state="normal")
            try:
                result = future.result()
            except Exception as exc:
                self.status.set(f"Render failed · {exc}")
                return
            self.stop()
            self.frames = result if animated else [result]
            self.frame = self.frames[0]
            self.snapshot = (study, view, operating, animated)
            self.draw()
            self.changed()
            if animated:
                self.play()
        finish()

    def changed(self, *_):
        if self.busy or self.snapshot is None:
            return
        study, view, operating, animated = self.snapshot
        try:
            current = self.snapshot == (self.lab.recipe(), self.view.get(), self.lab.operating.get(),
                                        self.mode.current() == 1)
        except ValueError:
            current = False
        label = "Current draft" if current else "Previous render · select Render draft to update"
        motion = f"  /  {len(self.frames)} frames looping" if animated else ""
        self.status.set(f"{label}  /  {view}  /  {operating}  /  {study.sky}{motion}  /  seed {study.surface.seed}")

    def play(self):
        """Loop the rendered frames at the rig's frame rate while the window is shown."""
        self.play_job = None
        if len(self.frames) < 2 or not self.winfo_exists():
            return
        if self.winfo_viewable():
            self.play_index = (self.play_index + 1) % len(self.frames)
            self.frame = self.frames[self.play_index]
            self.draw()
        self.play_job = self.after(round(1000/FPS), self.play)

    def stop(self):
        if self.play_job:
            self.after_cancel(self.play_job)
            self.play_job = None
        self.play_index = 0

    def draw(self, *_):
        if self.frame is None:
            return
        image = self.frame.copy()
        image.thumbnail((max(1, self.canvas.winfo_width()), max(1, self.canvas.winfo_height())),
                        Image.Resampling.LANCZOS)
        self.photo = ImageTk.PhotoImage(image, master=self)
        self.canvas.delete("all")
        self.canvas.create_image(self.canvas.winfo_width()//2, self.canvas.winfo_height()//2, image=self.photo)
