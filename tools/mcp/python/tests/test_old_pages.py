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


# ------------------------------------------------------------------ C4

def test_old_page_drawings_use_tokens_and_grid_cells_stay_readable():
    import re
    from pathlib import Path

    from art_pipeline_suite import footprint_canvas

    folder = Path(footprint_canvas.__file__).parent
    for name in ("footprint_canvas", "atlas_preview_panel", "landscape_grammar_panel", "catalog"):
        assert not re.findall(r"""["']#[0-9a-fA-F]{3,6}["']""", (folder / f"{name}.py").read_text(encoding="utf-8")), name
    for tokens in (aps_theme._DARK_TOKENS, aps_theme._LIGHT_TOKENS):
        pairs = [("COLOR_CELL_INK", f"COLOR_CELL_{n}") for n in ("WALL", "DOOR", "CORNER", "ROOF", "YARD")]
        assert contrast_audit(tokens, text_pairs=pairs, boundary_pairs=[]) == []


def key(widget, sequence):
    widget.focus_force()
    widget.update()
    widget.event_generate(sequence, when="now")
    widget.update()


def test_footprint_and_part_list_work_from_the_keyboard(shown):
    from types import SimpleNamespace

    app, lab = shown
    lab.open_production_tool("Edit an assembly")
    app.update()
    grid, picked = app.assembly.footprint_canvas, []
    grid._on_cell_select, before = (lambda *cell: picked.append(cell)), grid._on_cell_select
    grid.set_cells([{"x": x, "y": 0, "floor": 0, "token": "W"} for x in range(3)])
    assert str(grid.canvas.cget("takefocus")) == "1" and int(grid.canvas.cget("highlightthickness")) >= 2
    key(grid.canvas, "<Right>")
    key(grid.canvas, "<Right>")
    assert picked[-1] == (1, 0, 0)
    grid._on_cell_select = before
    app._return_to_draft("back")

    lab.open_production_tool("Browse building kits")
    app.update()
    chosen, select = [], app.catalog._select_record
    app.catalog._select_record = lambda rec: chosen.append(rec.module_id)
    try:
        for name in ("wall_a", "wall_b"):
            app.catalog._add_list_row(SimpleNamespace(module_id=name, glb_path=__import__("pathlib").Path("none.glb"),
                                                      index_row={"category": "wall"}))
        app.update()
        first, second = app.catalog._list_inner.winfo_children()[-2:]
        assert int(first.cget("highlightthickness")) == 2
        key(first, "<Return>")
        key(first, "<Down>")
        assert app.focus_get() is second
        key(second, "<space>")
        assert chosen == ["wall_a", "wall_b"]
    finally:
        app.catalog._select_record = select
        app.catalog.refresh_list()
    app._return_to_draft("back")


# ------------------------------------------------------------------ C5

def button_of(panel, text):
    return next(w for w in walk(panel) if w.winfo_class() == "TButton" and str(w.cget("text")) == text)


def test_layout_hints_undo_and_redo(shown):
    app, lab = shown
    lab.open_production_tool("Edit parameter frames")
    app.update()
    panel = app.param_frame
    panel.history.reset()
    undo, redo = button_of(panel, "Undo"), button_of(panel, "Redo")
    assert undo.instate(["disabled"])
    start = panel.get_frame()
    panel._connection_tree.selection_set(panel._connection_tree.get_children()[0])
    panel._on_toggle_connection()
    edited = panel.get_frame()
    assert edited != start
    undo.invoke()
    assert panel.get_frame() == start and redo.instate(["!disabled"])
    redo.invoke()
    assert panel.get_frame() == edited
    key(panel._grammar_tree, "<Control-z>")
    assert panel.get_frame() == start
    app._return_to_draft("back")


