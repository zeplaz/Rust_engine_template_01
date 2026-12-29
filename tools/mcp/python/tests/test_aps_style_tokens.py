"""OVR-P1-TOKENS-001 — aps_design_system_v1.md §3 token contract."""

from __future__ import annotations

import sys
from pathlib import Path

APS_ROOT = Path(__file__).resolve().parents[2]
if str(APS_ROOT) not in sys.path:
    sys.path.insert(0, str(APS_ROOT))

import art_pipeline_suite.aps_theme as theme

import pytest

from art_pipeline_suite import aps_inline_feedback


def test_typography_ramp() -> None:
    assert theme.FONT_CAPTION == ("Segoe UI", 8)
    assert theme.FONT_UI == ("Segoe UI", 9)
    assert theme.FONT_SMALL == ("Segoe UI", 9)
    assert theme.FONT_SECTION == ("Segoe UI", 10, "bold")
    assert theme.FONT_MONO_SMALL == ("Consolas", 9)
    assert theme.FONT_MONO == ("Consolas", 10)
    assert theme.FONT_TITLE == ("Segoe UI", 13, "bold")
    assert theme.FONT_SMALL[1] >= 9
    assert theme.FONT_MONO_SMALL[1] >= 9


def test_color_roles() -> None:
    assert theme.COLOR_PASS == "#6ecf6e"
    assert theme.COLOR_FAIL == "#ff8a8a"
    assert theme.COLOR_WARN == "#f2b866"
    assert theme.COLOR_PASS_BG == "#1e3324"
    assert theme.COLOR_WARN_BG == "#3a3020"
    assert theme.COLOR_FAIL_BG == "#3a2020"
    assert theme.COLOR_SELECT_BG == "#263c50"
    assert theme.COLOR_OUTLINE == "#69798b"
    assert theme.COLOR_LANE_LANDSCAPE != theme.COLOR_PASS


def test_spacing_scale() -> None:
    assert theme.GAP_XS == 2
    assert theme.GAP_SM == 4
    assert theme.GAP_MD == 8
    assert theme.GAP_LG == 12
    assert theme.GAP_XL == 16
    assert theme.INSET_PANEL == 8
    assert theme.PANE_MIN_LIST == 220
    assert theme.PANE_MIN_DETAIL == 280
    assert theme.PANE_MIN_CANVAS == 320
    assert theme.ROW_HEIGHT == 24
    assert theme.SASH_WIDTH == 7


def test_status_atom_canonical() -> None:
    glyph, word, fg, bg = aps_inline_feedback.status_atom("pass")
    assert glyph == "✓"
    assert word == "valid"
    assert fg == theme.COLOR_PASS
    assert bg == theme.COLOR_PASS_BG

    glyph, word, fg, bg = aps_inline_feedback.status_atom("fail", word="blocked", detail="missing preset")
    assert glyph == "✗"
    assert word == "blocked — missing preset"
    assert fg == theme.COLOR_FAIL
    assert bg == theme.COLOR_FAIL_BG

    glyph, word, fg, bg = aps_inline_feedback.status_atom("warn")
    assert glyph == "◐"
    assert fg == theme.COLOR_WARN
    assert bg == theme.COLOR_WARN_BG

    glyph, word, fg, bg = aps_inline_feedback.status_atom("pending")
    assert glyph == "○"

    glyph, word, fg, bg = aps_inline_feedback.status_atom("working")
    assert glyph == "⟳"
    assert fg == theme.COLOR_TEXT_BODY


@pytest.mark.aps_gui
def test_set_inline_status_strips_legacy_pass_prefix(tk_root) -> None:
    import tkinter as tk

    var = tk.StringVar()
    lbl = tk.Label(tk_root)
    aps_inline_feedback.set_inline_status(lbl, var, "PASS: schema OK", ok=True)
    assert var.get().startswith("✓")
    assert "valid" in var.get()
    assert lbl.cget("foreground") == theme.COLOR_PASS


def test_apply_status_atom_fail_word() -> None:
    glyph, word, fg, bg = aps_inline_feedback.status_atom("fail")
    assert glyph == "✗"
    assert word == "blocked"
    assert fg == theme.COLOR_FAIL
