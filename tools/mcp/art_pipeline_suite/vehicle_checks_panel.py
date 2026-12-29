"""Checks for one vehicle: one list (wrong, missing, passing), its sheet tags and its history.

The verdicts come from ``vehicle_workspace_panel`` and the shape problems from ``vehicle_document``; this
file only words them for an artist. The panel edits nothing. ``on_select(kind, target)`` asks its page to
show the thing concerned: ``("part", name)``, ``("point", name)`` or ``("sheet", repo path)``.
"""
from __future__ import annotations

import json
import tkinter as tk
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp.paths import repo_root

from .scrollable import ScrollableFrame
from .vehicle_families_panel import load_vehicle_family_spec
from .vehicle_workspace_panel import (
    CHECK_ORDER,
    vehicle_generation_history,
    vehicle_promotion_checks,
    vehicle_sheet_tags,
    vehicle_spec_family,
)

GROUPS = (("wrong", "Wrong"), ("missing", "Missing"), ("passes", "Passes"), ("skipped", "Not needed or not checked"))
TITLES = {
    "in_spec": "Sheet list",
    "sheets_pinned": "Sheets unchanged since review",
    "massing_qc": "Sheet layout and proportions",
    "atlas_meta": "Sheet description file",
    "engine_bound": "A sheet for every state",
    "catalog_matches_spec": "Game loads the reviewed sheets",
    "own_art": "Its own pictures",
    "off_catalog_excluded": "Study sheets stay out of the game",
    "load_visible": "Loaded picture",
    "night_read": "Night picture",
}
SHAPE_ONLY = ("This vehicle has no sprite sheets, and it needs none. The game draws it from its shape; "
              "the flat map shows a plain marker.")


@dataclass(frozen=True)
class CheckItem:
    group: str  # one of GROUPS
    title: str
    text: str = ""
    fix: str = ""
    target: tuple[str, str] | None = None
    blocks: bool = False


def _words(text: str) -> str:
    return text.replace("full/", "loaded ").replace("/", " ").replace("_", " ")


def _states(detail: str) -> str:
    """The states named in a "reuses another sheet for …" detail."""
    return _words(detail.partition(" for ")[2].partition(" — ")[0])


def _sentence(check: dict, cargo: bool) -> tuple[str, str]:
    """What is wrong or missing, and what to do about it. ``cargo``: the vehicle carries a load."""
    cid, detail = check["id"], check["detail"]
    if cid == "in_spec":
        return ("Its sprite sheets are not in the sheet list, so nobody has reviewed them.",
                "Add the vehicle and its sheets to the sheet list, or take it off the game's sheet list so the "
                "game draws it from its shape.")
    if cid == "sheets_pinned":
        return (f"A sheet is not the one that was reviewed: {detail}.",
                "Put the reviewed picture back, or make the sheets again and review them.")
    if cid == "massing_qc":
        found = _words(detail.partition(" · ")[2]).replace("grammar", "shape")
        if check["status"] == "fail":
            return (f"A sheet is not laid out correctly: {found}.",
                    "Make the sheet again at the right size, with one picture for each direction.")
        return (f"A sheet may not match the shape: {found}.",
                "Compare it with the shape and make it again if the vehicle looks stretched.")
    if cid == "atlas_meta":
        return ("The file that describes the sheets is damaged or incomplete.",
                "Make the sheets again so the file is written anew.")
    if cid == "engine_bound":
        return ("The game's sheet list does not name a picture for every state of this vehicle.",
                "Add its sheets to the game's sheet list.")
    if cid == "catalog_matches_spec":
        return (f"The game loads another picture than the reviewed one for: {_words(detail)}.",
                "Install the reviewed sheets again.")
    if cid == "own_art":
        other = _words(detail.removeprefix("Borrows ").partition(" sheets")[0])
        return (f"It borrows the sheets of {other}, so in play it looks like another vehicle.",
                "Make its own sheets, or take it off the game's sheet list so the game draws it from its shape.")
    if cid == "off_catalog_excluded":
        return (f"The game loads a sheet meant for study only: {detail}.",
                "Point the game's sheet list back at the reviewed sheet.")
    if cid == "load_visible":
        unseen = " Players cannot see the cargo." if cargo else ""
        return f"No picture of its own for: {_states(detail)}.{unseen}", "Make a loaded sheet."
    return (f"No picture of its own for: {_states(detail)}. It shows no lights at night.", "Make a night sheet.")


