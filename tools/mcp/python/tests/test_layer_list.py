"""STU-LAYERS: the shared layer list folds, hides, locks and shows alone by mouse and keyboard."""

import time
from types import SimpleNamespace

import pytest

tk = pytest.importorskip("tkinter")

from art_pipeline_suite import design_lab as ui  # noqa: E402
from art_pipeline_suite.layer_list import LayerList, LayerView, Row, RowKeys  # noqa: E402

VEHICLE = [Row("hull", "Hull"), Row("turret", "Turret", "hull", "#70e0c3"), Row("gun", "Gun", "turret", mark="*"),
           Row("wheels", "Wheels")]


@pytest.fixture
def root():
    try:
        window = tk.Tk()
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    window.geometry("360x460+0+0")
    yield window
    window.destroy()


def make(root, rows=VEHICLE, **kwargs):
    seen = []
    layers = LayerList(root, ui, on_select=lambda k: seen.append(("select", k)),
                       on_visibility=lambda: seen.append("visibility"),
                       on_lock=lambda: seen.append("lock"), **kwargs)
    layers.pack(fill="both", expand=True)
    layers.set_rows(rows, "hull")
    root.update()
    layers.tree.focus_force()
    root.update()
    return layers, seen


def press(layers, key, **kwargs):
    layers.tree.event_generate(key, **kwargs)
    layers.update()


def cells(layers, key):
    return tuple(layers.tree.set(key, c) for c in ("show", "lock", "only"))


def test_arrows_move_fold_and_step_between_levels(root):
    layers, seen = make(root)
    press(layers, "<Right>")
    assert layers.selected == "turret", "Right on an open group steps in"
    press(layers, "<Down>")
    assert layers.selected == "gun" and ("select", "gun") in seen
    press(layers, "<Left>")
    assert layers.selected == "turret", "Left on a row without children goes to its parent"
    press(layers, "<Left>")
    assert "turret" in layers.view.folded and not layers.tree.bbox("gun")
    press(layers, "<Down>")
    assert layers.selected == "wheels", "a folded group is skipped"
    layers.set_rows(VEHICLE, "hull")
    root.update()
    assert not layers.tree.bbox("gun"), "folding survives a refill"
    layers.select("gun")
    root.update()
    assert layers.tree.bbox("gun") and "turret" not in layers.view.folded


def test_keys_toggle_and_parents_apply_to_children_in_shape_and_words(root):
    layers, seen = make(root)
    press(layers, "<KeyPress-h>")
    assert [layers.hidden(k) for k in ("hull", "turret", "gun", "wheels")] == [True, True, True, False]
    assert cells(layers, "hull")[0] == "○ off" and cells(layers, "gun")[0] == "◌ off"
    assert layers.state_text("gun") == "Gun: hidden with Hull, not locked."
    press(layers, "<KeyPress-l>")
    assert layers.locked("gun") and cells(layers, "gun")[1] == "▣ yes" and cells(layers, "hull")[1] == "■ yes"
    assert "Hull" in layers.lock_reason("gun") and not layers.lock_reason("wheels")
    assert seen == ["visibility", "lock"]
    layers.select("turret")
    press(layers, "<KeyPress-s>")
    assert [layers.hidden(k) for k in ("hull", "turret", "gun", "wheels")] == [True, False, False, True]
    assert cells(layers, "turret") == ("● on", "▣ yes", "◆ yes")
    press(layers, "<KeyPress-S>")
    assert layers.view.alone is None and layers.hidden("turret"), "the parent is still hidden"
    press(layers, "<KeyPress-s>")
    layers.toggle_show("wheels")
    assert layers.view.alone is None and not layers.hidden("wheels"), "H on a row hidden by Only shows it"
    for word in ("Arrows", "H show", "L lock", "S show alone"):
        assert word in layers.tip
    assert "F2" not in layers.tip


