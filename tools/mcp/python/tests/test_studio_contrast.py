"""STU-ONE-LOOK: one dark Studio look, and every text and background pair it draws meets the contrast figures."""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

from art_pipeline_suite import aps_theme
from art_pipeline_suite import studio_shell as shell

from test_old_pages import PAGE_ATTRS, walk
from test_studio_landing import studio  # noqa: F401  (fixture)
from test_study_equipment import settle

tk = pytest.importorskip("tkinter")
from tkinter import font as tkfont, ttk  # noqa: E402

SUITE = Path(aps_theme.__file__).parent

INKS = ("COLOR_TEXT_BODY", "COLOR_TEXT_SUBTLE", "COLOR_TEXT_HINT", "COLOR_MUTED", "COLOR_ACCENT",
        "COLOR_WARN", "COLOR_PASS", "COLOR_FAIL", "COLOR_LANE_BUILDING", "COLOR_LANE_LANDSCAPE",
        "COLOR_LANE_VEHICLE")
SURFACES = ("COLOR_PANEL_BG", "COLOR_INPUT_BG", "COLOR_CARD_BG", "COLOR_PANE_BG", "COLOR_EXPLAINER_BG",
            "COLOR_PREVIEW_PLACEHOLDER", "COLOR_SELECT_BG", "COLOR_PASS_BG", "COLOR_WARN_BG", "COLOR_FAIL_BG")
TOKEN_TEXT = ([(ink, surface) for surface in SURFACES for ink in INKS]
              + [("COLOR_TEXT_BODY", "COLOR_SELECT_ACTIVE"), ("COLOR_TREE_SELECT_FG", "COLOR_SELECT_BG"),
                 ("COLOR_PANEL_BG", "COLOR_ACCENT")]
              + [("COLOR_CELL_INK", f"COLOR_CELL_{n}") for n in ("WALL", "DOOR", "CORNER", "ROOF", "YARD")])
TOKEN_EDGES = [(edge, surface) for edge in ("COLOR_OUTLINE", "COLOR_ACCENT")
               for surface in ("COLOR_PANEL_BG", "COLOR_INPUT_BG", "COLOR_CARD_BG")]

TEXT_WIDGETS = (tk.Label, tk.Button, tk.Radiobutton, tk.Checkbutton, tk.Menubutton, tk.Entry, tk.Spinbox,
                tk.Text, tk.Listbox)
TTK_FIELDS = (ttk.Entry, ttk.Combobox, ttk.Spinbox, ttk.Treeview)
TTK_TEXT = (ttk.Label, ttk.Button, ttk.Checkbutton, ttk.Radiobutton, ttk.Menubutton, ttk.Labelframe)


def test_the_light_look_and_its_switch_are_gone():
    for name in ("_LIGHT_TOKENS", "load_theme_mode", "save_theme_mode", "theme_mode", "ThemeMode"):
        assert not hasattr(aps_theme, name), name
    for path in SUITE.glob("*.py"):
        text = path.read_text(encoding="utf-8")
        for word in ("APS_THEME", "_LIGHT_TOKENS", "load_theme_mode", "save_theme_mode"):
            assert word not in text, (path.name, word)
    assert set(shell.TOOL_ACCENTS) == {"edge", "warn"}


def test_an_old_light_preference_is_ignored(tmp_path):
    prefs = tmp_path / "debug_runs" / "aps_ui_prefs.json"
    prefs.parent.mkdir()
    prefs.write_text(json.dumps({"theme": "light"}), encoding="utf-8")
    code = ("import sys; from pathlib import Path; from rust_engine_mcp import paths; "
            "paths.repo_root = lambda: Path(sys.argv[1]); "
            "from art_pipeline_suite import aps_theme; print(aps_theme.COLOR_PANEL_BG)")
    env = dict(os.environ, APS_THEME="light", PYTHONPATH=os.pathsep.join(sys.path))
    out = subprocess.run([sys.executable, "-c", code, str(tmp_path)], env=env, capture_output=True, text=True,
                         check=True)
    assert out.stdout.strip() == "#111722"
    assert aps_theme.apply_theme("light") == "dark" and aps_theme.COLOR_PANEL_BG == "#111722"
    assert shell.tool_colours("light") == shell.tool_colours()
    assert shell.studio_palette("light") == shell.studio_palette()