def _check_item(check: dict, promotion: dict, cargo: bool) -> CheckItem:
    cid, status = check["id"], check["status"]
    title = TITLES[cid]
    if promotion.get("shape_only"):
        if cid == "in_spec":
            return CheckItem("passes", "Drawn from its shape", SHAPE_ONLY)
        return CheckItem("skipped", title, "Not needed without sprite sheets.")
    if status == "pass":
        return CheckItem("passes", title)
    if status == "skip":
        return CheckItem("skipped", title, "Waits for the sheet list.")
    text, fix = _sentence(check, cargo)
    target = ("sheet", check["sheet"]) if check.get("sheet") else None
    return CheckItem("wrong" if status == "fail" else "missing", title, text, fix, target, status == "fail")


def _shape_items(document: vd.VehicleDocument) -> list[CheckItem]:
    data = document.value
    points = {s.get("name") for s in data.get("sockets", ())}
    out = []
    for problem in document.problems():
        row, target = problem.row, None
        fix = "Correct it under Whole vehicle."
        if row in vd.PARTS and data.get(row):
            target, fix = ("part", row), f"Open the {vd.label(row).lower()} and change its size or position."
        elif row in vd.PARTS:
            fix = f"Add the {vd.label(row).lower()} under Part."
        elif row in points:
            target, fix = ("point", row), f"Move the attach point {vd.label(row).lower()}."
        elif row == "livery":
            fix = "Correct it under Colours."
        elif "attach point" in problem.text:
            fix = "Add the point to the vehicle's file; this page cannot add attach points yet."
        out.append(CheckItem("wrong", "Shape", problem.text, fix, target, problem.blocks))
    return out or [CheckItem("passes", "Shape")]


def vehicle_sheet_rows(family_id: str, *, repo: Path | None = None) -> list[tuple[str, list[tuple[str, str]], str]]:
    """``(title, tag words with their meaning, repo path)`` for each sheet in the sheet list."""
    fam = vehicle_spec_family(family_id, load_vehicle_family_spec(repo=repo))
    return [(sheet["variant"].replace("_", " ").capitalize(), vehicle_sheet_tags(sheet), sheet["path"])
            for sheet in (fam or {}).get("sheets", ())]


def _draft_only(document) -> bool:
    return document is not None and not document.path.is_file()


def _no_sheets_yet(family_id: str) -> dict:
    """A copy that exists only as a draft has no sheets to check."""
    checks = [dict(id=cid, status="pass" if cid == "in_spec" else "skip", detail="") for cid in CHECK_ORDER]
    return {"family_id": family_id, "verdict": "Promoted", "checks": checks, "shape_only": True}


def mark(item: CheckItem) -> str:
    """Mark and word. Only a shape fault stops Publish."""
    if item.blocks and item.title == "Shape":
        return "\u2716 Blocks"
    return "\u25b2 Look at" if item.group in ("wrong", "missing") else "\u25cf Fine"


