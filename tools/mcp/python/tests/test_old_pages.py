"""STU-CATALOG: the old tool pages inside the new Studio (handoff/studio_links_v1.md L1, L2, C1-C3)."""

from __future__ import annotations

import pytest

from art_pipeline_suite import aps_theme
from art_pipeline_suite.studio_shell import contrast_audit

from test_studio_landing import open_route, studio  # noqa: F401  (fixture)

tk = pytest.importorskip("tkinter")

PAGE_ATTRS = ("catalog", "materials", "effects", "assembly", "variants", "atlas", "param_frame",
              "voxel_massing", "dashboard", "landscape_presets", "landscape_grammar", "landscape_states",
              "landscape_atlas", "vehicle_families", "vehicle_workspace")


def walk(widget):
    yield widget
    for child in widget.winfo_children():
        yield from walk(child)


def texts(widget, *, shown=False):
    out = []
    for item in walk(widget):
        if shown and not item.winfo_manager():
            continue
        try:
            out.append(str(item.cget("text")))
        except tk.TclError:
            pass
    return out


@pytest.fixture
def shown(studio):
    """The shared window mapped (invisible): the Ctrl+digit keys act only on what is on screen."""
    from art_pipeline_suite.aps_headless import apply_headless_root

    app, lab = studio
    app.geometry("1320x830+0+0")
    app.wm_attributes("-alpha", 0.0)
    app.deiconify()
    app.update()
    try:
        yield app, lab
    finally:
        apply_headless_root(app)


def press_control(app, number):
    app.focus_force()
    app.update()
    app.event_generate(f"<Control-Key-{number}>", when="now")
    app.update()


def header_of(app, attr):
    from art_pipeline_suite.old_page_header import PageHeader

    found = [w for w in getattr(app, attr)._aps_tab_root.winfo_children() if isinstance(w, PageHeader)]
    assert len(found) == 1, attr
    return found[0]


# ------------------------------------------------------------------ L1

def test_ctrl_digits_act_on_what_is_on_screen(shown):
    app, lab = shown
    lab.open_production_tool("Edit an assembly")
    app.update()
    press_control(app, 2)
    assert app.state.art_domain == "landscape"
    app._return_to_draft("back")
    app.update()
    press_control(app, 3)  # the third Studio tab, not the hidden Vehicles lane
    assert app.state.art_domain == "landscape"
    assert lab.section == "Materials"


@pytest.mark.parametrize("button,section", [("Designs", "Library"), ("Toolboxes", "Toolboxes")])
def test_lane_bar_buttons_close_the_landing(studio, button, section):
    app, lab = studio
    _panel, bar, _landing = open_route(app, lab, "Edit an assembly")
    next(w for w in walk(app._tools) if w.winfo_class() == "TButton" and str(w.cget("text")) == button).invoke()
    assert lab.section == section
    assert app._landing is None and app._draft_origin is None and bar.winfo_manager() == ""


def test_current_step_click_logs_guidance(studio):
    app, _lab = studio
    app._go_to("landscape", 0)
    app.update_idletasks()
    app._on_pipeline_step("presets")
    line = app.status_summary_var.get()
    assert line.startswith("Pipeline: already on presets — Check the preset"), line


# ------------------------------------------------------------------ L2

def test_no_lod0_batch_on_either_tile_page(aps_app):
    for attr in ("atlas", "landscape_atlas"):
        assert not [t for t in texts(getattr(aps_app, attr)) if "lod0" in t.lower() or "smoke" in t.lower()], attr
        assert not hasattr(getattr(aps_app, attr), "on_lod0")


# ------------------------------------------------------------------ C1

TEXT_ON = ("COLOR_PANEL_BG", "COLOR_INPUT_BG", "COLOR_CARD_BG")


