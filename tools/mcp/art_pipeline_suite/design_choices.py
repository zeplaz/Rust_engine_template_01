"""Generated designs side by side, and the seed a saved draft was made from (STU-GEN).

The record kept with a draft is ``{"seed", "building_type", "added"}``. ``added`` lists the equipment the
generator placed, so making the same seed again lifts those pieces first and holds only the artist's own.
"""
from __future__ import annotations

from dataclasses import dataclass, replace
import json
from pathlib import Path
import tkinter as tk
from tkinter import ttk

from PIL import Image, ImageTk

from rust_engine_mcp import study_equipment, study_variants
from rust_engine_mcp.design_study import building_scene
from rust_engine_mcp.study_plan import locked_only
from rust_engine_mcp.study_preview import PreviewState
from rust_engine_mcp.surface_rules import generate_maps

CARDS = 3
MAX_SEED = 999_999_999
TRIES = 24  # Seeds looked at before a row is shown with fewer designs.
PICTURE = (300, 262)
FILE_KEY = "generated"
USE = "Use this design"
HOME, SHOP = "House or flat", "Shop or office"
HOME_ROW = "house"  # The generator reads a building's type from its role; this stands in for an unlinked home.

SHAPE_WORDS = {
    "Block": "Plain block", "Corner L": "L-shaped", "Open U": "U-shaped, open yard",
    "Courtyard": "Around a courtyard", "Cross": "Cross-shaped", "T wing": "T-shaped", "H wing": "H-shaped",
    "I wing": "I-shaped", "Chamfered block": "Cut corners", "Stepped terrace": "Stepped terraces",
    "Tower on podium": "Tower on a wide base", "Custom": "Hand-made shape",
}
WALL_WORDS = {"Kiln brick": "brick", "Limestone": "limestone", "Cast concrete": "concrete",
              "Oak boards": "timber", "Painted steel": "painted steel", "Bare alloy": "bare metal"}
WINDOW_WORDS = {"Loft": "windows in pairs", "Arcade": "arched windows",
                "Ribbon": "long bands of windows", "Workshop": "large workshop windows"}


# ------------------------------------------------------------------ the seed kept with a draft

def read_record(path: Path) -> dict | None:
    """The saved seed of a project file, or None for a draft that has none (or a damaged one)."""
    try:
        raw = json.loads(Path(path).read_text(encoding="utf-8")).get(FILE_KEY)
        seed, kind = raw["seed"], raw.get("building_type", "")
        added = [[int(x), int(y), str(pid), int(turn)] for x, y, pid, turn in raw.get("added", ())]
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        return None
    if type(seed) is not int or not 0 <= seed <= MAX_SEED or kind not in ("", HOME, SHOP):
        return None
    return dict(seed=seed, building_type=kind, added=added)


def write_record(path: Path, record: dict | None) -> None:
    """Add the seed to a project file just saved. Without a record the file stays as it was written."""
    if record is None:
        return
    path = Path(path)
    data = json.loads(path.read_text(encoding="utf-8"))
    data[FILE_KEY] = record
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(data, indent=2, ensure_ascii=False), encoding="utf-8")
    temp.replace(path)


@dataclass
class Accepted:
    """One accepted design, so Undo and Redo move the seed together with the design."""
    before: object
    after: object
    old: dict | None
    new: dict


def after_travel(steps, left, reached, redo, record):
    """The seed that belongs to ``reached`` after Undo or Redo moved there from ``left``."""
    for step in steps:
        if redo and left is step.before and reached is step.after:
            return step.new
        if not redo and reached is step.before and record is step.new:
            step.after = left  # A brush stroke may have been folded into the accepted step.
            return step.old
    return record


# ------------------------------------------------------------------ making a design

def building_type(study, record=None) -> str:
    """The type used for a design with no game role; "" when its role already decides."""
    if study.catalog_id:
        return ""
    if record and record["building_type"]:
        return record["building_type"]
    return HOME if study.door in ("Residential", "Brick entry") else SHOP