def vehicle_check_list(family_id: str, *, document: vd.VehicleDocument | None = None,
                       promotion: dict | None = None, repo: Path | None = None) -> dict:
    """One vehicle's checks: ``{verdict, items}``, items ordered wrong, missing, passing, skipped.

    Pass the page's ``document`` to check unsaved edits, and ``promotion`` to reuse an earlier sheet check.
    """
    root = repo or repo_root()
    items: list[CheckItem] = []
    try:
        if document is None and (vd.grammar_dir() / f"{family_id}.ron").is_file():
            document = vd.VehicleDocument.open(family_id)
        if document is None:
            items.append(CheckItem("missing", "Shape", "It has no shape file, so the 3D view cannot draw it.",
                                   "Give it a shape on the Vehicles page."))
        else:
            items += _shape_items(document)
    except (OSError, ValueError, KeyError, TypeError, IndexError) as err:
        items.append(CheckItem("wrong", "Shape", f"The shape cannot be checked: {err}",
                               "Correct the vehicle's file or discard its draft.", blocks=True))
    try:
        promotion = promotion or vehicle_promotion_checks(family_id, repo=root)
        if _draft_only(document) and vehicle_spec_family(family_id, load_vehicle_family_spec(repo=root)) is None:
            promotion = _no_sheets_yet(family_id)
        cargo = bool(document) and "cargo" in document.value.get("state_rules", {}).get("full", {}).get("parts", ())
        items += [_check_item(check, promotion, cargo) for check in promotion["checks"]]
    except (OSError, ValueError, KeyError, TypeError) as err:
        items.append(CheckItem("wrong", "Sheets", f"The sheets cannot be checked: {err}",
                               "Correct the file named, then check again.", blocks=True))
    order = [group for group, _ in GROUPS]
    items.sort(key=lambda item: (order.index(item.group), not item.blocks))
    if any(item.blocks for item in items):
        verdict = "Blocked"
    elif any(item.group in ("wrong", "missing") for item in items):
        verdict = "Ready, with gaps"
    else:
        verdict = "Ready"
    return {"family_id": family_id, "verdict": verdict, "items": items, "promotion": promotion}