def test_every_token_pair_meets_the_figures():
    assert shell.contrast_audit(aps_theme.TOKENS, text_pairs=TOKEN_TEXT, boundary_pairs=TOKEN_EDGES) == []
    assert shell.contrast_audit(shell.studio_palette()) == []
    used = {name for pair in TOKEN_TEXT + TOKEN_EDGES for name in pair}
    unused = set(aps_theme.TOKENS) - used
    assert unused <= {"COLOR_GRID_MUTED", "COLOR_SASH", "COLOR_SASH_LIGHT", "COLOR_SASH_DARK"}, unused


def hexed(widget, colour):
    r, g, b = widget.winfo_rgb(str(colour))
    return f"#{r >> 8:02x}{g >> 8:02x}{b >> 8:02x}"


LARGE: dict[str, bool] = {}


def large(widget, spec):
    """WCAG large text: 18 pt, or 14 pt bold."""
    if not spec:
        return False
    if str(spec) not in LARGE:
        LARGE[str(spec)] = _large(widget, spec)
    return LARGE[str(spec)]


def _large(widget, spec):
    try:
        face = tkfont.nametofont(spec, root=widget) if isinstance(spec, str) and spec in tkfont.names(widget) \
            else tkfont.Font(root=widget, font=spec)
        size, bold = face.actual("size"), face.actual("weight") == "bold"
    except tk.TclError:
        return False
    points = size if size > 0 else -size * 72 / widget.winfo_fpixels("1i")
    return points >= 18 or (bold and points >= 14)


def pairs_of(widget, style):
    """(fg, bg, needed) pairs one widget draws."""
    out = []

    def add(fg, bg, spec=None, need=None):
        if fg and bg:
            need = need or (shell.BOUNDARY_MIN if large(widget, spec) else shell.TEXT_MIN)
            out.append((hexed(widget, fg), hexed(widget, bg), need))

    if isinstance(widget, TEXT_WIDGETS) and not isinstance(widget, ttk.Widget):
        if str(widget.cget("state")) == "disabled":
            return out
        if isinstance(widget, (tk.Label, tk.Button)) and not str(widget.cget("text")).strip() \
                and not str(widget.cget("textvariable") if isinstance(widget, tk.Label) else ""):
            return out
        spec, bg = widget.cget("font"), widget.cget("background")
        add(widget.cget("foreground"), bg, spec)
        if isinstance(widget, (tk.Button, tk.Radiobutton, tk.Checkbutton, tk.Menubutton)):
            add(widget.cget("activeforeground"), widget.cget("activebackground"), spec)
        if isinstance(widget, (tk.Entry, tk.Text, tk.Listbox, tk.Spinbox)):
            add(widget.cget("selectforeground"), widget.cget("selectbackground"), spec)
        if isinstance(widget, (tk.Radiobutton, tk.Checkbutton)) and not int(widget.cget("indicatoron")):
            add(widget.cget("foreground"), widget.cget("selectcolor"), spec)
    elif isinstance(widget, TTK_FIELDS + TTK_TEXT):
        if widget.instate(["disabled"]):
            return out
        name = str(widget.cget("style")) or widget.winfo_class()
        if isinstance(widget, ttk.Labelframe):
            name += ".Label"
        spec = style.lookup(name, "font") or "TkDefaultFont"
        ground = "fieldbackground" if isinstance(widget, TTK_FIELDS) else "background"
        own = {key: str(widget.cget(key)) for key in ("foreground", "background") if key in widget.keys()}
        fg = own.get("foreground") or style.lookup(name, "foreground")
        bg = (own.get("background") if ground == "background" else "") or style.lookup(name, ground)
        add(fg, bg, spec)
        if isinstance(widget, ttk.Treeview):
            add(style.lookup(name, "foreground", ["selected"]), style.lookup(name, "background", ["selected"]), spec)
        if isinstance(widget, TTK_FIELDS) and not isinstance(widget, ttk.Treeview):
            add(style.lookup(name, "bordercolor"), style.lookup("TFrame", "background"), need=shell.BOUNDARY_MIN)
    elif isinstance(widget, tk.Menu):
        spec = widget.cget("font")
        add(widget.cget("foreground"), widget.cget("background"), spec)
        add(widget.cget("activeforeground"), widget.cget("activebackground"), spec)
    return out


