"""One layer list for Studio pages: rows that fold, hide, lock and show alone.

The caller owns the work and gives the list its rows. Show, lock, show alone and folding are view
state (``LayerView``): kept by the caller between visits, never written into the work.
"""
from __future__ import annotations

from dataclasses import dataclass, field
from difflib import SequenceMatcher
import json
import tkinter as tk
from tkinter import font as tkfont, ttk

from .aps_tooltips import _Tooltip

COLUMNS = (("show", "Show"), ("lock", "Lock"), ("only", "Only"))
CELL_WORDS = {"show": ("● on", "◌ off", "○ off"), "lock": ("■ yes", "▣ yes", "□ no"), "only": ("◆ yes",)}
KEYS_HINT = "H show  ·  L lock  ·  S show alone"


@dataclass(frozen=True)
class Row:
    """One row. A parent must come before its children; depth indents and folds.

    ``show``, ``lock`` and ``only`` say which toggles the row offers. A column no row offers is left out.
    """

    key: str
    label: str
    parent: str | None = None
    colour: str | None = None
    mark: str = ""
    show: bool = True
    lock: bool = True
    only: bool = True

    @property
    def toggles(self) -> bool:
        return self.show or self.lock or self.only


@dataclass
class LayerView:
    """What is hidden, locked, shown alone and folded."""

    hidden: set = field(default_factory=set)
    locked: set = field(default_factory=set)
    folded: set = field(default_factory=set)
    alone: str | None = None

    def prune(self, keys) -> None:
        keys = set(keys)
        self.hidden &= keys
        self.locked &= keys
        self.folded &= keys
        if self.alone not in keys:
            self.alone = None


class RowKeys:
    """Stable keys for rows that are only known by position, so view state follows its row."""

    def __init__(self):
        self._seen: dict[str, tuple[list[str], list[str]]] = {}
        self._next = 0

    def keys(self, scope: str, rows: list) -> list[str]:
        """Call after every edit. Same count: rows were edited in place. Otherwise match by content."""
        new = [json.dumps(row, sort_keys=True, default=str) for row in rows]
        old, keys = self._seen.get(scope, ([], []))
        if new != old:
            if len(new) == len(old):
                out = list(keys)
            else:
                out = [None] * len(new)
                for tag, i1, i2, j1, j2 in SequenceMatcher(None, old, new, autojunk=False).get_opcodes():
                    if tag in ("equal", "replace"):
                        for i, j in zip(range(i1, i2), range(j1, j2)):
                            out[j] = keys[i]
                for j, key in enumerate(out):
                    if key is None:
                        self._next += 1
                        out[j] = f"{scope}#{self._next}"
            self._seen[scope] = (new, out)
            keys = out
        return list(keys)


