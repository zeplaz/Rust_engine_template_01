"""Edit and publish the lamp looks, below the picture on the Street lamps page."""

import tkinter as tk
from tkinter import colorchooser, messagebox

from rust_engine_mcp import street_lamp_document as sd
from rust_engine_mcp.street_lamp_preview import TIER_WORDS, preview_image

from .studio_fields import FieldPage


class LampPanel(FieldPage):
    def __init__(self, lab, doc):
        from . import design_lab

        super().__init__(lab.page, bg=design_lab.CARD, padx=10, pady=8)
        self.lab, self.doc, self.ui, self.pending = lab, doc, design_lab, {}
        self.tier = lab.lamp_tier.get()
        self.picture = next((w for w in lab.page.winfo_children() if hasattr(w, "image")), None)
        self.ui.label(self, f"Look of the lamps: {TIER_WORDS[self.tier].lower()}", size=11, bold=True).pack(fill="x")
        rows = [tk.Frame(self, bg=self.ui.CARD) for _ in range(2)]
        rows[0].pack(fill="x", pady=(2, 0))
        rows[1].pack(fill="x")

        def make(row, text, command, **style):
            item = self.ui.button(rows[row], text, command, **style)
            item.pack(side="left", padx=(0, 6))
            return item

        self.publish_button = make(0, "Publish", self.press_publish, primary=True)
        self.undo_button = make(0, "Undo", lambda: self.travel(False))
        self.redo_button = make(0, "Redo", lambda: self.travel(True))
        self.draft_button = make(1, "Save draft", self.save_draft)
        self.back_button = make(1, "Undo last publish", self.press_undo_publish)
        self.status = self.ui.label(self, "", justify="left", wraplength=400)
        self.status.pack(fill="x", pady=(2, 2))
        self.fields = tk.Frame(self, bg=self.ui.CARD)
        self.fields.pack(fill="x")
        self.refresh()

    def refresh(self, message="", *, warn=False):
        row = self.doc.styles().get(self.tier, {})
        with self.reusing(self.fields):
            for key, words, unit, _low, _high in sd.FIELDS:
                if key not in row:
                    self._note(self.fields, f"{words}: not set in the game file.", color=self.ui.MUTED, size=9)
                    continue
                title = f"{words} ({unit})" if unit else words
                value = row[key] if key == "colour" else float(row[key])
                self._entry(self.fields, title, value, lambda v, k=key: self.doc.set(self.tier, k, v),
                            kind=str if key == "colour" else float)
            if "colour" in row:
                self._action(self.fields, "Pick a colour", self.pick_colour)
            for key, value in self.doc.others(self.tier).items():
                self._note(self.fields, f"Read only, kept as it is: {key} = {value}", color=self.ui.MUTED, size=9)
            self._note(self.fields, "Night level: how dark it is when the lamps come on, 0 is day and 1 is full night.\n"
                       "On the map the bulb colour shows the power state; this colour is used on the "
                       "road card.\nIf the player changes lamp spacing in Options, that replaces the distance here."
                       "\nThe game reads a publish the next time it starts.",
                       color=self.ui.MUTED, size=9, justify="left", wraplength=440)
        self.undo_button.configure(state="normal" if self.doc.can_undo else "disabled")
        self.redo_button.configure(state="normal" if self.doc.can_redo else "disabled")
        self.back_button.configure(state="normal" if self.doc.can_undo_publish() else "disabled")
        problems = self.doc.problems()
        count = self.doc.changes()
        # Dimmed, not disabled: a value still being typed is only taken over when the button is pressed.
        self.publish_button.configure(bg=self.ui.ACCENT if count else self.ui.CARD, fg=self.ui.BG if count else self.ui.INK,
                                      activebackground=self.ui.ACCENT_PRESSED if count else self.ui.CARD_PRESSED,
                                      activeforeground=self.ui.BG if count else self.ui.INK)
        state = ("Matches the game." if not count else
                 f"● {count} change{'s' * (count > 1)} not published yet"
                 f"{'' if self.doc.dirty else ' (saved as a draft)'}.")
        self.status.configure(text="\n".join(filter(None, [message or state, *problems])),
                              fg=self.ui.WARN if warn or problems else self.ui.INK)
        self.draw()
        self.lab.shell.refresh_marks(force=True)

    def draw(self):
        if self.picture is None:
            return
        from PIL import ImageTk

        styles = self.doc.styles()
        row = styles.get(self.tier, {})
        if any(sd.reason(k, v) for k, v in row.items() if k in sd.KEYS):
            return  # Keep the last good picture while a value cannot be used.
        image = preview_image(self.tier, self.lab.lamp_state.get(), punched=tuple(self.lab.lamp_punched),
                              styles=styles)
        self.picture.image = ImageTk.PhotoImage(image, master=self.lab)
        self.picture.configure(image=self.picture.image)

    def apply(self, action):
        try:
            action()
        except ValueError as err:
            self.refresh(str(err), warn=True)
        else:
            self.refresh()

    def pick_colour(self):
        now = self.doc.styles()[self.tier]["colour"]
        picked = colorchooser.askcolor(now if not sd.reason("colour", now) else None, parent=self.lab)[1]
        if picked:
            self.apply(lambda: self.doc.set(self.tier, "colour", picked.lower()))

    def travel(self, redo):
        if not self.flush():
            return
        (self.doc.redo if redo else self.doc.undo)()
        self.refresh()

    def save_draft(self):
        if not self.flush():
            return
        try:
            self.doc.save_draft()
        except OSError as err:
            self.refresh(f"The draft was not saved: {err}", warn=True)
        else:
            self.refresh()

    def press_publish(self):
        if not self.flush():
            return
        if not self.doc.changes():
            self.refresh("Nothing to publish: the looks match the game.")
            return
        newer = False
        if self.doc.value and not self.doc.problems() and self.doc.changed_elsewhere:
            newer = messagebox.askyesno("The game file changed", "Someone changed the street lamp file after you "
                                        "started. Put your changes on top of it?", parent=self.lab)
            if not newer:
                self.refresh("Not published. The game file is as it was.", warn=True)
                return
        try:
            self.doc.publish(replace_newer=newer)
        except (OSError, ValueError) as err:
            self.refresh(f"Not published. The game file is as it was.\n{'' if self.doc.problems() else err}".strip(),
                         warn=True)
        else:
            self.refresh("Published. The game uses it the next time it starts.")

    def press_undo_publish(self):
        if self.doc.value and not messagebox.askyesno(
                "Unpublished changes", "Undoing the publish also drops your unpublished changes. Go on?",
                parent=self.lab):
            return
        try:
            self.doc.undo_publish()
        except (OSError, ValueError) as err:
            self.refresh(str(err), warn=True)
        else:
            sd.draft_path().unlink(missing_ok=True)
            self.refresh("The last publish is undone.")


