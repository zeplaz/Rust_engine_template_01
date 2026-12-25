"""Header search field with a grouped result list, fully usable from the keyboard."""

from __future__ import annotations

import tkinter as tk

from . import studio_links, studio_search

LIST_CHARS = 64


class SearchBox(tk.Frame):
    """Type to search; Up/Down move, Enter opens, Esc closes and gives the keyboard back.

    The lists are read when the field is entered after ``changed()``, never while typing.
    """

    def __init__(self, parent, lab, *, load=studio_search.build):
        from . import design_lab as ui

        super().__init__(parent, bg=ui.BG)
        self.lab, self.ui, self.load = lab, ui, load
        self.index, self.stale = studio_search.Index(), True
        self.came_from = None
        self.popup = self.listing = None
        self.rows = []  # one per list line: an Entry, or None for a heading or note
        ui.label(self, "Search", color=ui.MUTED).pack(side="left", padx=(0, 4))
        self.query = tk.StringVar(self)
        self.entry = tk.Entry(self, textvariable=self.query, width=16, bg=ui.CARD, fg=ui.INK,
                              insertbackground=ui.INK, relief="flat", font=("Segoe UI", 10),
                              highlightthickness=2, highlightbackground=ui.DISABLED_INK, highlightcolor=ui.ACCENT)
        self.entry.pack(side="left", ipady=3)
        self.query.trace_add("write", lambda *_: self.show_results())
        for key, handler in (("<Down>", lambda _e: self.move(1)), ("<Up>", lambda _e: self.move(-1)),
                             ("<Return>", self.choose), ("<Escape>", self.escape)):
            self.entry.bind(key, handler)
        self.entry.bind("<FocusIn>", self._entered)
        self.entry.bind("<FocusOut>", lambda _e: self.after_idle(self._left))
        self.entry.bind("<Button-1>", lambda _e: self._remember(self.focus_get()))
        self.bind("<Destroy>", lambda e: self.close() if e.widget is self else None)

    def changed(self):
        """A page published, saved or was left: read the lists again next time, and drop the open list."""
        self.stale = True
        self.close()

    def focus_search(self, _event=None):
        if not self.entry.winfo_viewable():
            return None
        self._remember(self.focus_get())
        self.entry.focus_set()
        self.entry.select_range(0, "end")
        self._refresh()
        self.show_results()
        return "break"

    def _remember(self, widget):
        if widget is not None and widget not in (self.entry, self.listing):
            self.came_from = widget

    def _refresh(self):
        if self.stale:
            self.index, self.stale = self.load(), False

    def _entered(self, _event=None):
        if self.focus_get() is not self.entry:
            return  # focus has already moved on
        if self.came_from is None:
            self._remember(self.entry.tk_focusPrev())  # arrived with Tab
        self._refresh()

    def _left(self):
        if self.winfo_exists() and self.focus_get() not in (self.entry, self.listing):
            self.close()

    def show_results(self):
        text = self.query.get()
        if not text.strip():
            self.close()
            return
        self._refresh()
        lines, self.rows = [], []

        def add(line, entry=None):
            lines.append(line)
            self.rows.append(entry)

        for title, rows, matches in self.index.query(text):
            add(title.upper())
            for entry in rows:
                add(f"   {entry.text}", entry)
            if matches > len(rows):
                add(f"   {matches - len(rows)} more. Keep typing to narrow.")
        if not lines:
            add("Nothing matches")
        if self.index.unreadable:
            add("Could not be read: " + ", ".join(self.index.unreadable))
        self._open_popup(lines)
        self.move(1, start=-1)

    def _open_popup(self, lines):
        ui, top = self.ui, self.lab.winfo_toplevel()
        if self.popup is None:
            self.popup = tk.Frame(top, bg=ui.ACCENT, padx=1, pady=1)
            self.listing = tk.Listbox(self.popup, bg=ui.CARD, fg=ui.INK, selectbackground=ui.ACCENT,
                                      selectforeground=ui.BG, relief="flat", bd=0, highlightthickness=0,
                                      activestyle="none", exportselection=False, takefocus=0,
                                      font=("Segoe UI", 10), width=LIST_CHARS)
            self.listing.pack(fill="both", expand=True)
            self.listing.bind("<ButtonRelease-1>", self._clicked)
        self.listing.delete(0, "end")
        self.listing.insert("end", *lines)
        for i, entry in enumerate(self.rows):
            if entry is None:
                self.listing.itemconfigure(i, fg=ui.MUTED, selectbackground=ui.CARD, selectforeground=ui.MUTED)
        top.update_idletasks()
        y = self.entry.winfo_rooty() - top.winfo_rooty() + self.entry.winfo_height() + 2
        line = max(1, self.listing.winfo_reqheight() // max(1, int(self.listing.cget("height"))))
        self.listing.configure(height=max(1, min(len(lines), (top.winfo_height() - y - 16) // line)))
        top.update_idletasks()
        x = self.entry.winfo_rootx() - top.winfo_rootx()
        x = max(8, min(x, top.winfo_width() - self.popup.winfo_reqwidth() - 8))
        self.popup.place(x=x, y=y)
        self.popup.lift()

    def move(self, step, start=None):
        """Select the next result that can be opened, skipping headings; wraps at both ends."""
        if self.popup is None:
            self.show_results()
            return "break"
        picks = [i for i, entry in enumerate(self.rows) if entry is not None]
        if not picks:
            return "break"
        now = self.listing.curselection()
        now = start if start is not None else now[0] if now else -1
        ahead = [i for i in picks if (i - now) * step > 0]
        at = (ahead[0] if step > 0 else ahead[-1]) if ahead else picks[0 if step > 0 else -1]
        self.listing.selection_clear(0, "end")
        self.listing.selection_set(at)
        self.listing.see(at)
        if at == picks[0]:
            self.listing.see(0)  # keep the first heading in sight
        return "break"

    def _clicked(self, event):
        at = self.listing.nearest(event.y)
        if self.rows[at] is not None:
            self.listing.selection_clear(0, "end")
            self.listing.selection_set(at)
            self.choose()

    def choose(self, _event=None):
        picked = self.listing.curselection() if self.popup is not None else ()
        entry = self.rows[picked[0]] if picked else None
        if entry is None:
            return "break"
        self.close()
        self.query.set("")
        self.lab.focus_set()
        if not studio_links.open(self.lab, entry.kind, entry.key):
            self._give_back()
        self.came_from = None
        return "break"

    def escape(self, _event=None):
        self.close()
        self.query.set("")
        self._give_back()
        return "break"  # the Studio's own Esc must not also drop the tool in hand

    def _give_back(self):
        target, self.came_from = self.came_from, None
        if target is None or not target.winfo_exists() or not target.winfo_viewable():
            target = self.lab
        target.focus_set()

    def close(self):
        popup, self.popup, self.listing, self.rows = self.popup, None, None, []
        if popup is not None and popup.winfo_exists():
            popup.destroy()