class LayerList(tk.Frame):
    """A tree with Show, Lock and Only columns.

    ``on_select(key)`` follows the user's choice; ``on_visibility()`` and ``on_lock()`` follow a change.
    ``on_reorder(key, step)`` and ``on_rename(key, text)`` are optional; their keys and menu entries
    exist only when given.
    """

    def __init__(self, parent, ui, view: LayerView | None = None, *, on_select=None, on_visibility=None,
                 on_lock=None, on_reorder=None, on_rename=None, height=12, width=150):
        super().__init__(parent, bg=ui.BG)
        self.ui, self.view = ui, LayerView() if view is None else view
        self.on_select, self.on_visibility, self.on_lock = on_select, on_visibility, on_lock
        self.on_reorder, self.on_rename = on_reorder, on_rename
        self.rows: dict[str, Row] = {}
        self.selected: str | None = None
        self.editor = None
        self._shown: dict[str, tuple] = {}
        self._swatches: dict[str, tk.PhotoImage] = {}

        self._font = tkfont.Font(self, family="Segoe UI", size=10)
        self._tipped: str | None = None
        line = self._font.metrics("linespace")
        style = ttk.Style(self)
        # The system themes keep a white field and heading; clam's elements take our colours.
        if "Layers.field" not in style.element_names():
            style.element_create("Layers.field", "from", "clam", "Treeview.field")
            style.element_create("Layers.cell", "from", "clam", "Treeheading.cell")
        style.layout("Layers.Treeview", [("Layers.field", {"sticky": "nswe", "children": [
            ("Treeview.padding", {"sticky": "nswe", "children": [("Treeview.treearea", {"sticky": "nswe"})]})]})])
        style.layout("Layers.Treeview.Heading", [("Layers.cell", {"sticky": "nswe", "children": [
            ("Treeheading.text", {"sticky": "we"})]})])
        style.configure("Layers.Treeview.Heading", background=ui.ACTIVE, foreground=ui.INK)
        style.configure("Layers.Treeview", background=ui.CARD, fieldbackground=ui.CARD, foreground=ui.INK,
                        rowheight=line + 6, borderwidth=0, font=("Segoe UI", 10))
        style.map("Layers.Treeview", background=[("selected", ui.ACCENT)], foreground=[("selected", ui.BG)])

        self.status = ui.label(self, "", size=9, color=ui.MUTED, justify="left", wraplength=width + 130)
        self.status.pack(side="bottom", fill="x")
        ui.label(self, KEYS_HINT, size=8, color=ui.MUTED).pack(side="bottom", fill="x")
        self.box = tk.Frame(self, bg=ui.CARD, highlightthickness=2, highlightbackground=ui.BG,
                            highlightcolor=ui.ACCENT)
        self.box.pack(fill="both", expand=True)
        self.tree = ttk.Treeview(self.box, style="Layers.Treeview", columns=[c for c, _ in COLUMNS],
                                 height=height, selectmode="browse", takefocus=True)
        scroll = ttk.Scrollbar(self.box, command=self.tree.yview)
        self.tree.configure(yscrollcommand=scroll.set)
        self.tree.heading("#0", text="Layer", anchor="w")
        self.tree.column("#0", width=width, minwidth=90, stretch=True)
        heading = tkfont.nametofont("TkHeadingFont", root=self)
        for name, title in COLUMNS:
            self.tree.heading(name, text=title)
            # Wide enough for the words at this text size, not a fixed count of pixels.
            need = max(heading.measure(title), *(self._font.measure(word) for word in CELL_WORDS[name])) + 12
            self.tree.column(name, width=max(44, need), minwidth=40, stretch=False, anchor="center")
        scroll.pack(side="right", fill="y")
        self.tree.pack(side="left", fill="both", expand=True)
        self.tree.tag_configure("off", foreground=ui.MUTED)

        self.tip = ("Arrows move; Right opens a group, Left closes it.\n"
                    "H show or hide.  L lock or unlock.  S show alone, again to show all.")
        if on_rename:
            self.tip += "\nF2 rename."
        if on_reorder:
            self.tip += "\nAlt+Up and Alt+Down move the row."
        bind = self.tree.bind
        bind("<Enter>", lambda _e: self._show_tip(self.tip))
        bind("<Motion>", self._hover, add="+")
        for event in ("<Leave>", "<ButtonPress>", "<Destroy>"):
            bind(event, lambda _e: self._show_tip(None), add="+")
        bind("<FocusIn>", self._focus_in)
        bind("<FocusOut>", lambda _e: self.box.configure(highlightbackground=ui.BG))
        bind("<<TreeviewSelect>>", self._picked)
        bind("<<TreeviewOpen>>", lambda _e: self.after_idle(self._read_folds))
        bind("<<TreeviewClose>>", lambda _e: self.after_idle(self._read_folds))
        bind("<Button-1>", self._click, add="+")
        bind("<Button-3>", self._menu)
        bind("<Left>", lambda _e: self._arrow(False))
        bind("<Right>", lambda _e: self._arrow(True))
        for letter, action in (("h", self.toggle_show), ("l", self.toggle_lock), ("s", self.toggle_alone)):
            for key in (letter, letter.upper()):
                bind(f"<KeyPress-{key}>", lambda e, run=action: self._letter(e, run))
        if on_rename:
            bind("<F2>", lambda _e: self.start_rename())
            bind("<Double-Button-1>", self._double)
        if on_reorder:
            bind("<Alt-Up>", lambda _e: self._reorder(-1))
            bind("<Alt-Down>", lambda _e: self._reorder(1))

    # ---- names that do not fit -------------------------------------------------------------

    def cut_off(self, key: str) -> bool:
        """Whether the row's name is wider than the name column can show."""
        row = self.rows[key]
        indent = int(ttk.Style(self).lookup(str(self.tree.cget("style")), "indent") or 20)
        used = indent * len(self._chain(key)) + (14 if row.colour else 0)
        text = f"{row.mark} {row.label}" if row.mark else row.label
        return used + self._font.measure(text) + 4 > int(self.tree.column("#0", "width"))

    def _show_tip(self, text: str | None) -> None:
        self._tipped = text
        if text is None:
            _Tooltip.hide()
        else:
            _Tooltip.show_for(self.tree, text)

    def _hover(self, event) -> None:
        """Over a cut-off name the tooltip is the whole name; anywhere else it is the key help."""
        key = self.tree.identify_row(event.y)
        over = key in self.rows and self.tree.identify_column(event.x) == "#0" and self.cut_off(key)
        text = self.rows[key].label.strip() if over else self.tip
        if text != self._tipped:
            self._show_tip(text)

    # ---- rows ----------------------------------------------------------------------------

    def set_rows(self, rows, selected: str | None = None) -> None:
        """Replace the rows. State of rows that are gone is dropped."""
        self._read_folds()
        top = self.tree.yview()[0]
        rows = {row.key: row for row in rows}
        self.tree.delete(*self.tree.get_children())
        self.rows, self._shown = rows, {}
        offered = [c for c, _ in COLUMNS if any(getattr(row, c) for row in rows.values())]
        self.tree.configure(displaycolumns=offered)
        self.view.prune(rows)
        parents = {row.parent for row in rows.values()}
        for row in rows.values():
            text = f"{row.mark} {row.label}" if row.mark else row.label
            options = {"image": self._swatch(row.colour)} if row.colour else {}
            self.tree.insert(row.parent or "", "end", iid=row.key, text=text,
                             open=row.key in parents and row.key not in self.view.folded, **options)
        self.selected = None
        self.tree.yview_moveto(top)
        self.select(selected) if selected in rows else self._paint()

    def select(self, key: str) -> None:
        """Highlight a row without calling ``on_select``."""
        self.selected = key
        for parent in self._chain(key)[1:]:
            self.tree.item(parent, open=True)
            self.view.folded.discard(parent)
        self.tree.selection_set(key)
        self.tree.focus(key)
        self.tree.see(key)
        self._paint()

    def _swatch(self, colour):
        if colour not in self._swatches:
            image = tk.PhotoImage(master=self, width=14, height=10)
            image.put(colour, to=(0, 0, 10, 10))
            self._swatches[colour] = image
        return self._swatches[colour]

    def _chain(self, key):
        """The row and its parents, nearest first."""
        out = []
        while key in self.rows:
            out.append(key)
            key = self.rows[key].parent
        return out

    # ---- state ---------------------------------------------------------------------------

    def hidden(self, key: str) -> bool:
        chain, alone = self._chain(key), self.view.alone
        if alone is not None:
            if alone not in chain:
                return True
            chain = chain[:chain.index(alone)]  # show alone wins over its own and its parents' hiding
        return any(k in self.view.hidden for k in chain)

    def locked(self, key: str) -> bool:
        return any(k in self.view.locked for k in self._chain(key))

    def _label(self, key):
        return self.rows[key].label

    def lock_reason(self, key: str) -> str:
        """Why the row cannot be moved or removed, or an empty string."""
        for k in self._chain(key):
            if k in self.view.locked:
                which = self._label(k) if k == key else f"its group {self._label(k)}"
                return f"Locked: {which} is locked. Press L on it in the list to unlock."
        return ""

    def state_text(self, key: str) -> str:
        """The row's state in words."""
        if key not in self.rows or not self.rows[key].toggles:
            return ""
        row, chain, words = self.rows[key], self._chain(key), []
        if self.view.alone is not None:
            shown = "shown" if not self.hidden(key) else "hidden"
            shown += f" (showing only {self._label(self.view.alone)})"
        elif key in self.view.hidden:
            shown = "hidden"
        else:
            parent = next((k for k in chain[1:] if k in self.view.hidden), None)
            shown = f"hidden with {self._label(parent)}" if parent else "shown"
        if row.show or row.only:
            words.append(shown)
        if key in self.view.locked:
            lock = "locked"
        else:
            parent = next((k for k in chain[1:] if k in self.view.locked), None)
            lock = f"locked with {self._label(parent)}" if parent else "not locked"
        if row.lock:
            words.append(lock)
        return f"{' '.join(row.label.split())}: {', '.join(words)}."

    def _cells(self, key):
        if not self.hidden(key):
            show = "● on"
        elif self.view.alone is None and key not in self.view.hidden:
            show = "◌ off"
        else:
            show = "○ off"
        lock = "■ yes" if key in self.view.locked else "▣ yes" if self.locked(key) else "□ no"
        only = "◆ yes" if self.view.alone == key else "·"
        row = self.rows[key]
        return show if row.show else "", lock if row.lock else "", only if row.only else ""

    def _paint(self):
        for key, row in self.rows.items():
            cells = self._cells(key)
            tags = ("off",) if row.toggles and key != self.selected and self.hidden(key) else ()
            if self._shown.get(key) != (cells, tags):
                self.tree.item(key, values=cells, tags=tags)
                self._shown[key] = (cells, tags)
        said = self.state_text(self.selected) if self.selected else ""
        if not said and self.selected in self.rows and self.cut_off(self.selected):
            said = self.rows[self.selected].label.strip()  # the keyboard's way to the whole name
        self.status.configure(text=said)

    def _offered(self, key, column):
        key = self.selected if key is None else key
        return key if key in self.rows and getattr(self.rows[key], column) else None

    def toggle_show(self, key: str | None = None) -> None:
        if (key := self._offered(key, "show")) is None:
            return
        if self.view.alone is not None and self.view.alone not in self._chain(key)[1:]:
            # Show alone decides this row, so end it and flip what the user sees.
            hide = not self.hidden(key)
            self.view.alone = None
            (self.view.hidden.add if hide else self.view.hidden.discard)(key)
        else:
            self.view.hidden ^= {key}
        self._changed(self.on_visibility)

    def toggle_lock(self, key: str | None = None) -> None:
        if (key := self._offered(key, "lock")) is None:
            return
        self.view.locked ^= {key}
        self._changed(self.on_lock)

    def toggle_alone(self, key: str | None = None) -> None:
        if (key := self._offered(key, "only")) is None:
            return
        self.view.alone = None if self.view.alone == key else key
        self._changed(self.on_visibility)

    def _changed(self, signal):
        self._paint()
        if signal:
            signal()

    # ---- mouse and keyboard --------------------------------------------------------------

    def _focus_in(self, _event):
        self.box.configure(highlightbackground=self.ui.ACCENT)
        if self.selected:
            self.tree.focus(self.selected)

    def _picked(self, _event=None):
        picked = self.tree.selection()
        if picked and picked[0] != self.selected:
            self.selected = picked[0]
            self._paint()
            if self.on_select:
                self.on_select(self.selected)

    def _letter(self, event, run):
        if not event.state & 0x4:  # leave Ctrl shortcuts alone
            run()
            return "break"
        return None

    def _arrow(self, right):
        key = self.selected
        if key not in self.rows:
            return "break"
        children = self.tree.get_children(key)
        opened = bool(children) and bool(self.tree.tk.getboolean(self.tree.item(key, "open")))
        if right and children and not opened:
            self.tree.item(key, open=True)
            self.view.folded.discard(key)
        elif not right and opened:
            self.tree.item(key, open=False)
            self.view.folded.add(key)
        elif target := (children[0] if right and children else None if right else self.rows[key].parent):
            self.select(target)
            if self.on_select:
                self.on_select(target)
        return "break"

    def _read_folds(self):
        if not self.winfo_exists():
            return
        for key in self.rows:
            if self.tree.exists(key) and self.tree.get_children(key):
                if self.tree.tk.getboolean(self.tree.item(key, "open")):
                    self.view.folded.discard(key)
                else:
                    self.view.folded.add(key)

    def _click(self, event):
        if self.tree.identify_region(event.x, event.y) != "cell":
            return None
        key, column = self.tree.identify_row(event.y), self.tree.identify_column(event.x)
        actions = {"show": self.toggle_show, "lock": self.toggle_lock, "only": self.toggle_alone}
        name = self.tree.column(column, "id") if column not in ("", "#0") else None
        if key and name in actions:
            actions[name](key)
            return "break"  # a toggle does not change the selection
        return None

    def _double(self, event):
        if self.tree.identify_column(event.x) == "#0" and self.tree.identify_region(event.x, event.y) == "tree":
            self.start_rename(self.tree.identify_row(event.y))
            return "break"
        return None

    def menu_for(self, key: str) -> tk.Menu:
        menu = tk.Menu(self, tearoff=False)
        row = self.rows[key]
        if row.show:
            menu.add_command(label="Show" if key in self.view.hidden else "Hide", accelerator="H",
                             command=lambda: self.toggle_show(key))
        if row.lock:
            menu.add_command(label="Unlock" if key in self.view.locked else "Lock", accelerator="L",
                             command=lambda: self.toggle_lock(key))
        if row.only:
            menu.add_command(label="Show all" if self.view.alone == key else "Show alone", accelerator="S",
                             command=lambda: self.toggle_alone(key))
        if self.on_rename:
            menu.add_command(label="Rename", accelerator="F2", command=lambda: self.start_rename(key))
        if self.on_reorder:
            for title, step in (("Move up", -1), ("Move down", 1)):
                menu.add_command(label=title, command=lambda s=step: self.on_reorder(key, s))
        return menu

    def _menu(self, event):
        key = self.tree.identify_row(event.y)
        if key:
            menu = self.menu_for(key)
            if menu.index("end") is not None:
                menu.tk_popup(event.x_root, event.y_root)

    def _reorder(self, step):
        if self.selected in self.rows:
            self.on_reorder(self.selected, step)
        return "break"

    def start_rename(self, key: str | None = None):
        key = key or self.selected
        if not self.on_rename or key not in self.rows:
            return "break"
        self.tree.see(key)
        box = self.tree.bbox(key, "#0") or (0, 0, int(self.tree.column("#0", "width")), 22)
        entry = self.editor = ttk.Entry(self.tree)
        entry.insert(0, self.rows[key].label)
        entry.select_range(0, "end")
        entry.place(x=box[0], y=box[1], width=box[2], height=box[3])

        def close(save):
            if self.editor is not entry:
                return "break"
            text, self.editor = entry.get().strip(), None
            entry.destroy()
            self.tree.focus_set()
            if save and text and text != self.rows[key].label:
                self.on_rename(key, text)
            return "break"

        entry.bind("<Return>", lambda _e: close(True))
        entry.bind("<Escape>", lambda _e: close(False))
        entry.bind("<FocusOut>", lambda _e: close(False))
        entry.focus_set()
        return "break"