def test_old_pages_use_the_studio_colours_and_pass_the_audit_in_both_themes():
    from art_pipeline_suite import design_lab as d

    dark = aps_theme._DARK_TOKENS
    assert [dark[f"COLOR_{n}"] for n in ("PANEL_BG", "CARD_BG", "TEXT_BODY", "MUTED", "ACCENT", "WARN")] == [
        d.BG, d.CARD, d.INK, d.MUTED, d.ACCENT, d.WARN]
    assert aps_theme._LIGHT_TOKENS["COLOR_PANEL_BG"] == "#f6f7f9"  # light stays
    pairs = [(fg, bg) for bg in TEXT_ON for fg in
             ("COLOR_TEXT_BODY", "COLOR_TEXT_SUBTLE", "COLOR_TEXT_HINT", "COLOR_MUTED", "COLOR_ACCENT",
              "COLOR_WARN", "COLOR_PASS", "COLOR_FAIL", "COLOR_LANE_LANDSCAPE", "COLOR_LANE_VEHICLE")]
    pairs += [("COLOR_TEXT_BODY", "COLOR_SELECT_BG"), ("COLOR_TEXT_BODY", "COLOR_SELECT_ACTIVE")]
    for tokens in (dark, aps_theme._LIGHT_TOKENS):
        assert contrast_audit(tokens, text_pairs=pairs,
                              boundary_pairs=[("COLOR_ACCENT", "COLOR_PANEL_BG")]) == []


# ------------------------------------------------------------------ C2

def test_every_old_page_has_one_header(aps_app):
    titles = set()
    for attr in PAGE_ATTRS:
        header = header_of(aps_app, attr)
        title = header.title.cget("text")
        root = getattr(aps_app, attr)._aps_tab_root
        notebook = aps_app.nametowidget(root.winfo_parent())
        assert notebook.tab(root, "text") == title, attr
        assert header.purpose.cget("text").endswith("."), attr
        assert header.part.cget("text").startswith("Part of "), attr
        assert header.back.cget("text") == "‹ Back"
        assert int(header.part.cget("highlightthickness")) and int(header.back.cget("highlightthickness"))
        titles.add(title)
    assert len(titles) == 15
    assert {"Layout hints", "3D grid", "Building parts", "Jobs & reports"} <= titles
    aps_app._go_to("buildings", aps_app.voxel_massing._aps_tab_root)  # renamed tab, same guidance
    aps_app.update()
    assert aps_app.pipeline_status._current_key == "massing"


@pytest.mark.parametrize("tool,attr,section", [("Browse building kits", "catalog", "Equipment kits"),
                                               ("Edit variants", "variants", "Library"),
                                               ("Edit massing", "voxel_massing", "Toolboxes")])
def test_part_of_goes_to_that_page(studio, tool, attr, section):
    app, lab = studio
    _panel, bar, _landing = open_route(app, lab, tool)
    header_of(app, attr).part.invoke()
    assert lab.section == section
    assert app._landing is None and bar.winfo_manager() == "" and not app._tools.winfo_manager()


def test_header_back_returns_to_the_draft(studio):
    app, lab = studio
    _panel, bar, _landing = open_route(app, lab, "Edit effects")
    header_of(app, "effects").back.invoke()
    assert app.landing_result.action == "back" and lab.winfo_manager() == "pack"
    assert not bar.back.winfo_manager()  # one Back on the page


# ------------------------------------------------------------------ C3

NOTHING = ("Edit effects", "Build landscapes", "Browse vehicle families", "Inspect vehicle sheets",
           "Pack a building atlas", "Pack landscape atlas", "Landscape rules", "Edit massing",
           "Review jobs & handoffs")


def test_no_use_button_where_nothing_comes_back(studio):
    from art_pipeline_suite.studio_landing import NOTHING_BACK

    app, lab = studio
    for title in NOTHING:
        _panel, bar, _landing = open_route(app, lab, title)
        assert not bar.apply.winfo_manager(), title
        assert not [t for t in texts(bar, shown=True) if t.startswith("Use ")], title
        assert bar.reason.get() == NOTHING_BACK[title], title
        app._return_to_draft("back")
    _panel, bar, _landing = open_route(app, lab, "Browse material profiles")
    assert bar.apply.winfo_manager() and bar.apply.cget("text") == "Use material"
    app._return_to_draft("back")