def audit(root, where, found):
    style = ttk.Style(root)
    for widget in walk(root):
        for fg, bg, need in pairs_of(widget, style):
            ratio = shell.contrast_ratio(fg, bg)
            if ratio < need:
                found.setdefault((fg, bg), (where, widget.winfo_class(), round(ratio, 2), need, str(widget)))


def stray_accent(root):
    """Widgets that draw the accent anywhere but a next-action button or a keyboard focus ring."""
    accent, style, out = aps_theme.COLOR_ACCENT, ttk.Style(root), []
    for widget in walk(root):
        if isinstance(widget, TTK_FIELDS + TTK_TEXT):
            name = str(widget.cget("style")) or widget.winfo_class()
            if isinstance(widget, ttk.Labelframe):
                name += ".Label"
            used = [style.lookup(name, key, state) for key in ("foreground", "background")
                    for state in ([], ["selected"])]
            if "foreground" in widget.keys():
                used.append(widget.cget("foreground"))
        elif isinstance(widget, TEXT_WIDGETS):
            used = [widget.cget("foreground"), widget.cget("background")]
            if isinstance(widget, tk.Button) and hexed(widget, widget.cget("background")) == accent:
                continue
            if isinstance(widget, tk.Radiobutton) and hexed(widget, widget.cget("background")) == accent:
                continue
            if isinstance(widget, (tk.Button, tk.Radiobutton, tk.Checkbutton, tk.Menubutton)):
                used += [widget.cget("activeforeground"), widget.cget("activebackground")]
            if isinstance(widget, (tk.Entry, tk.Text, tk.Listbox, tk.Spinbox)):
                used.append(widget.cget("selectbackground"))
        else:
            continue
        if any(colour and hexed(widget, colour) == accent for colour in used):
            out.append(str(widget))
    return out


def test_every_studio_tab_and_old_page_draws_readable_text(studio):  # noqa: F811
    app, lab = studio
    found: dict = {}
    stray: set = set()
    for tab in shell.TABS:
        lab.navigation[tab].invoke()
        settle(lab)
        audit(lab, tab, found)
        stray.update(stray_accent(lab))
    for attr in PAGE_ATTRS:
        page = getattr(app, attr)._aps_tab_root
        audit(page, attr, found)
        stray.update(stray_accent(page))
    assert not found, "\n".join(f"{fg} on {bg}: {why}" for (fg, bg), why in found.items())
    assert not stray, "\n".join(sorted(stray))


def test_text_on_any_swatch_is_readable():
    for r in range(0, 256, 51):
        for g in range(0, 256, 51):
            for b in range(0, 256, 51):
                ground = f"#{r:02x}{g:02x}{b:02x}"
                assert aps_theme.contrast_ratio(aps_theme.ink_on(ground), ground) >= aps_theme.TEXT_MIN, ground


def test_a_chosen_toggle_is_underlined(tk_root):
    from art_pipeline_suite.aps_tk import mark_choice

    value = tk.StringVar(tk_root, "a")
    row = tk.Frame(tk_root)
    try:
        made = [tk.Radiobutton(row, text=v, value=v, variable=value, indicatoron=False) for v in "ab"]
        mark_choice(made, value)
        assert "underline" in str(made[0].cget("font")) and "underline" not in str(made[1].cget("font"))
        value.set("b")
        assert "underline" in str(made[1].cget("font")) and "underline" not in str(made[0].cget("font"))
    finally:
        row.destroy()
