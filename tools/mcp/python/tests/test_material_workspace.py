"""STU-MAT-EDITOR: the material page and the wall editor through real widgets."""

import time

import pytest

from rust_engine_mcp import material_textures as mt

from test_material_library import disk, root  # noqa: F401
from test_study_equipment import lab, settle  # noqa: F401
from test_kit_workspace import two_flares, type_in, walk

tk = pytest.importorskip("tkinter")
from tkinter import messagebox, simpledialog, ttk  # noqa: E402

from art_pipeline_suite import material_workspace as mw  # noqa: E402


@pytest.fixture
def page(lab, root):  # noqa: F811
    page = mw.open_materials(lab, "brick_red_01")
    page.update()
    return page


def wait(page):
    end = time.time() + 20
    while page.busy and time.time() < end:
        page.update()
        time.sleep(.01)
    assert not page.busy
    page.update()


def test_every_setting_changes_only_itself_and_undo_returns(page):
    library = page.library
    before = library.fields("brick_red_01")
    for title, key, text, value in (("Seed", "seed", "77", 77), ("Roughness (0 to 1)", "roughness_base", "0.3", .3),
                                    ("Metallic (0 to 1)", "metallic", "0.4", .4), ("Name", "label", "Mill", "Mill")):
        type_in(page, title, text)
        assert library.fields("brick_red_01") == {**before, key: value}
        page.travel(False)
        page.update()
        assert library.fields("brick_red_01") == before
    type_in(page, "Seed", "many")
    assert page.pending and not library.dirty()


def test_save_asks_before_replacing_a_picture_and_keeps_it_on_no(page, root, monkeypatch):  # noqa: F811
    from PIL import Image
    albedo = mt.texture_dir("brick_red_01") / "albedo.png"
    Image.new("RGB", (32, 32), (1, 2, 3)).save(albedo)
    mine = albedo.read_bytes()
    type_in(page, "Seed", "77")
    for answer in (None, False, True):
        monkeypatch.setattr(messagebox, "askyesnocancel", lambda *_a, **_k: answer)
        page.save()
        wait(page)
        assert (albedo.read_bytes() == mine) is (answer is not True)
        assert page.library.dirty("brick_red_01") is (answer is None)
        if answer is False:
            # After reloading the external picture, the generator is hidden. Simulate a pending
            # generator edit from another control and check that replacement still requires consent.
            assert not any(isinstance(w, tk.Label) and w["text"] == "Seed" for w in walk(page.fields))
            page.library.set_field("brick_red_01", "seed", 78)


def test_duplicate_rename_and_delete_from_the_buttons(page, monkeypatch):
    for ask, action, expected in (("mill_brick", page.duplicate, "mill_brick"), ("yard_brick", page.rename, "yard_brick")):
        monkeypatch.setattr(simpledialog, "askstring", lambda *_a, **_k: ask)
        action()
        wait(page)
        assert page.pid == expected and page.listing.exists(expected)
    assert not page.listing.exists("mill_brick")
    monkeypatch.setattr(messagebox, "askyesno", lambda *_a, **_k: True)
    page.delete()
    wait(page)
    assert not page.listing.exists("yard_brick")
    page.pid = "brick_red_01"
    page.populate()
    page.delete()
    wait(page)
    assert "Built-in" in page.message.cget("text") and page.listing.exists("brick_red_01")


def test_using_a_material_changes_the_draft_and_can_be_undone(lab):  # noqa: F811
    study = two_flares()
    lab.commit(study)
    page = mw.open_materials(lab, "paint_oxide_red_01")
    page.fill_use_menu()
    page.use_menu.invoke(0)
    assert lab.drafts["Building"].surface.material == "paint_oxide_red_01"
    first = page.use_menu.index("end") - len(study.equipment) + 1
    page.use_menu.invoke(first + 1)
    x, y, pid = study.equipment[1][:3]
    assert lab.drafts["Building"].finishes[-1][:4] == (x, y, pid, "paint_oxide_red_01")
    lab.undo.invoke()
    lab.undo.invoke()
    assert lab.drafts["Building"].surface == study.surface and lab.drafts["Building"].finishes == study.finishes


def test_leaving_with_unsaved_settings_offers_to_save(page, lab, monkeypatch):  # noqa: F811
    type_in(page, "Seed", "77")
    for answer, left, dirty in ((None, False, True), (False, True, True), (True, True, False)):
        monkeypatch.setattr(messagebox, "askyesnocancel", lambda *_a, **_k: answer)
        assert mw.confirm_leave(lab) is left and page.library.dirty() is dirty


def test_wall_edits_survive_picking_another_wall(lab):  # noqa: F811
    from art_pipeline_suite.design_lab import CHANNELS, SURFACES
    from art_pipeline_suite.study_material_editor import open_editor
    from rust_engine_mcp.study_wall_finish import WINDOWS

    settle(lab)
    assert not lab.draft.wall_finishes
    open_editor(lab, SURFACES, CHANNELS)
    win = lab.material_editor
    win.transient("")
    win.deiconify()
    win.update()
    plan = next(w for w in win.winfo_children() if isinstance(w, tk.Canvas))
    style = next(w for w in walk(win) if isinstance(w, ttk.Combobox) and tuple(w.cget("values")) == tuple(WINDOWS))
    lines = [i for i in plan.find_all() if plan.type(i) == "line"]

    def click(item):
        x0, y0, x1, y1 = plan.coords(item)
        plan.event_generate("<Button-1>", x=round((x0 + x1) / 2), y=round((y0 + y1) / 2))
        win.update()

    style.set("Ribbon")
    click(lines[-1])
    assert style.get() == "Inherited"
    next(w for w in walk(win) if isinstance(w, ttk.Button) and w.cget("text") == "Update draft").invoke()
    assert [row[4].window for row in lab.draft.wall_finishes] == ["Ribbon"]


def test_find_uses_names_an_unsaved_vehicle_and_links_to_it(page, lab, monkeypatch):  # noqa: F811
    from types import SimpleNamespace

    from art_pipeline_suite import studio_shell
    from art_pipeline_suite.vehicle_editor import names

    family, shown = "bus_01", []
    doc = SimpleNamespace(family=family, dirty=True, value={"material_links": {"body": "brick_red_01"}})
    monkeypatch.setattr(lab, "vehicle_docs", {family: doc}, raising=False)
    monkeypatch.setattr(studio_shell, "open_popup", lambda _control, rows: shown.extend(rows))
    page.find_uses()
    end = time.time() + 20
    while page.message["text"] == "Searching…" and time.time() < end:
        page.update()
        time.sleep(.01)
    assert f"Open {names(family)}" in page.message["text"]
    assert f"Go to {names(family)}" in [row[0] for row in shown]
    doc.dirty = False
    assert names(family) not in page.drafts()

def test_an_unsaved_kit_counts_as_a_user_of_its_material(page, lab, monkeypatch):  # noqa: F811
    from rust_engine_mcp import kit_document as kd

    doc = kd.KitDocument.new("refinery")
    monkeypatch.setattr(lab, "kit_doc", doc, raising=False)
    before = set(page.drafts())
    doc.piece["material"] = "brick_red_01"
    added = set(page.drafts()) - before
    assert doc.dirty and len(added) == 1
    assert any(added.copy().pop() in row for row in page.library.users("brick_red_01", page.drafts()))
