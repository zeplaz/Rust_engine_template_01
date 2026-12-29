"""The "New art" window: look at staged sheets beside the game's, then accept or reject them.

All reading, deciding and undoing is in ``rust_engine_mcp.sheet_review``; this is the window over it.
Pictures are read on a worker thread and drawn on the Tk thread.
"""
from __future__ import annotations

import tkinter as tk
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image, ImageTk

from rust_engine_mcp import sheet_review as sr

from . import aps_theme as theme
from .aps_tk import mark_choice, themed_text
from .studio_shell import follow_popup_rules

SIZE = (1240, 640)  # fits a 1280x720 screen
LIST_PX, SIDE_PX = 230, 290  # at 100 percent text
SMALL_PX_PER_M = 5  # about the size of a vehicle while playing
GROUNDS = {"dark": ("#3d4438", "#f2f2ee"), "light": ("#c9c3ac", "#1d1d1b")}  # ground, ink on it
STATE_COLOURS = {sr.WAITING: "COLOR_TEXT_BODY", sr.IN_GAME: "COLOR_PASS", sr.ACCEPTED: "COLOR_WARN",
                 sr.REJECTED: "COLOR_FAIL", sr.OUT_OF_DATE: "COLOR_WARN"}


def plain_reason(reason: str) -> str:
    """Why a folder is not shown, without file names."""
    if "atlas_meta.json" in reason:
        return "These pictures have no description file. Draw them again."
    return reason


def new_art_button(parent, make_button, root: Path | None = None) -> tk.Button:
    """A "New art (n waiting)" button for a Studio page. ``make_button(parent, title, action)``."""
    def title() -> str:
        try:
            count = sr.waiting_count(root)
        except (OSError, ValueError, KeyError):
            return "New art"
        return f"New art ({count} waiting)" if count else "New art"

    def refresh() -> None:
        if button.winfo_exists():
            button.configure(text=title())

    button = make_button(parent, title(), lambda: open_review(button, root=root, on_change=refresh))
    return button


def open_review(parent: tk.Misc, *, root: Path | None = None, on_change=None) -> "ReviewWindow":
    """Open the window, or bring the open one forward."""
    top = parent.winfo_toplevel()
    window = getattr(top, "_sheet_review", None)
    if window is not None and window.winfo_exists():
        window.lift()
        window.items_box.focus_set()
        return window
    window = top._sheet_review = ReviewWindow(top, root=root, on_change=on_change)
    return window