def own_equipment(study, record) -> tuple:
    """The pieces the artist placed or moved, without those the generator added."""
    added = {tuple(row) for row in record["added"]} if record else set()
    return tuple(row for row in study.equipment if row not in added)


def make(study, seed: int, *, kind="", record=None, keep=True):
    """``(design, record)`` for a seed. The same draft and seed always give the same design."""
    own = own_equipment(study, record)
    if own != study.equipment:
        study = replace(study, equipment=own)
    row = study.catalog_id or (HOME_ROW if kind == HOME else "")
    design = study_variants.generate_design(replace(study, catalog_id=row), seed, respect_existing=keep)
    design = replace(design, catalog_id=study.catalog_id)
    held = set(own if keep else locked_only(study).equipment)
    return design, dict(seed=seed, building_type=kind,
                        added=[list(row) for row in design.equipment if row not in held])


def count(n, one, many=None):
    return f"{n:,} {one if n == 1 else many or one + 's'}"


def wall_words(material):
    return WALL_WORDS.get(material) or study_equipment.finish_label(material).lower()


def describe(current, design) -> tuple[str, str]:
    """A heading and one plain sentence: what this design is, and how it differs from the open one."""
    heights, old = design.heights(), current.heights()
    tall, was = max(heights.values(), default=0), max(old.values(), default=0)
    plant = design.edits and study_variants.profile_for(design.catalog_id)[0] == "industrial"
    shape = "Street front, yard behind" if plant else SHAPE_WORDS.get(design.shape, design.shape)
    change = ("as tall as yours" if tall == was else
              f"{count(abs(tall - was), 'storey')} {'taller' if tall > was else 'lower'} than yours")
    walls, before = wall_words(design.surface.material), wall_words(current.surface.material)
    walls = f"{walls} walls, as now" if walls == before else f"{walls} walls instead of {before}"
    text = (f"{change}; {walls}; {WINDOW_WORDS.get(design.facade, design.facade.lower())}; "
            f"{sum(heights.values()) * 16:,}\u00a0m² of floor")
    if plant and design.equipment:
        text += f"; {count(len(design.equipment), 'piece')} of equipment"
    return f"{shape}, {count(tall, 'storey')}", text[0].upper() + text[1:] + "."


def warning(start, design) -> str:
    """What accepting would take away or leave unfinished, in one line; "" when nothing."""
    diff = study_variants.candidate_diff(start, design)
    missing = study_equipment.summary(design)["missing"]
    parts = []
    if diff["removed"]:
        parts.append(f"Takes away {count(len(diff['removed']), 'thing')} you placed.")
    if missing:
        parts.append(f"No room for {missing[0].lower()}"
                     + (f" and {len(missing) - 1} more." if len(missing) > 1 else "."))
    elif diff["blocked"]:
        parts.append(f"{count(len(diff['blocked']), 'item')} will need moving.")
    return " ".join(parts)


@dataclass
class Choice:
    seed: int
    design: object
    record: dict
    heading: str
    text: str
    warning: str
    picture: Image.Image


def find_choices(study, first, *, kind, record, keep, turns=0, stop=lambda: False):
    """Yield up to three designs that read differently, then ``(next seed, seeds that do not fit)``."""
    shown, refused, seed = set(), [], first
    for _ in range(TRIES):
        if len(shown) == CARDS or stop():
            break
        this, seed = seed, (seed + 1) % (MAX_SEED + 1)
        try:
            design, made = make(study, this, kind=kind, record=record, keep=keep)
        except ValueError as exc:
            refused.append((this, str(exc)))
            continue
        heading, text = describe(study, design)
        if (heading, text) in shown:
            continue
        shown.add((heading, text))
        start = replace(study, equipment=own_equipment(study, record))
        scene, _ = building_scene(design, generate_maps(design.surface, 512), PreviewState(view_turns=turns))
        yield Choice(this, design, made, heading, text, warning(start, design),
                     scene.resize(PICTURE, Image.Resampling.LANCZOS))
    yield seed, refused