def test_variant_layers_undo(studio):
    import copy

    app, lab = studio
    lab.open_production_tool("Edit variants")
    panel = app.variants
    panel.on_load_example()
    start = copy.deepcopy(panel._data)
    panel.lighting_var.set("night_on" if panel.lighting_var.get() != "night_on" else "day")
    panel.on_apply_layers()
    assert panel._data != start
    button_of(panel, "Undo").invoke()
    assert panel._data == start and app.state.variant_set_data is panel._data
    button_of(panel, "Redo").invoke()
    assert panel._data != start
    panel.on_load_example()  # another document: nothing to go back to
    assert button_of(panel, "Undo").instate(["disabled"])
    app._return_to_draft("back")


def test_assembly_material_undo(studio):
    import copy

    app, lab = studio
    lab.open_production_tool("Edit an assembly")
    panel = app.assembly
    from rust_engine_mcp import assembly
    from rust_engine_mcp.paths import repo_root

    example = repo_root() / "tools/mcp/schemas/examples/assembly_snapshot_rowhouse_victorian_v1.json"
    panel._load_snapshot_into_ui(assembly.load_assembly_snapshot(example))
    panel.history.reset()
    start = copy.deepcopy(panel._snapshot)
    assert start, panel.validation_var.get()
    node = start["module_placements"][0]
    panel._refresh_placement_list()
    panel._selected_node_id = node["node_id"]
    other = next(p for p in ("steel_panel_01", "brick_red_01") if p != node.get("material_profile"))
    panel._apply_material_profile(other)
    assert panel._snapshot != start
    button_of(panel, "Undo").invoke()
    assert panel._snapshot == start
    app._return_to_draft("back")


def test_module_details_undo_stops_at_the_loaded_record(studio):
    from pathlib import Path
    from types import SimpleNamespace

    app, _lab = studio
    panel = app.catalog
    record = SimpleNamespace(module_id="wall_a", job_id="j", glb_path=Path("none.glb"), index_row={},
                             sidecar={"schema_version": 1, "note": "as saved"})
    panel._select_record(record)
    loaded = panel.meta_text.get("1.0", "end")
    button_of(panel, "Undo").invoke()
    assert panel.meta_text.get("1.0", "end") == loaded  # never back to an empty box
    panel.meta_text.insert("1.0", "x")
    button_of(panel, "Undo").invoke()
    assert panel.meta_text.get("1.0", "end") == loaded


# ------------------------------------------------------------------ words

def test_old_pages_show_plain_words_once(aps_app):
    import re

    bad = re.compile(r"\bschemas?\b|witness|honest|\blane\b|enqueue|BQ-|\bDR-|PCG-|coder-mcp|cargo test|bpy", re.I)
    for attr in PAGE_ATTRS:
        root = getattr(aps_app, attr)._aps_tab_root
        said = texts(root)
        for item in walk(root):
            try:
                said.append(str(aps_app.getvar(str(item.cget("textvariable")))))
            except tk.TclError:
                pass
        assert not [t for t in said if bad.search(t) and "\\" not in t and "/" not in t], attr  # paths aside
        header = header_of(aps_app, attr)
        assert said.count(header.title.cget("text")) == 1, attr
    for gone in ("Browse modules,", "Pick type and district,", "Pick a material, preview", "Define visual states"):
        assert not [t for a in PAGE_ATTRS for t in texts(getattr(aps_app, a)) if t.startswith(gone)], gone


def test_pipeline_hint_is_whole_at_1280(shown):
    app, lab = shown
    lab.open_production_tool("Edit an assembly")
    app.geometry("1280x800+0+0")
    for _ in range(3):
        app.update()
    hint = app.pipeline_status._hint
    assert hint.winfo_width() >= hint.winfo_reqwidth()
    assert hint.winfo_rootx() + hint.winfo_reqwidth() <= app.winfo_rootx() + app.winfo_width()
    app._return_to_draft("back")


def test_the_retired_tile_tooltip_is_gone():
    from pathlib import Path

    from art_pipeline_suite import aps_tooltips

    assert "atl_lod0" not in Path(aps_tooltips.__file__).read_text(encoding="utf-8")
