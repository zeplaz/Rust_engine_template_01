"""The Vehicles page's files: state line, the one highlighted button, Publish, drafts, copy and banners.

A mixin of ``vehicle_editor.VehiclePage``. Publish writes the vehicle first, then its role.
"""
from __future__ import annotations

import json
import os
import tkinter as tk
from tkinter import messagebox

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_roles as vr

NOT_A_ROLE_FILE = (OSError, ValueError, KeyError, TypeError)


def publish_role(doc: vr.RoleDocument, family: str, *, replace_newer: bool) -> None:
    """Publish only the roles handed to ``family``. Other vehicles' changes stay as the roles' draft."""
    everything = dict(doc.value)
    doc.value = {r: f for r, f in everything.items() if f == family}
    others = {r: f for r, f in everything.items() if f != family}
    try:
        doc.publish(replace_newer=replace_newer)
    except (OSError, ValueError):
        doc.value = everything
        raise
    if others:
        doc.value = others
        doc.save_draft()


def drop_roles(doc: vr.RoleDocument, family: str) -> None:
    def mutate(changes):
        for role in [r for r, f in changes.items() if f == family]:
            del changes[role]
    if doc.change(mutate) and vr.draft_path().is_file():
        doc.save_draft()


class Publishing:
    def open_roles(self):
        """The role file, read once per visit to the lab. None with the reason when it cannot be read."""
        if getattr(self.lab, "role_doc", None) is None:
            try:
                self.lab.role_doc = vr.RoleDocument.open()
                self.role_error = ""
            except NOT_A_ROLE_FILE as err:
                self.role_error = str(err)
        return getattr(self.lab, "role_doc", None)

    def role_changes(self) -> list[tuple[str, str, str]]:
        doc = self.role_doc
        return [row for row in doc.changes() if row[2] == self.family] if doc else []

    def pending_changes(self) -> list[str]:
        from .vehicle_editor import names

        out = self.doc.changes() if self.doc else []
        return out + [f"{vr.role_label(r)}: {names(old)} → {names(new)}" for r, old, new in self.role_changes()]

    def used_as(self) -> str:
        if not self.role_doc:
            return "Roles cannot be read"
        held = self.role_doc.held_by(self.family)
        return f"Used as: {', '.join(vr.role_label(r) for r in held)}" if held else "Not used in the game"

    # ---- header --------------------------------------------------------------------------

    def refresh_header(self):
        from .vehicle_editor import names

        doc, roles = self.doc, self.role_doc
        changes = self.pending_changes() if doc else []
        if doc is None:
            state = "Cannot be read"
        else:
            if doc.new_file and not doc.path.is_file():
                state = "Draft · a new copy the game does not have"
            elif changes:
                state = f"Draft · {len(changes)} change{'' if len(changes) == 1 else 's'} the game does not have"
            else:
                state = "Same as the game · nothing to publish"
            state += " · not saved" if doc.dirty or (roles and roles.dirty) else ""
        self.title.configure(text=names(self.family))
        self.state_line.configure(text=f"{state}  ·  {self.used_as()}", fg=self.ui.WARN if changes else self.ui.MUTED)
        on = lambda ok: "normal" if ok else "disabled"
        for name, ok in (("Publish to game…", changes), ("Save draft", doc and (doc.dirty or (roles and roles.dirty))),
                         ("Discard changes…", doc and (doc.dirty or doc.from_draft)),
                         ("Undo", doc and doc.can_undo), ("Redo", doc and doc.can_redo)):
            self.buttons[name].configure(state=on(ok))
        self.copy_button.configure(state=on(doc))
        self.highlight()

    def problems(self) -> list[vd.Problem]:
        """The document's problems, worked out once for each version of the vehicle."""
        if self.doc is None:
            return []
        key = (self.family, json.dumps(self.doc.value))
        if self._problems[0] != key:
            self._problems = (key, self.doc.problems())
        return self._problems[1]

    def blocking(self) -> list[str]:
        return [p.text for p in self.problems() if p.blocks]

    def highlight(self):
        """Exactly one button stands out: the next thing to do."""
        ui, doc = self.ui, self.doc
        publish = self.buttons["Publish to game…"]
        give = self.role_panel.buttons["give"] if self.role_panel else None
        choices = [publish, self.copy_button, self.view_buttons["Role"], *([give] if give else [])]
        changes = self.pending_changes() if doc else []
        held = self.role_doc.held_by(self.family) if self.role_doc else []
        label, chosen = "Publish…", None
        if doc is None:
            chosen = None
        elif self.failed:
            label, chosen = "Try again", publish
        elif (self.view.get() == "Role" and give and str(give.cget("state")) == "normal"
              and not (held and changes)):
            chosen = give
        elif changes and self.blocking():
            label, chosen = "Show what blocks", publish
        elif changes:
            chosen = publish
        elif held or not self.role_doc:
            chosen = self.copy_button
        else:
            chosen = self.view_buttons["Role"]
        publish.configure(text=label)
        for button in choices:
            first = button is chosen
            button.configure(bg=ui.ACCENT if first else ui.CARD, fg=ui.BG if first else ui.INK,
                             activebackground=ui.ACCENT_PRESSED if first else ui.CARD_PRESSED,
                             activeforeground=ui.BG if first else ui.INK,
                             font=("Segoe UI", 10, "bold" if first else "normal"))
        for value, button in self.view_buttons.items():
            on = value == self.view.get()
            button.configure(font=("Segoe UI", 10, "bold underline" if on else "bold" if button is chosen else "normal"))
        self.primary = chosen

    def press_publish(self):
        if self.doc and not self.failed and self.blocking():
            self.show_blocks()
        else:
            self.publish()

    def show_blocks(self):
        self.go("Check")
        self.count_checks()
        if len(self.checks.buttons) > 1:
            self.checks.buttons[1].focus_set()

    # ---- files ---------------------------------------------------------------------------

    def save_draft(self):
        if not (self.doc and self.flush()):
            return

        def save():
            if self.doc.dirty:
                self.doc.save_draft()
            if self.role_doc and self.role_doc.dirty:
                self.role_doc.save_draft()
            self.lab.search_box.changed()
        self.apply(save)

    def discard(self):
        from .vehicle_editor import names

        if self.doc is None:
            return
        new = self.doc.new_file and not self.doc.path.is_file()
        text = (f"{names(self.family)} was never published. Discarding deletes it and this cannot be undone."
                if new else f"Go back to the game's version of {names(self.family)}? The draft is deleted and "
                "this cannot be undone.")
        if not messagebox.askyesno("Discard changes", text, default="no", parent=self):
            return
        self.pending.clear()
        try:
            back = self.doc.discard_draft()
            if self.role_doc:
                drop_roles(self.role_doc, self.family)
        except (OSError, ValueError) as err:
            self.message.configure(text=str(err))
            return
        self.failed = ""
        if back is None:
            gone = self.family
            self.docs.pop(gone, None)
            self.lab.vehicle_views.pop(gone, None)
            self.families = vd.families()
            last = self.lab.vehicle_previous
            self.open(last if last in self.families else self.families[0])
            self.listing.focus_set() if self.listing.winfo_ismapped() else self.picker.focus_set()
        else:
            self.docs[self.family] = self.doc = back
            self.refresh()
        self.lab.search_box.changed()

    def publish(self):
        from .vehicle_editor import names

        if not (self.doc and self.flush()):
            return
        doc, roles, mine = self.doc, self.role_doc, self.role_changes()
        write_vehicle = bool(doc.changes())
        if not (write_vehicle or mine):
            return
        if blocked := self.blocking():
            self.message.configure(text=blocked[0])
            return
        lines = self.pending_changes()
        newer = (write_vehicle and doc.changed_elsewhere) or bool(mine and roles.changed_elsewhere)
        text = "\n".join(lines[:14]) + (f"\nand {len(lines) - 14} more" if len(lines) > 14 else "")
        warnings = [p.text for p in self.problems() if not p.blocks]
        text += "".join(f"\n▲ {w}" for w in warnings[:4])
        if newer:
            text += "\n\nThe game's file changed after you started. Publishing replaces those changes."
        if not messagebox.askokcancel(f"Publish {names(self.family)}", text + "\n\nThe game shows it after "
                                      "a restart.", default="cancel" if newer else "ok", parent=self):
            return
        self.failed, note, wrote = "", "Published. Restart the game to see it.", False
        try:
            if write_vehicle:
                doc.publish(replace_newer=newer)
                wrote = True
            if mine:
                publish_role(roles, self.family, replace_newer=newer)
        except (OSError, ValueError) as err:
            if wrote:
                self.failed = note = f"Vehicle published. Role not: {err}"
            elif not write_vehicle:
                self.failed = note = f"✖ Role not published: {err}"
            else:
                self.failed = note = f"✖ Not published: {err} The game still has the old file."
        self.lab.search_box.changed()
        self.refresh()
        self.reload_checks()
        self.message.configure(text=note)

    def copy_menu(self):
        from .vehicle_copy_popup import CopyPopup

        if not (self.doc and self.flush()):
            return
        current = getattr(self.winfo_toplevel(), "_studio_popup", None)
        if current is not None and current.winfo_exists():
            current.close()
        self.popup = CopyPopup(self, self.copy_button)

    def make_copy(self, name, role):
        try:
            made = self.doc.copy(name)
            self.docs[made.family] = made
            if role:
                self.role_doc.give(role, made.family, made.value.get("kind"))
                self.role_doc.save_draft()
        except (OSError, ValueError) as err:
            self.message.configure(text=str(err))
            return
        self.families = vd.families()
        self.open(made.family)
        self.lab.search_box.changed()
        self.buttons["Publish to game…"].focus_set()

    # ---- banners -------------------------------------------------------------------------

    def banner(self, text="", actions=()):
        for child in self.banner_bar.winfo_children():
            child.destroy()
        self.banner_buttons = {}
        if not text:
            self.banner_bar.pack_forget()
            return
        ui = self.ui
        row = tk.Frame(self.banner_bar, bg=ui.CARD)
        row.pack(side="right", anchor="n")
        for title, action in actions:
            self.banner_buttons[title] = self.button(row, title, action, pady=2)
            self.banner_buttons[title].pack(side="left", padx=4, pady=4)
        ui.label(self.banner_bar, text, color=ui.WARN, justify="left", wraplength=640).pack(side="left", padx=8)
        self.banner_bar.pack(fill="x", pady=(0, 6), before=self.body)

    def state_banner(self):
        """Unreadable file, damaged draft or a game file newer than the draft."""
        family = self.family
        draft, game = vd.drafts_root() / f"{family}.json", vd.grammar_dir() / f"{family}.ron"
        if self.doc is None:
            folder = draft.parent if draft.is_file() else game.parent
            actions = [("Try again", lambda: self.open(family)), ("Open folder", lambda: self.open_folder(folder))]
            try:
                vd.read_game(family)
                readable = True
            except (OSError, ValueError):
                readable = False
            if draft.is_file() and readable:
                self.banner("The draft cannot be read. The game's file is fine.",
                            [("Open the game's file", self.set_draft_aside), *actions])
            else:
                name = draft.name if draft.is_file() and not game.is_file() else game.name
                self.banner(f"✖ {name} cannot be read: {self.open_error}", actions)
        elif self.doc.changed_elsewhere and (self.doc.dirty or self.doc.from_draft) and family not in self.kept:
            lines = "\n".join(self.doc.changes()[:6]) or "no difference left"
            self.banner(f"▲ The game's file changed after you started. Yours differs from it in:\n{lines}",
                        [("Keep mine", self.keep_mine), ("Take the game's", self.take_games)])
        else:
            self.banner()

    def open_folder(self, folder):
        if hasattr(os, "startfile"):
            os.startfile(folder)
        else:
            self.message.configure(text=str(folder))

    def keep_mine(self):
        self.kept.add(self.family)
        self.banner()
        self.buttons["Publish to game…"].focus_set()

    def set_draft_aside(self):
        """Rename the draft, never delete it, then open the game's file."""
        draft = vd.drafts_root() / f"{self.family}.json"
        aside, number = draft.with_name(draft.name + ".set_aside"), 2
        while aside.exists():
            aside, number = draft.with_name(f"{draft.name}.set_aside_{number}"), number + 1
        try:
            os.replace(draft, aside)
        except OSError as err:
            self.message.configure(text=str(err))
            return
        self.docs.pop(self.family, None)
        self.open(self.family)
        self.message.configure(text=f"Your draft is kept as {aside.name}.")

    def take_games(self):
        if self.doc.dirty:
            try:
                self.doc.save_draft()
            except OSError as err:
                self.message.configure(text=str(err))
                return
        self.set_draft_aside()
