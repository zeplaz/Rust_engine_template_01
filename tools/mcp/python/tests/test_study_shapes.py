from types import SimpleNamespace

import pytest

from rust_engine_mcp import study_shapes as shapes


def test_presets_and_legacy_footprints():
    w, d, t = 9, 8, 2
    generated = [shapes.base_heights(name, w, d, 5, t, 2) for name in shapes.SHAPES]
    assert len(set(tuple(grid.items()) for grid in generated)) == len(generated)
    for x in range(w):
        for y in range(d):
            expected = [True, x < t or y < t, min(x, w-1-x, y) < t,
                        min(x, w-1-x, y, d-1-y) < t, 3 <= x < 5 or 3 <= y < 5]
            for grid, present in zip(generated, expected):
                assert grid.get((x, y), 0) == (min(5, 10-y) if present else 0)
    assert shapes.base_heights("Custom", w, d, 1, t, 0) == {}
    for name in shapes.SHAPES:
        if name == "Custom":
            continue
        for width, depth in ((2, 2), (2, 24), (24, 2), (24, 24)):
            cells = shapes.base_heights(name, width, depth, 12, 5, 3)
            assert cells and all(0 <= x < width and 0 <= y < depth and 1 <= h <= 12
                                 for (x, y), h in cells.items())


def test_shape_library(tmp_path, monkeypatch):
    monkeypatch.setattr(shapes, "repo_root", lambda: tmp_path)
    cells = ((23, 23, 12), (1, 2, 9))
    shapes.save_shape("Harbour", 24, 24, cells)
    assert shapes.list_shapes() == {"Harbour": (24, 24, tuple(reversed(cells)))}
    with pytest.raises(FileExistsError):
        shapes.save_shape("harbour", 24, 24, cells)
    shapes.save_shape("Harbour", 2, 2, [(0, 1, 3)], replace=True)
    for invalid in ([], [(2, 1, 1)], [(0, 1, 0)], [(0, 1, 13)], [(0, 1, 1)]*2):
        with pytest.raises(ValueError):
            shapes.save_shape("Annex", 2, 2, invalid)
    for name in ("Block", "custom", "  "):
        with pytest.raises(ValueError):
            shapes.save_shape(name, 24, 24, cells)
    assert shapes.list_shapes() == {"Harbour": (2, 2, ((0, 1, 3),))}


def test_shape_editor(gui_panel_host, tmp_path, monkeypatch):
    from art_pipeline_suite.shape_library import open_shape_editor
    monkeypatch.setattr(shapes, "repo_root", lambda: tmp_path)
    source = {(0, 0): 5}
    study = SimpleNamespace(width=3, depth=3, heights=lambda: source)
    applied = []
    popup = open_shape_editor(gui_panel_host, study, lambda *args: applied.append(args))
    popup.clear()
    event = SimpleNamespace(x=popup.left, y=popup.top)
    popup.click(event, 1)
    popup.click(event, 1)
    assert popup.cells == {(0, 0): 2}
    popup.click(event, -1)
    popup.click(event, -1)
    assert popup.cells == {}
    popup.revert()
    popup.name.set("Depot")
    popup.save()
    assert applied == [("Depot", 3, 3, ((0, 0, 1),))]
    assert source == {(0, 0): 5}
    popup = open_shape_editor(gui_panel_host, study, lambda *args: applied.append(args))
    popup.load("Depot")
    assert popup.cells == {(0, 0): 1}
    popup.destroy()