def test_mouse_toggles_cells_without_moving_the_selection(root):
    layers, _ = make(root)
    for column, state in (("show", "hidden"), ("lock", "locked"), ("only", "alone")):
        x, y, w, h = layers.tree.bbox("wheels", column)
        assert layers._click(SimpleNamespace(x=x + w // 2, y=y + h // 2)) == "break"
        kept = getattr(layers.view, state)
        assert kept == "wheels" if state == "alone" else "wheels" in kept
    assert layers.selected == "hull"
    menu = layers.menu_for("wheels")
    assert [menu.entrycget(i, "label") for i in range(3)] == ["Show", "Unlock", "Show all"]


def test_each_toggle_is_optional_and_an_unused_column_is_left_out(root):
    rows = [Row("chassis", "Chassis", lock=False, only=False),
            Row("points", "Attach points", "chassis", show=False, lock=False, only=False),
            Row("boom", "Boom", "chassis", lock=False),
            Row("stick", "Stick", "boom", lock=False),
            Row("bucket", "Bucket", "stick", lock=False)]
    layers, seen = make(root)
    layers.set_rows(rows, "bucket")
    root.update()
    assert tuple(str(c) for c in layers.tree.cget("displaycolumns")) == ("show", "only")
    indent = [layers.tree.bbox(k, "#0") for k in ("chassis", "boom", "stick", "bucket")]
    assert all(indent), "four levels, all open"
    layers.toggle_lock("boom")
    layers.toggle_show("points")
    assert not layers.view.locked and not layers.view.hidden and not seen
    assert cells(layers, "chassis")[1:] == ("", "") and cells(layers, "points") == ("", "", "")
    x, y, w, h = layers.tree.bbox("boom", "only")
    assert layers._click(SimpleNamespace(x=x + w // 2, y=y + h // 2)) == "break"
    assert layers.view.alone == "boom", "a click finds its column when one is left out"
    assert layers.state_text("stick") == "Stick: shown (showing only Boom)."
    assert [layers.menu_for("chassis").entrycget(0, "label")] == ["Hide"]
    assert layers.menu_for("chassis").index("end") == 0


def test_state_is_dropped_for_rows_that_disappear_and_kept_between_lists(root):
    view = LayerView()
    layers, _ = make(root, view=view)
    layers.toggle_show("gun")
    layers.toggle_lock("wheels")
    layers.toggle_alone("turret")
    layers.destroy()
    layers, _ = make(root, view=view)
    assert layers.hidden("gun") and layers.locked("wheels")
    layers.set_rows(VEHICLE[:1] + VEHICLE[3:])
    assert view.hidden == set() and view.alone is None and view.locked == {"wheels"}


def test_optional_rename_and_reorder(root):
    named, moved = [], []
    layers, _ = make(root, on_rename=lambda k, t: named.append((k, t)), on_reorder=lambda k, s: moved.append((k, s)))
    press(layers, "<F2>")
    layers.editor.delete(0, "end")
    layers.editor.insert(0, "Body")
    layers.editor.focus_force()
    root.update()
    layers.editor.event_generate("<Return>")
    root.update()
    assert named == [("hull", "Body")] and layers.editor is None
    press(layers, "<Alt-Down>")
    assert moved == [("hull", 1)] and "F2" in layers.tip and "Alt" in layers.tip


def test_row_keys_follow_rows_through_edits_and_removal():
    ids = RowKeys()
    a, b, c = ({"n": n} for n in "abc")
    first = ids.keys("parts", [a, b, c])
    assert ids.keys("parts", [a, {"n": "moved"}, c]) == first
    assert ids.keys("parts", [{"n": "moved"}, c]) == first[1:]
    again = ids.keys("parts", [{"n": "moved"}, dict(c), c])
    assert again[:2] == first[1:] and again[2] not in first


def test_200_rows_refill_and_toggle_without_delay(root):
    rows = [Row(f"layer{i}", f"Layer {i}") for i in range(8)]
    rows += [Row(f"row{i}", f"Row {i}", f"layer{i % 8}", "#f2b866") for i in range(192)]
    layers, _ = make(root, rows[:1])
    layers.set_rows(rows, "layer0")
    root.update()
    times = {}
    for name, action in (("refill", lambda: layers.set_rows(rows, "row100")),
                         ("toggle", lambda: layers.toggle_show("layer3"))):
        start = time.perf_counter()
        action()
        root.update()
        times[name] = time.perf_counter() - start
    print("200 rows, ms:", {k: round(v * 1000, 1) for k, v in times.items()})
    assert max(times.values()) < 0.1
