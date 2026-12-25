"""STU-PAINT, kit side: a kit takes a library material the way the game reads it."""

import json

import pytest

from rust_engine_mcp import material_library as ml
from rust_engine_mcp import study_equipment as se

from test_kit_document import root  # noqa: F401
from test_kit_workspace import field, studio, walk  # noqa: F401
from test_study_equipment import lab  # noqa: F401

tk = pytest.importorskip("tkinter")
from tkinter import ttk  # noqa: E402

from art_pipeline_suite import kit_workspace as kw  # noqa: E402
from art_pipeline_suite import studio_related  # noqa: E402


def test_every_finish_has_its_own_name():
    names = [se.finish_label(m) for m in se.finish_choices()]
    assert len(names) == len(set(names))


def chooser(page, title):
    caption = next(w for w in walk(page.fields) if isinstance(w, tk.Label) and w.cget("text") == title)
    return next(w for w in caption.master.winfo_children() if isinstance(w, ttk.Combobox))


def test_a_picked_material_is_saved_found_linked_and_undone(studio, root, tmp_path, monkeypatch):  # noqa: F811
    page = kw.open_kits(studio, "cdu_column")
    page.update()
    # Two materials of one pack read the same from their ids: the list must still pick the right one.
    pid = next((m for m in se.finish_choices() if m.startswith("texture_0")), se.finish_choices()[-1])
    before = page.doc.piece.get("material")
    box = chooser(page, "Body finish")
    box.set(se.finish_label(pid))
    box.event_generate("<<ComboboxSelected>>")
    page.update()
    assert page.doc.piece["material"] == pid
    assert any(w.cget("text") == kw.LOOKS_NOTE for w in walk(page.fields) if isinstance(w, tk.Label))
    links = [title for title, _ in studio_related.links(studio)]
    assert any(t.startswith("Open material") and t.endswith("body finish") for t in links)

    library = ml.MaterialLibrary()
    monkeypatch.setattr(ml, "repo_root", lambda: root)
    assert library.users(pid, {"kit": page.doc.piece})[-1] == "Open kit"
    published = page.doc.publish("painted_column", root=root)
    found = library.users(pid)
    assert any(path.endswith(".ron") and "painted_column" in path for path in found), found
    assert published.endswith("painted_column")
    page.doc.save_draft("painted")
    assert any(path.endswith("kit.json") and "artist_studio" in path for path in library.users(pid))

    page.doc.undo()
    assert page.doc.piece.get("material") == before
