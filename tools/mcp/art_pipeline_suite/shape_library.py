"""Edit a copy of the footprint before adding it to the reusable shape list."""
import tkinter as tk
from tkinter import messagebox, ttk

from rust_engine_mcp.study_shapes import list_shapes, save_shape
from .aps_headless import apply_headless_root, headless_tests_enabled
from .studio_shell import follow_popup_rules

BG, CARD, INK, MUTED, ACCENT = "#111722", "#1c2635", "#edf3fc", "#aab9cc", "#70e0c3"


class ShapeEditor(tk.Toplevel):
    def __init__(self, parent, study, on_apply):
        super().__init__(parent)
        apply_headless_root(self)
        self.title("Artist Studio  /  Shape editor")
        self.configure(bg=BG, padx=14, pady=12)
        self.geometry("780x640")
        self.minsize(540, 460)
        self.transient(parent.winfo_toplevel())
        self.on_apply = on_apply
        self.cells = study.heights().copy()
        self.w, self.d = study.width, study.depth
        self.cursor = (0, 0)
        self.history = []
        self.shapes = list_shapes()
        self.name = tk.StringVar(self)
        self.summary = tk.StringVar(self)
        self.feedback = tk.StringVar(self)

        def row():
            frame = tk.Frame(self, bg=BG)
            frame.pack(fill="x", pady=4)
            return frame

        def caption(host, text, **kw):
            tk.Label(host, text=text, font=("Segoe UI", 10), bg=BG, fg=INK,
                     **kw).pack(side="left", padx=(0, 6))

        head = row()
        caption(head, "Shape name")
        self.entry = ttk.Entry(head, textvariable=self.name)
        self.entry.pack(side="left", expand=True, fill="x")
        if self.shapes:
            combo = ttk.Combobox(head, values=tuple(self.shapes), state="readonly", width=18)
            combo.set("Load a saved shape")
            combo.pack(side="left", padx=(12, 0))
            combo.bind("<<ComboboxSelected>>", lambda _: self.load(combo.get()))

        size = row()
        self.width = tk.StringVar(self, str(self.w))
        self.depth = tk.StringVar(self, str(self.d))
        for title, var in (("Width", self.width), ("Depth", self.depth)):
            caption(size, title)
            control = ttk.Spinbox(size, from_=2, to=64, width=4, textvariable=var,
                                  command=self.resize_grid)
            control.pack(side="left", padx=(0, 10))
            control.bind("<Return>", lambda _: self.resize_grid())
        ttk.Button(size, text="Resize", command=self.resize_grid).pack(side="left")
        self.undo = ttk.Button(size, text="Undo", command=self.revert, state="disabled")
        self.undo.pack(side="right")
        ttk.Button(size, text="Clear", command=self.clear).pack(side="right", padx=4)
        caption(row(), "", textvariable=self.summary)
        bottom = tk.Frame(self, bg=BG)
        bottom.pack(side="bottom", fill="x", pady=(10, 0))
        tk.Button(bottom, text="Save & apply", command=self.save, bg=ACCENT, fg=BG, activebackground=ACCENT, activeforeground=BG,
                  font=("Segoe UI", 10, "bold"), relief="flat", padx=12, pady=6).pack(side="right")
        ttk.Button(bottom, text="Cancel", command=self.destroy).pack(side="right", padx=6)
        tk.Label(bottom, textvariable=self.feedback, bg=BG, fg=INK,
                 wraplength=260, justify="left").pack(side="left")
        tk.Label(self, text="Left click adds a storey. Right click removes one.   •   Arrows move, + / − edit.",
                 fg=MUTED, bg=BG, wraplength=495).pack(side="bottom")
        self.grid_view = tk.Canvas(self, bg=CARD, width=420, height=280,
                                   highlightthickness=1, highlightbackground=CARD,
                                   highlightcolor=ACCENT, takefocus=True, cursor="crosshair")
        self.grid_view.pack(fill="both", expand=True, pady=6)
        self.grid_view.bind("<Configure>", self.draw)
        for number, delta in ((1, 1), (3, -1)):
            self.grid_view.bind(f"<Button-{number}>", lambda e, step=delta: self.click(e, step))
        self.grid_view.bind("<KeyPress>", self.key)
        self.bind("<Escape>", lambda _: self.destroy())
        self.bind("<Control-z>", lambda _: self.revert())
        self.draw()
        if not headless_tests_enabled():
            self.grab_set()
        follow_popup_rules(self, focus=self.entry, size=(780, 640))

    def remember(self):
        self.history.append((self.w, self.d, self.cells.copy(), self.name.get()))
        self.history = self.history[-80:]
        self.undo.configure(state="normal")
        self.feedback.set("")

    def restore(self, w, d, cells, name):
        self.w, self.d, self.cells = w, d, cells
        self.width.set(str(w))
        self.depth.set(str(d))
        self.name.set(name)
        self.cursor = (0, 0)
        self.draw()

    def revert(self):
        if self.history:
            self.restore(*self.history.pop())
            self.feedback.set("")
        if not self.history:
            self.undo.configure(state="disabled")

    def clear(self):
        self.remember()
        self.cells.clear()
        self.draw()

    def load(self, name):
        self.remember()
        w, d, edits = self.shapes[name]
        self.restore(w, d, {(x, y): h for x, y, h in edits}, name)

    def resize_grid(self):
        try:
            w, d = int(self.width.get()), int(self.depth.get())
            if not (w >= 2 and d >= 2):
                raise ValueError
        except ValueError:
            self.feedback.set("Use at least 2 bays on each side.")
            return False
        if (w, d) != (self.w, self.d):
            self.remember()
            # Keep temporarily hidden bays until save in case the artist expands again.
            self.restore(w, d, self.cells, self.name.get())
        return True

    def visible(self):
        return tuple((x, y, h) for (x, y), h in self.cells.items() if x < self.w and y < self.d)

    def change(self, delta):
        old = self.cells.get(self.cursor, 0)
        new = min(12, max(0, old+delta))
        if new != old:
            self.remember()
            if new:
                self.cells[self.cursor] = new
            else:
                self.cells.pop(self.cursor)
        self.draw()

    def click(self, event, delta):
        x = (event.x - self.left) // self.pitch
        y = (event.y - self.top) // self.pitch
        if 0 <= x < self.w and 0 <= y < self.d:
            self.grid_view.focus_set()
            self.cursor = x, y
            self.change(delta)

    def key(self, event):
        moves = {"Left": (-1, 0), "Right": (1, 0), "Up": (0, -1), "Down": (0, 1)}
        if event.keysym in moves:
            x, y = self.cursor
            dx, dy = moves[event.keysym]
            self.cursor = max(0, min(x+dx, self.w-1)), max(0, min(y+dy, self.d-1))
            self.draw()
        elif event.keysym in ("plus", "equal", "KP_Add"):
            self.change(1)
        elif event.keysym in ("minus", "KP_Subtract"):
            self.change(-1)

    def draw(self, *_):
        canvas = self.grid_view
        width, height = canvas.winfo_width(), canvas.winfo_height()
        self.pitch = p = max(1, min((width-16)//self.w, (height-32)//self.d))
        self.left, self.top = (width-p*self.w)//2, (height-24-p*self.d)//2
        canvas.delete("all")
        for y in range(self.d):
            for x in range(self.w):
                i, j = self.left+x*p, self.top+y*p
                n = self.cells.get((x, y), 0)
                fill = f"#1f{68+n*8:02x}{90+n*9:02x}" if n else "#293849"
                canvas.create_rectangle(i, j, i+p-1, j+p-1, fill=fill,
                                        outline=ACCENT if self.cursor == (x, y) else BG,
                                        width=3 if self.cursor == (x, y) else 1)
                if n and p >= 11:
                    canvas.create_text(i+p/2, j+p/2, text=str(n), fill=INK,
                                       font=("Segoe UI", -min(17, p-3)))
        canvas.create_text(width//2, height-14, text="STREET", fill=MUTED)
        count = len(self.visible())
        clipped = len(self.cells) - count
        self.summary.set(f"{4*self.w} × {4*self.d} m    /    {16*count} m² footprint    /    "
                         f"{self.cells.get(self.cursor, 0)} storeys selected"
                         + (f"    /    {clipped} outside grid" if clipped else ""))

    def save(self):
        if not self.resize_grid():
            return
        edits = self.visible()
        if len(edits) != len(self.cells) and not messagebox.askokcancel(
                "Crop shape", "Save only bays inside the visible grid?", parent=self):
            return
        args = self.name.get(), self.w, self.d, edits
        try:
            try:
                saved = save_shape(*args)
            except FileExistsError:
                if not messagebox.askyesno("Replace template", "Replace the saved shape of this name?",
                                           parent=self):
                    return
                saved = save_shape(*args, replace=True)
        except (OSError, ValueError) as exc:
            self.feedback.set(str(exc))
            return
        self.on_apply(*saved)
        self.destroy()


def open_shape_editor(parent, study, on_apply):
    return ShapeEditor(parent, study, on_apply)