def current(lab):
    """The panel on the open page, if there is one."""
    return next((w for w in lab.page.winfo_children() if isinstance(w, LampPanel)), None)


def _shortcut(lab, event):
    panel = current(lab) if lab.section == "Street lamps" else None
    if panel is None:
        return None
    key = event.keysym.lower()
    panel.save_draft() if key == "s" else panel.travel(key == "y")
    return "break"


def attach(lab):
    """Put the panel on the Street lamps page. Safe to call twice."""
    from . import design_lab

    if panel := current(lab):
        return panel
    try:
        lab.lamp_doc = getattr(lab, "lamp_doc", None) or sd.LampDocument.open()
    except (OSError, ValueError) as err:
        tk.Label(lab.page, text=f"The lamp looks cannot be edited: {err}", fg=design_lab.WARN, bg=lab.page.cget("bg"),
                 wraplength=400, justify="left").pack(anchor="w")
        return None
    if not getattr(lab, "lamp_keys", False):
        for sequence in ("<Control-z>", "<Control-y>", "<Control-s>"):
            lab.winfo_toplevel().bind(sequence, lambda event: _shortcut(lab, event), add="+")
        lab.lamp_keys = True
    panel = LampPanel(lab, lab.lamp_doc)
    # A column beside the preview: the page does not scroll, so below it would fall off a small screen.
    panel.pack(side="right", anchor="n", padx=(16, 0), before=lab.page.pack_slaves()[0])
    return panel


def confirm_leave(lab) -> bool:
    """Offer to keep unsaved lamp changes. True when it is safe to close."""
    panel = current(lab)
    if panel is not None and not panel.flush():
        return messagebox.askyesno("Unfinished value", "A field holds a value that cannot be used. Leave without it?",
                                   parent=lab)
    doc = getattr(lab, "lamp_doc", None)
    if doc is None or not doc.dirty:
        return True
    choice = messagebox.askyesnocancel("Unsaved lamps", "Save the lamp changes as a draft first?", parent=lab)
    if not choice:
        return choice is False
    try:
        doc.save_draft()
    except OSError as err:
        messagebox.showerror("Draft not saved", str(err), parent=lab)
        return False
    return True