class ReviewWindow(tk.Toplevel):
    def __init__(self, owner, *, root: Path | None = None, on_change=None):
        super().__init__(owner)
        self.title("New art")
        self.configure(bg=theme.COLOR_PANEL_BG)
        self.transient(owner)
        self.root_dir, self.on_change = root, on_change or (lambda: None)
        # Undo outlives the window: closing it must not strand an accept.
        if not hasattr(owner, "_sheet_review_undo"):
            owner._sheet_review_undo = []
        self.history: list[sr.Step] = owner._sheet_review_undo
        self.unit = max(1.0, self.winfo_fpixels("1i") / 96)
        self.items, self.skipped, self.item, self.version = [], [], None, None
        self.load = tk.StringVar(self, "empty")
        self.light = tk.StringVar(self, "midday")
        self.ground = tk.StringVar(self, "dark")
        self.zoom = tk.StringVar(self, "game")
        self.flip = "both"  # both, new or now: F flips New and Now in place
        self.seen: dict[tuple, set[int]] = {}  # directions drawn for each staged version
        self.choice = tk.StringVar(self)
        self.confirming = False
        self.pool = ThreadPoolExecutor(max_workers=1)
        self.jobs: dict = {}  # key -> future
        self.pictures: dict = {}  # what the worker has read
        self.thumbs, self.photos = {}, []
        self.poll_job = self.draw_job = None
        self._build()
        self.bind("<Escape>", lambda _e: (self.escape(), "break")[1])
        for keys, step in (("<Up> <Left>", -1), ("<Down> <Right>", 1)):
            for key in keys.split():
                self.bind(key, lambda e, s=step: self.arrow(e, s))
        for key in ("<f>", "<F>"):
            self.bind(key, self.flip_key)
        self.bind("<Destroy>", lambda e: e.widget is self and self._stop(), add="+")
        self.refresh(thumbs=False)
        first = next((i for i in self.items if i.state == sr.WAITING), self.items[0] if self.items else None)
        self.select(first)  # The chosen vehicle's pictures are read before the small ones in the list.
        self.read_thumbs()
        follow_popup_rules(self, focus=self.items_box, size=SIZE)

    # ---- building --------------------------------------------------------------------

    def button(self, parent, title, action, *, primary=False):
        button = tk.Button(
            parent, text=title, command=action, relief="flat", bd=0, padx=10, pady=4, font=theme.FONT_UI,
            cursor="hand2", takefocus=1, bg=theme.COLOR_ACCENT if primary else theme.COLOR_SELECT_BG,
            fg=theme.COLOR_PANEL_BG if primary else theme.COLOR_TEXT_BODY,
            activebackground=theme.COLOR_SELECT_ACTIVE, activeforeground=theme.COLOR_TEXT_BODY,
            disabledforeground=theme.COLOR_TEXT_HINT, highlightthickness=2,
            highlightbackground=theme.COLOR_PANEL_BG, highlightcolor=theme.COLOR_ACCENT)
        button.bind("<Return>", lambda _e: button.invoke())
        return button

    def label(self, parent, text="", *, font=None, colour=None, **kw):
        return tk.Label(parent, text=text, bg=parent.cget("bg"), fg=colour or theme.COLOR_TEXT_BODY,
                        font=font or theme.FONT_UI, anchor="w", justify="left", **kw)

    def toggles(self, parent, variable, choices, command):
        group = tk.Frame(parent, bg=theme.COLOR_PANEL_BG)
        for value, title in choices:
            made = tk.Radiobutton(
                group, text=title, value=value, variable=variable, command=command, indicatoron=False, bd=0,
                padx=8, pady=3, font=theme.FONT_UI, bg=theme.COLOR_INPUT_BG, fg=theme.COLOR_TEXT_BODY,
                selectcolor=theme.COLOR_SELECT_ACTIVE, activebackground=theme.COLOR_SELECT_BG,
                activeforeground=theme.COLOR_TEXT_BODY, highlightthickness=2,
                highlightbackground=theme.COLOR_PANEL_BG, highlightcolor=theme.COLOR_ACCENT)
            made.bind("<Return>", lambda e: e.widget.invoke())
            made.pack(side="left")
        mark_choice(group.winfo_children(), variable)
        return group

    def _build(self):
        grow = min(self.unit, 1.25)
        bg = theme.COLOR_PANEL_BG

        left = tk.Frame(self, bg=bg, width=round(LIST_PX * grow), padx=8, pady=8)
        left.pack(side="left", fill="y")
        left.pack_propagate(False)
        self.count = self.label(left, font=theme.FONT_SECTION)
        self.count.pack(fill="x", pady=(0, 4))
        steps = tk.Frame(left, bg=bg)
        steps.pack(side="bottom", fill="x", pady=(4, 0))
        self.previous = self.button(steps, "◀ Previous", lambda: self.move(-1))
        self.next = self.button(steps, "Next ▶", lambda: self.move(1))
        self.previous.pack(side="left", expand=True, fill="x", padx=(0, 2))
        self.next.pack(side="left", expand=True, fill="x", padx=(2, 0))
        self.left_out = self.label(left, font=theme.FONT_SMALL, colour=theme.COLOR_TEXT_HINT,
                                   wraplength=round((LIST_PX - 20) * grow))
        self.left_out.pack(side="bottom", fill="x", pady=(4, 0))
        self.items_box = tk.Canvas(left, bg=theme.COLOR_INPUT_BG, takefocus=1, highlightthickness=2,
                                   highlightbackground=theme.COLOR_OUTLINE, highlightcolor=theme.COLOR_ACCENT)
        self.items_box.pack(fill="both", expand=True)
        self.items_box.bind("<Button-1>", self.click_list)
        self.items_box.bind("<MouseWheel>", lambda e: self.items_box.yview_scroll(-e.delta // 120, "units"))
        self.items_box.bind("<Configure>", lambda _e: self.draw_list())

        right = tk.Frame(self, bg=bg, width=round(SIDE_PX * grow), padx=8, pady=8)
        right.pack(side="right", fill="y")
        right.pack_propagate(False)
        wrap = round((SIDE_PX - 20) * grow)
        self.name = self.label(right, font=theme.FONT_TITLE, wraplength=wrap)
        self.name.pack(fill="x")
        self.state = self.label(right, font=theme.FONT_SECTION, wraplength=wrap)
        self.state.pack(fill="x")
        self.said = self.label(right, font=theme.FONT_SMALL, wraplength=wrap)  # what the last press did
        self.said.pack(side="bottom", fill="x", pady=(4, 0))
        self.undo_button = self.button(right, "Undo", self.press_undo)
        self.undo_button.pack(side="bottom", fill="x", pady=(4, 0))
        self.choices = tk.Frame(right, bg=bg)
        self.choices.pack(side="bottom", fill="x", pady=(6, 0))
        self.accept_button = self.button(self.choices, "Accept", self.press_accept)
        self.reject_button = self.button(self.choices, "Reject", self.press_reject)
        self.confirm_button = self.button(self.choices, "Put it in the game", self.press_confirm, primary=True)
        self.cancel_button = self.button(self.choices, "Cancel", self.cancel_confirm)
        self.note = themed_text(right, height=3, width=10, wrap="word", font=theme.FONT_UI, undo=True,
                                highlightthickness=2, bg=theme.COLOR_INPUT_BG)
        self.note.pack(side="bottom", fill="x")
        self.note.bind("<Tab>", lambda e: (e.widget.tk_focusNext().focus_set(), "break")[1])
        self.label(right, "Note (optional)", font=theme.FONT_SMALL).pack(side="bottom", fill="x", pady=(6, 0))
        self.info = themed_text(right, height=4, width=10, wrap="word", font=theme.FONT_UI, takefocus=0,
                                bg=bg, highlightthickness=0, padx=0, pady=4)
        self.info.pack(fill="both", expand=True)

        middle = tk.Frame(self, bg=bg, pady=8)
        middle.pack(side="left", fill="both", expand=True)
        first = tk.Frame(middle, bg=bg)
        first.pack(fill="x")
        self.toggles(first, self.light, (("midday", "Day"), ("night", "Night")), self.show).pack(side="left")
        self.toggles(first, self.load, (("empty", "Empty"), ("full", "Loaded")), self.show).pack(side="left", padx=8)
        self.toggles(first, self.zoom, (("game", "Game size"), ("large", "Larger")), self.draw).pack(side="left")
        self.flip_button = self.button(first, "Flip (F)", self.press_flip)
        self.flip_button.pack(side="left", padx=8)
        second = tk.Frame(middle, bg=bg)
        second.pack(fill="x", pady=(4, 4))
        self.toggles(second, self.ground, (("dark", "Dark ground"), ("light", "Light ground")),
                     self.draw).pack(side="left")
        self.versions = tk.Frame(second, bg=bg)
        self.versions.pack(side="left", padx=8)
        self.load_note = self.label(middle, font=theme.FONT_SMALL, colour=theme.COLOR_TEXT_HINT)
        self.load_note.pack(side="bottom", fill="x")
        self.canvas = tk.Canvas(middle, highlightthickness=0, bg=GROUNDS["dark"][0])
        self.canvas.pack(fill="both", expand=True)
        self.canvas.bind("<Configure>", lambda _e: self.draw_soon())

    # ---- the list ----------------------------------------------------------------------

    def refresh(self, thumbs: bool = True):
        try:
            self.items, self.skipped = sr.scan(self.root_dir)
        except (OSError, ValueError, KeyError) as error:
            self.items, self.skipped = [], []
            self.said.configure(text=str(error), fg=theme.COLOR_FAIL)
        waiting = sum(i.state == sr.WAITING for i in self.items)
        self.count.configure(text=f"{waiting} waiting" if waiting else "Nothing is waiting")
        self.left_out.configure(text="")
        if self.skipped:  # one line per reason, so a long list stays short
            reasons: dict[str, list[str]] = {}
            for name, reason in self.skipped:
                reasons.setdefault(reason, []).append(name)
            lines = [f"{', '.join(names[:3])}{' and more' if len(names) > 3 else ''}: {plain_reason(reason)}"
                     for reason, names in list(reasons.items())[:3]]
            self.left_out.configure(text="Not shown\n" + "\n".join(lines))
        if thumbs:
            self.read_thumbs()
        self.draw_list()

    def read_thumbs(self):
        for item in self.items:
            version = item.versions[0]
            self.fetch(("thumb", version.key, version.sheets_sha), self.read_thumb, version)

    @staticmethod
    def read_thumb(version):
        return sr.new_cells(version, "empty", "midday", count=2)[0][1]

    def row_px(self) -> int:
        return round(52 * self.unit)

    def draw_list(self):
        box, high, side = self.items_box, self.row_px(), round(46 * self.unit)
        box.delete("all")
        width = max(box.winfo_width(), round((LIST_PX - 20) * min(self.unit, 1.25)))
        for n, item in enumerate(self.items):
            top = n * high
            if self.item is not None and item.family == self.item.family:
                box.create_rectangle(0, top, width, top + high, fill=theme.COLOR_SELECT_ACTIVE, width=0)
                box.create_rectangle(0, top, 3, top + high, fill=theme.COLOR_TEXT_BODY, width=0)
            key = ("thumb", item.versions[0].key, item.versions[0].sheets_sha)
            picture = self.pictures.get(key)
            if picture is not None:
                if (key, side) not in self.thumbs:
                    self.thumbs[key, side] = ImageTk.PhotoImage(picture.resize((side, side), Image.Resampling.LANCZOS), master=self)
                box.create_image(4 + side // 2, top + high // 2, image=self.thumbs[key, side])
            x = side + 10
            box.create_text(x, top + high // 2, text=item.name, anchor="sw", fill=theme.COLOR_TEXT_BODY,
                            font=theme.FONT_UI_BOLD)
            words = sr.STATE_WORDS[item.state].replace(", not in the game yet", ", not in game")
            box.create_text(x, top + high // 2, text=words, anchor="nw",
                            fill=theme.COLOR_TEXT_BODY, font=theme.FONT_SMALL)
        box.configure(scrollregion=(0, 0, width, len(self.items) * high), yscrollincrement=high)

    def click_list(self, event):
        self.items_box.focus_set()
        index = int(self.items_box.canvasy(event.y)) // self.row_px()
        if 0 <= index < len(self.items):
            self.select(self.items[index])

    def arrow(self, event, step):
        if event.widget is self.note:  # the arrows move the text cursor there
            return None
        self.move(step)
        return "break"

    def move(self, step):
        if not self.items:
            return
        at = next((n for n, i in enumerate(self.items) if self.item and i.family == self.item.family), 0)
        self.select(self.items[max(0, min(len(self.items) - 1, at + step))])

    def _see_selected(self):
        total, high = len(self.items) * self.row_px(), self.items_box.winfo_height()
        if not self.item or total <= high or high <= 1:
            return
        at = next(n for n, i in enumerate(self.items) if i.family == self.item.family)
        top, bottom = self.items_box.yview()
        if at * self.row_px() < top * total:
            self.items_box.yview_moveto(at * self.row_px() / total)
        elif (at + 1) * self.row_px() > bottom * total:
            self.items_box.yview_moveto(((at + 1) * self.row_px() - high) / total)

    # ---- the chosen vehicle ------------------------------------------------------------

    def select(self, item, key: str | None = None):
        self.item = item
        self.confirming = False
        self.flip = "both"
        self.flip_button.configure(text="Flip (F)")
        self.version = None if item is None else next((v for v in item.versions if v.key == key), item.first())
        for child in self.versions.winfo_children():
            child.destroy()
        if self.version is not None:
            self.choice.set(self.version.key)
            if len(item.versions) > 1:
                choices = [(v.key, f"Trial: {v.trial.replace('_', ' ')}" if v.trial else "As drawn")
                           for v in item.versions]
                self.toggles(self.versions, self.choice, choices,
                             lambda: self.select(self.item, self.choice.get())).pack()
        self.note.delete("1.0", "end")
        if self.version is not None:
            self.note.insert("1.0", self.version.note)
        self.note.edit_reset()
        self.draw_list()
        self._see_selected()
        self.draw_side()
        self.show()

    def say(self, info: str):
        self.info.configure(state="normal")
        self.info.delete("1.0", "end")
        self.info.insert("1.0", info)
        self.info.configure(state="disabled")

    def draw_side(self):
        version = self.version
        for button in (self.accept_button, self.reject_button, self.confirm_button, self.cancel_button):
            button.pack_forget()
        # Ready: filled. Not ready: outlined, and it says why.
        self.undo_button.configure(state="normal" if self.history else "disabled",
                                   text=f"Undo {self.history[-1].title}" if self.history else "Nothing to undo yet",
                                   bg=theme.COLOR_SELECT_BG if self.history else theme.COLOR_PANEL_BG,
                                   highlightbackground=theme.COLOR_OUTLINE if self.history else theme.COLOR_PANEL_BG,
                                   relief="flat" if self.history else "solid", bd=0 if self.history else 1,
                                   disabledforeground=theme.COLOR_TEXT_BODY)
        if version is None:
            self.name.configure(text="No staged art")
            self.state.configure(text="")
            self.say("Sheets appear here after they are drawn into staging.")
            return
        self.name.configure(text=self.item.name)
        self.state.configure(text=sr.STATE_WORDS[version.state],
                             fg=getattr(theme, STATE_COLOURS[version.state]))
        if self.confirming:
            lines = sr.changes(version, self.root_dir)
            self.say("Accept will change the game:\n\n" + "\n\n".join(f"• {line}" for line in lines)
                     + "\n\nThe game shows it after a restart. Undo puts these files back.")
            self.confirm_button.pack(side="left", expand=True, fill="x", padx=(0, 2))
            self.cancel_button.pack(side="left", padx=(2, 0))
            return
        self.accept_button.pack(side="left", expand=True, fill="x", padx=(0, 2))
        self.reject_button.pack(side="left", expand=True, fill="x", padx=(2, 0))
        self.accept_button.configure(state="disabled" if version.state == sr.OUT_OF_DATE else "normal")
        self.light_accept()
        try:
            needed = "" if version.state == sr.IN_GAME else sr.blocker(version, self.root_dir)
        except (OSError, ValueError, KeyError) as error:
            needed = str(error)
        if version.state == sr.IN_GAME:
            self.say("The game already draws these pictures.")
        elif version.state == sr.OUT_OF_DATE:
            self.say(needed)
        elif needed:
            self.say(f"Accept records your choice only; the game does not change.\n\n{needed}")
        else:
            self.say("Accept shows what will change in the game before anything is written.\n\n"
                     "Reject keeps the pictures and records your note.")

    def all_seen(self) -> bool:
        v = self.version
        return v is not None and len(self.seen.get((v.key, v.sheets_sha), ())) >= 8

    def light_accept(self):
        """Accept is highlighted only once every direction of this version has been on screen."""
        on = self.all_seen() and str(self.accept_button.cget("state")) == "normal"
        self.accept_button.configure(bg=theme.COLOR_ACCENT if on else theme.COLOR_SELECT_BG,
                                     fg=theme.COLOR_PANEL_BG if on else theme.COLOR_TEXT_BODY,
                                     font=theme.FONT_UI_BOLD if on else theme.FONT_UI)

    def press_flip(self):
        self.flip = {"both": "new", "new": "now", "now": "new"}[self.flip]
        self.flip_button.configure(text=f"Flip (F): {'New' if self.flip == 'new' else 'Now'}")
        self.draw()

    def flip_key(self, event):
        if event.widget is self.note:
            return None
        self.press_flip()
        return "break"

    # ---- decisions ---------------------------------------------------------------------

    def _decide(self, action):
        try:
            said = action()
        except (OSError, ValueError, KeyError) as error:
            self.confirming = False
            self.refresh()
            self.select(self._find(self.item), self.version.key if self.version else None)
            self.said.configure(text=str(error), fg=theme.COLOR_FAIL)
            return False
        self.said.configure(text=said, fg=theme.COLOR_TEXT_BODY)
        return True

    def _find(self, item):
        return next((i for i in self.items if item is not None and i.family == item.family),
                    self.items[0] if self.items else None)

    def _advance(self, before: list[str]):
        """After a decision: the next waiting vehicle in the order the list had when it was made."""
        current = self.item.family
        self.refresh()
        self.on_change()
        by_family = {i.family: i for i in self.items}
        at = before.index(current)
        following = next((by_family[f] for f in before[at:] + before[:at]
                          if f in by_family and by_family[f].state == sr.WAITING), None)
        self.select(following or by_family.get(current))
        self.items_box.focus_set()

    def press_accept(self):
        version = self.version
        if version is None or version.state == sr.OUT_OF_DATE:
            return
        try:
            installs = version.state != sr.IN_GAME and not sr.blocker(version, self.root_dir) \
                and bool(sr.changes(version, self.root_dir))
        except (OSError, ValueError, KeyError) as error:
            self.said.configure(text=str(error), fg=theme.COLOR_FAIL)
            return
        if not installs:  # nothing in the game changes, so there is nothing to confirm
            self.press_confirm()
            return
        self.confirming = True
        self.draw_side()
        self.confirm_button.focus_set()

    def press_confirm(self):
        before = [i.family for i in self.items]

        def action():
            step, needed = sr.accept(self.item, self.version, self.note.get("1.0", "end"), self.root_dir)
            self.history.append(step)
            if needed:
                return f"{self.item.name}: choice recorded, the game is unchanged. {needed}"
            return f"{self.item.name} is in the game. It shows after the game is restarted."

        if self._decide(action):
            self._advance(before)

    def press_reject(self):
        if self.version is None:
            return
        before = [i.family for i in self.items]
        still = self.version.state == sr.IN_GAME

        def action():
            self.history.append(sr.reject(self.item, self.version, self.note.get("1.0", "end")))
            return (f"{self.item.name} rejected. The pictures are kept."
                    + (" The game still draws them; Undo of the accept removes them." if still else ""))

        if self._decide(action):
            self._advance(before)

    def cancel_confirm(self):
        self.confirming = False
        self.draw_side()
        self.accept_button.focus_set()

    def press_undo(self):
        if not self.history:
            return
        step = self.history[-1]

        def action():
            sr.undo(step)
            self.history.pop()
            return f"Undone: {step.title}."

        if self._decide(action):
            self.refresh()
            self.on_change()
            family = next((i for i in self.items if any(v.key == step.key for v in i.versions)), None)
            self.select(family, step.key)
            self.items_box.focus_set()

    def escape(self):
        if self.confirming:
            self.cancel_confirm()
        else:
            self.destroy()

    # ---- pictures ------------------------------------------------------------------------

    def fetch(self, key, read, *args):
        if key in self.pictures or key in self.jobs:
            return
        self.jobs[key] = self.pool.submit(read, *args)
        if self.poll_job is None:
            self.poll_job = self.after(15, self.poll)

    def poll(self):
        self.poll_job = None
        done = [key for key, job in self.jobs.items() if job.done()]
        for key in done:
            job = self.jobs.pop(key)
            self.pictures[key] = None if job.exception() else job.result()
        if done:
            self.draw_list()
        if any(key[0] == "view" for key in done):  # Small pictures do not change the large ones.
            self.draw_soon()
        if self.jobs:
            self.poll_job = self.after(15, self.poll)

    @property
    def busy(self) -> bool:
        return bool(self.jobs) or self.draw_job is not None

    def view_key(self):
        v = self.version
        return ("view", v.key, v.sheets_sha, v.state, self.load.get(), self.light.get())

    def read_view(self, version, load, light):
        new, own = sr.new_cells(version, load, light)
        shape = sr.shape_path(version, self.root_dir or sr.repo_root())
        now = sr.game_cells(version.family, load, light, self.root_dir)
        truck = sr.game_cells(sr.TRUCK, "empty", light, self.root_dir)
        return dict(new=new, own=own, now=now, truck=truck[2] if truck else None,
                    new_m=sr.metres(version.family, shape=shape), now_m=sr.metres(version.family, self.root_dir),
                    truck_m=sr.metres(sr.TRUCK, self.root_dir))

    def show(self):
        if self.version is not None:
            self.fetch(self.view_key(), self.read_view, self.version, self.load.get(), self.light.get())
        self.draw_soon()

    def draw_soon(self):
        if self.draw_job is None:
            self.draw_job = self.after_idle(self.draw)

    def draw(self):
        if self.draw_job is not None:
            self.after_cancel(self.draw_job)
            self.draw_job = None
        canvas = self.canvas
        ground, ink = GROUNDS[self.ground.get()]
        canvas.delete("all")
        canvas.configure(bg=ground)
        self.photos = []
        view = self.pictures.get(self.view_key()) if self.version is not None else None
        width, height = canvas.winfo_width(), canvas.winfo_height()
        if view is None:
            failed = self.version is not None and self.view_key() in self.pictures
            text = "" if self.version is None else \
                "These pictures cannot be read." if failed else "Reading pictures…"
            canvas.create_text(width // 2, height // 2, text=text, fill=ink, font=theme.FONT_UI)
            self.load_note.configure(text="")
            return
        self.load_note.configure(text="" if view["own"] else
                                 "These sheets have no loaded picture: the game shows the empty one.")

        def words(x, y, text, anchor="nw", bold=False, **kw):
            canvas.create_text(x, y, text=text, anchor=anchor, fill=ink,
                               font=theme.FONT_UI_BOLD if bold else theme.FONT_SMALL, **kw)

        def place(cell, x, y, side):
            photo = ImageTk.PhotoImage(cell.resize((max(1, side), max(1, side)), Image.Resampling.LANCZOS),
                                       master=self)
            self.photos.append(photo)
            canvas.create_image(x, y, image=photo)

        head = round(20 * self.unit)
        widest = max(view["new_m"], view["now_m"], view["truck_m"])
        now = view["now"]
        self.flip_button.configure(state="normal" if now is not None else "disabled")
        flip = self.flip if now is not None else "both"
        paired = now is not None and flip == "both"
        per = 2 if paired else 1
        game_ppm = SMALL_PX_PER_M * self.unit
        # The truck stands in the first column; each direction after it holds New and Now side by side.
        best = (0, 4)
        for columns in (2, 4, 8):
            across = 1 + columns * per
            side = min((width - 16) / across, (height - head * 2 - 8) / (8 // columns) / .8)
            if side > best[0]:
                best = (side, columns)
        side, columns = best
        if self.zoom.get() == "game":
            side = min(side, max(widest * game_ppm, 48 * self.unit))
            columns = next((c for c in (4, 2, 1) if (1 + c * per) * side + 16 <= width), 1)
            ppm = min(game_ppm, side / widest)
        else:
            ppm = side / widest
        row_h = max(side * .8, head)
        title = {"both": "New  |  In the game now" if now is not None else "New (nothing in the game yet)",
                 "new": "New", "now": "In the game now"}[flip]
        size_words = "game size" if self.zoom.get() == "game" else "larger"
        words(8, 4, f"{title}  ·  {size_words}", bold=True, tags="title")
        used = (1 + columns * per) * side
        left = max(8, (width - used) / 2)
        top = head + 8
        if view["truck"] is not None:
            words(left + side / 2, top, "Truck", anchor="n")
            place(view["truck"], left + side / 2, top + head + row_h / 2, round(view["truck_m"] * ppm))
        seen = self.seen.setdefault((self.version.key, self.version.sheets_sha), set())
        for f, cell in enumerate(view["new"]):
            x = left + side + (f % columns) * per * side
            y = top + head + (f // columns + .5) * row_h
            if paired:
                place(cell, x + side / 2, y, round(view["new_m"] * ppm))
                place(now[f], x + side * 1.5, y, round(view["now_m"] * ppm))
                canvas.create_line(x + 2 * side, y - row_h / 2 + 4, x + 2 * side, y + row_h / 2 - 4, fill=ink,
                                   dash=(2, 4))
            elif flip == "now":
                place(now[f], x + side / 2, y, round(view["now_m"] * ppm))
            else:
                place(cell, x + side / 2, y, round(view["new_m"] * ppm))
            if flip != "now" and width > 1 and 0 <= y <= height and x + side <= width + 1:
                seen.add(f)
        self.light_accept()

    def _stop(self):
        for job in (self.poll_job, self.draw_job):
            if job is not None:
                self.after_cancel(job)
        self.poll_job = self.draw_job = None
        self.jobs.clear()
        self.pool.shutdown(wait=False, cancel_futures=True)
        # Free the pictures here: Tk images left to be collected on a reading thread can stall it.
        self.thumbs.clear()
        self.photos.clear()