# ------------------------------------------------------------------ the window

class DesignChoices(tk.Toplevel):
    """Three generated designs beside each other. Using one is the Studio's ``accept_generated``."""

    def __init__(self, lab):
        from .design_lab import ACCENT, BG, CARD, INK, MUTED, WARN, button, label
        from .studio_shell import follow_popup_rules

        super().__init__(lab, bg=BG)
        self.title("Compare generated designs")
        self.resizable(False, False)
        self.lab, self.study, self.record = lab, lab.draft, lab.generated
        self.search = 0  # Rises with every new row, so an older search stops and is ignored.
        self.found, self.poll_job, self.next_seed = [], None, 0
        self.colours = ACCENT, MUTED, WARN
        label(self, "Pick a design", size=14, bold=True).pack(anchor="w", padx=16, pady=(12, 0))
        label(self, "A seed is a number that always gives the same design on this lot. "
                    "Undo brings your design back after you use one.", color=MUTED).pack(anchor="w", padx=16)

        bar = tk.Frame(self, bg=BG)
        bar.pack(fill="x", padx=16, pady=8)
        label(bar, "Start at seed").pack(side="left")
        self.first = tk.StringVar(self, str(self.record["seed"] if self.record else 1))
        self.entry = ttk.Entry(bar, textvariable=self.first, width=11)
        self.entry.pack(side="left", padx=(6, 4))
        self.entry.bind("<Return>", lambda _e: self.show())
        button(bar, "Show", self.show, pady=3).pack(side="left")
        self.more = button(bar, "Three more", self.show_more, pady=3)
        self.more.pack(side="left", padx=(8, 0))
        self.kind = tk.StringVar(self, building_type(self.study, self.record))
        if self.kind.get():
            label(bar, "Building type").pack(side="left", padx=(20, 6))
            kinds = ttk.Combobox(bar, textvariable=self.kind, values=(HOME, SHOP), state="readonly", width=15)
            kinds.pack(side="left")
            kinds.bind("<<ComboboxSelected>>", lambda _e: self.show())
        self.keep = tk.BooleanVar(self, True)
        if own_equipment(self.study, self.record):
            tk.Checkbutton(bar, text="Keep equipment I placed", variable=self.keep, command=self.show,
                           bg=BG, fg=INK, selectcolor=CARD, activebackground=BG, activeforeground=INK,
                           font=("Segoe UI", 10)).pack(side="left", padx=(20, 0))

        row = tk.Frame(self, bg=BG)
        row.pack(padx=10)
        self.blank = ImageTk.PhotoImage(Image.new("RGB", PICTURE, CARD), master=self)
        self.cards = []
        for index in range(CARDS):
            card = tk.Frame(row, bg=CARD, highlightthickness=1, highlightbackground=MUTED)
            card.grid(row=0, column=index, padx=6, sticky="n")
            picture = tk.Label(card, image=self.blank, bg=CARD, bd=0)
            picture.pack()
            wide = dict(wraplength=PICTURE[0] - 20, justify="left")
            seed = label(card, "", size=9, color=MUTED)
            heading = label(card, "", size=11, bold=True, height=1)
            text = label(card, "", size=10, height=4, **wide)
            note = label(card, "", size=9, color=WARN, height=2, **wide)
            for item in (text, note):
                item.configure(anchor="nw")
            for item in (seed, heading, text, note):
                item.pack(fill="x", padx=10)
            use = button(card, USE, lambda i=index: self.use(i), primary=True)
            use.configure(takefocus=1)
            use.bind("<Return>", lambda _e, b=use: b.invoke())
            use.pack(fill="x", padx=10, pady=(4, 10))
            self.cards.append(dict(picture=picture, seed=seed, heading=heading, text=text, note=note, use=use))

        foot = tk.Frame(self, bg=BG)
        foot.pack(fill="x", padx=16, pady=(8, 12))
        self.message = label(foot, "", color=MUTED, height=2, wraplength=800, justify="left")
        self.message.pack(side="left")
        button(foot, "Cancel", self.destroy).pack(side="right")
        self.bind("<Destroy>", self._closed, add="+")
        self.transient(lab.winfo_toplevel())
        follow_popup_rules(self, focus=self.entry)
        self.grab_set()
        self.show()

    def _closed(self, event):
        if event.widget is self:
            self.search += 1
            if self.poll_job:
                self.after_cancel(self.poll_job)
                self.poll_job = None

    def show_more(self):
        self.first.set(str(self.next_seed))
        self.show()

    def show(self):
        """Draw a new row from the seed in the box. The worker makes it, so the window stays live."""
        try:
            first = int(self.first.get())
            if not 0 <= first <= MAX_SEED:
                raise ValueError
        except ValueError:
            self.say(f"Type a whole number from 0 to {MAX_SEED:,}.", problem=True)
            return
        self.search += 1
        search = self.search
        self.found, self.drawn = [], 0
        for card in self.cards:
            card["picture"].configure(image=self.blank)
            for part in ("seed", "heading", "text", "note"):
                card[part].configure(text="")
            card["use"].configure(state="disabled", text=USE, bg=self.cget("bg"))
        self.more.configure(state="disabled")
        self.say("Drawing designs…")
        rows = find_choices(self.study, first, kind=self.kind.get(), record=self.record, keep=self.keep.get(),
                            turns=self.lab.preview_state().view_turns, stop=lambda: self.search != search)
        found = self.found
        self.job = self.lab.preview_pool.submit(lambda: found.extend(rows))
        if self.poll_job is None:
            self.poll()

    def poll(self):
        self.poll_job = None
        done = self.job.done()  # Read before the rows, so none can arrive unseen.
        for item in self.found[self.drawn:]:
            self.drawn += 1
            if isinstance(item, Choice):
                self.fill(self.cards[self.drawn - 1], item)
            else:
                self.finish(*item)
        if not done:
            self.poll_job = self.after(40, self.poll)
        elif error := self.job.exception():
            self.say(f"The designs could not be drawn. {error}", problem=True)

    def fill(self, card, choice):
        photo = ImageTk.PhotoImage(choice.picture, master=self)
        card["picture"].configure(image=photo)
        card["picture"].photo = photo
        saved = self.record is not None and choice.seed == self.record["seed"]
        card["seed"].configure(text=f"Seed {choice.seed}" + ("  ·  this design's seed" if saved else ""))
        card["heading"].configure(text=choice.heading)
        reason = self.lab.locked_edit(choice.design)
        same = choice.design == self.study
        card["text"].configure(text="This is the design you have open." if same else choice.text)
        card["note"].configure(text=reason or choice.warning)
        usable = not (same or reason)
        card["use"].configure(state="normal" if usable else "disabled", text="Open now" if same else USE,
                              bg=self.colours[0] if usable else self.cget("bg"))

    def finish(self, next_seed, refused):
        self.next_seed = next_seed
        self.more.configure(state="normal")
        shown = self.drawn - 1
        if shown < CARDS:
            reason = f" {refused[0][1]}" if refused else ""
            self.say(f"Only {count(shown, 'design')} found that fit{'s' if shown == 1 else ''} this lot.{reason}"
                     if shown else f"No design fits this lot.{reason}", problem=True)
        elif refused:
            self.say(f"Skipped seed {refused[0][0]}: {refused[0][1]}"
                     + (f" ({len(refused)} skipped in all.)" if len(refused) > 1 else ""))
        else:
            self.say("")

    def say(self, text, problem=False):
        _accent, muted, warn = self.colours
        self.message.configure(text=text, fg=warn if problem else muted)

    def use(self, index):
        choice = self.found[index]
        self.destroy()
        self.lab.accept_generated(choice.design, choice.record, choice.heading)