class VehicleChecksPanel(tk.Frame):
    """The check list, sheet tags and history of the open vehicle. ``show`` it after every change."""

    def __init__(self, parent, *, on_select: Callable[[str, str], None] | None = None) -> None:
        from . import design_lab as ui

        super().__init__(parent, bg=ui.CARD)
        self.ui, self.on_select = ui, on_select
        self.result: dict | None = None
        self.family, self.document, self._key, self._promotion = None, None, None, None
        self.roles: list[CheckItem] = []
        self.buttons: list[tk.Button] = []
        self._wrapped: list[tk.Label] = []

        head = tk.Frame(self, bg=ui.CARD, padx=10, pady=6)
        head.pack(fill="x")
        self.verdict = ui.label(head, "", size=13, bold=True)
        self.verdict.pack(side="left")
        self.again = self._button(head, "Check again", lambda: self.show(self.family, self.document, reload=True))
        self.again.pack(side="right")

        scroll = ScrollableFrame(self)
        scroll.pack(fill="both", expand=True)
        self.view = scroll._canvas
        self.view.configure(bg=ui.CARD, takefocus=1, highlightthickness=1, highlightbackground=ui.CARD,
                            highlightcolor=ui.ACCENT)
        for key, amount, what in (("<Up>", -1, "units"), ("<Down>", 1, "units"),
                                  ("<Prior>", -1, "pages"), ("<Next>", 1, "pages")):
            self.view.bind(key, lambda _e, a=amount, w=what: self.view.yview_scroll(a, w))
        self.body = tk.Frame(scroll.interior, bg=ui.CARD, padx=10, pady=4)
        self.body.pack(fill="both", expand=True)
        self.body.bind("<Configure>", lambda _e: self._wrap())

    def show(self, family: str | None, document: vd.VehicleDocument | None = None, *, reload: bool = False,
             roles: list[CheckItem] | None = None) -> None:
        """Show one vehicle. Sheets are read once per vehicle; ``reload`` reads them again."""
        if not family:
            return
        roles = list(roles or ())
        published = bool(document) and document.path.is_file()
        key = (family, json.dumps(document.value) if document else None, published, tuple(roles))
        if key == self._key and not reload:
            self.document = document
            return
        if reload or family != self.family:
            self._promotion = None
        had_focus = self.focus_get() in self.buttons[1:]
        self.family, self.document, self._key, self.roles = family, document, key, roles
        self.result = vehicle_check_list(family, document=document, promotion=self._promotion)
        self._promotion = self.result["promotion"]
        self._build()
        if had_focus:
            self.again.focus_set()

    def _build(self) -> None:
        ui = self.ui
        for child in self.body.winfo_children():
            child.destroy()
        self.buttons, self._wrapped = [self.again], []
        verdict, items = self.result["verdict"], self.result["items"]
        try:
            sheet_names = {path: title.lower() for title, _tags, path in vehicle_sheet_rows(self.family)}
        except (OSError, ValueError, KeyError, TypeError):
            sheet_names = {}
        self.verdict.configure(text=verdict, fg=ui.WARN if verdict == "Blocked" else ui.INK)
        shape = [item for item in items if item.title == "Shape"]
        sheets = [item for item in items if item.title != "Shape"]
        for heading, own in (("Shape", shape), ("Sheets", sheets), ("Role", self.roles)):
            if not own:
                continue
            self._heading(f"{heading} ({len(own)})")
            for item in own:
                word = mark(item)
                self._text(f"{word} · {item.title}", bold=True, color=ui.INK if word.endswith("Fine") else ui.WARN)
                if item.text:
                    self._text(item.text, color=ui.MUTED if item.group == "skipped" else ui.INK)
                if item.fix:
                    self._text(f"What to do: {item.fix}", color=ui.MUTED)
                if item.target and self.on_select:
                    kind, target = item.target
                    name = (f"{sheet_names.get(target, '')} sheet".strip() if kind == "sheet"
                            else "role" if kind == "role" else vd.label(target).lower())
                    title = f"Show me: {name}"
                    self._jump(title, kind, target)
        self._build_sheets()
        self._heading("History")
        try:
            lines = vehicle_generation_history(self.family, plain=True)
            if _draft_only(self.document):
                lines = ["Shape: not published yet", *lines[1:]]
        except (OSError, ValueError, KeyError, TypeError) as err:
            lines = [f"The history cannot be read: {err}"]
        for line in lines:
            self._text(line, color=ui.MUTED)
        self._wrap()

    def _build_sheets(self) -> None:
        try:
            rows = vehicle_sheet_rows(self.family)
        except (OSError, ValueError, KeyError, TypeError):
            return  # The check list already names the unreadable file.
        if not rows:
            return
        self._heading("Sheet tags")
        meanings = {}
        for title, tags, path in rows:
            meanings.update(tags)
            self._text(f"{title}: {' / '.join(word for word, _ in tags)}")
            if self.on_select:
                self._jump(f"Show {title.lower()} sheet", "sheet", path)
        self._heading("What the words mean")
        for word, meaning in meanings.items():
            self._text(f"{word}: {meaning}", color=self.ui.MUTED)

    def _heading(self, text: str) -> None:
        self.ui.label(self.body, text, size=11, bold=True, color=self.ui.INK).pack(fill="x", pady=(10, 2))

    def _text(self, text: str, *, color=None, bold=False) -> None:
        line = self.ui.label(self.body, text, size=9, bold=bold, color=color or self.ui.INK, justify="left",
                             wraplength=280)
        line.pack(fill="x")
        self._wrapped.append(line)

    def _wrap(self) -> None:
        width = self.body.winfo_width() - 24
        if width > 100:
            for line in self._wrapped:
                if int(line.cget("wraplength")) != width:
                    line.configure(wraplength=width)

    def _button(self, parent, title: str, action) -> tk.Button:
        button = self.ui.button(parent, title, action, pady=2)
        button.configure(takefocus=1, highlightthickness=2)
        button.bind("<Return>", lambda _e: button.invoke())
        return button

    def _jump(self, title: str, kind: str, target: str) -> None:
        button = self._button(self.body, title, lambda: self.on_select(kind, target))
        button.pack(anchor="w", pady=(2, 4))
        button.bind("<FocusIn>", lambda _e: self._reveal(button))
        self.buttons.append(button)

    def _reveal(self, widget: tk.Widget) -> None:
        """Scroll so a button reached by keyboard is on screen."""
        total = max(1, self.body.winfo_height())
        top = widget.winfo_rooty() - self.body.winfo_rooty()
        first, last = self.view.yview()
        if top < first * total or top + widget.winfo_height() > last * total:
            self.view.yview_moveto(max(0, top - 40) / total)
