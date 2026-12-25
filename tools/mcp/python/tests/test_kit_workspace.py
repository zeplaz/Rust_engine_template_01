"""STU-KIT-WORKSPACE: the kit page edits, drafts, publishes and swaps through real widgets."""

from types import SimpleNamespace

import pytest

from rust_engine_mcp import equipment_variants as variants
from rust_engine_mcp import kit_document as kd
from rust_engine_mcp import process_kits as pk
from rust_engine_mcp import study_equipment as se
from rust_engine_mcp.study_instances import instances

from test_kit_document import root  # noqa: F401
from test_study_equipment import lab, open_refinery, settle  # noqa: F401

tk = pytest.importorskip("tkinter")
from tkinter import messagebox, ttk  # noqa: E402

from art_pipeline_suite import kit_workspace as kw  # noqa: E402


@pytest.fixture
def studio(lab, root, monkeypatch):  # noqa: F811
    """A Studio whose kit library and drafts live in a temporary folder."""
    for module in (pk, variants, kd):
        monkeypatch.setattr(module, "repo_root", lambda: root)
    real = pk.repo_root
    monkeypatch.setattr(pk, "finishes", lambda: frozenset(se_finishes))
    assert real() == root
    return lab


se_finishes = pk.finishes()


def walk(widget):
    for child in widget.winfo_children():
        yield child
        yield from walk(child)


def field(page, title):
    """The entry or list beside a caption."""
    caption = next(w for w in walk(page.fields) if isinstance(w, tk.Label) and w.cget("text") == title)
    return next(w for w in caption.master.winfo_children() if isinstance(w, ttk.Entry))


def type_in(page, title, text):
    entry = field(page, title)
    entry.delete(0, "end")
    entry.insert(0, text)
    entry.event_generate("<Return>")
    page.flush()
    page.update()


def two_flares():
    study = open_refinery()
    spots, pid = [], "flare_stack"
    for y in range(study.depth):
        for x in range(study.width):
            if len(spots) < 2 and se.placement_problem(study, x, y, pid, 0) is None:
                study = se.place(study, x, y, pid, 0)
                spots.append((x, y))
    assert len(spots) == 2
    return study


def test_page_edits_by_field_drag_and_menu_and_undo_returns_to_the_source(studio):
    page = kw.open_kits(studio, "cdu_column")
    page.update()
    start = page.doc.base["primitive"]
    type_in(page, "Diameter (m)", "2.5")
    assert page.doc.parts()[0]["shape"]["Column"]["d"] == 2.5
    type_in(page, "Diameter (m)", "wide")
    assert page.pending and page.doc.parts()[0]["shape"]["Column"]["d"] == 2.5
    page.pending.clear()
    page.add("parts", "Box")
    page.update()
    assert page.selected == ("parts", 2)
    scale, ox, oy = page._frame()
    x, y, _ = page.doc.parts()[2]["offset_m"]
    at = lambda mx, my: SimpleNamespace(x=ox + mx * scale, y=oy + my * scale)
    page.press(at(x, y))
    for step in (0.5, 1.0, 1.5):
        page.move(at(x + step, y))
    page.release(None)
    assert page.doc.parts()[2]["offset_m"][0] == x + 1.5
    page.travel(False)
    page.update()
    assert page.doc.parts()[2]["offset_m"][0] == x, "a drag is one undo step"
    while page.doc.can_undo:
        page.travel(False)
    page.update()
    assert page.doc.piece["primitive"] == start and not page.doc.dirty
    assert not studio.errors, studio.errors


def test_every_field_changes_only_its_own_value(studio):
    page = kw.open_kits(studio, "cdu_column")
    page.update()
    for group, index in (("parts", 0), ("parts", 1), ("ports", 0), ("lights", 0)):
        page.select(group, index)
        page.update()
        captions = [w.cget("text") for w in walk(page.fields) if isinstance(w, tk.Label)
                    and any(type(c) is ttk.Entry for c in w.master.winfo_children())]
        assert len(captions) == len(set(captions))
        if group != "parts" or index:  # The kit's own fields are the same for every row.
            captions = captions[:captions.index("Width (bays)")]
        for title in captions:
            before = page.doc.changes(), str(page.doc.piece)
            old = field(page, title).get()
            new = "renamed" if title in ("ID", "Resource ID") else str(int(float(old or 0)) + 1)
            type_in(page, title, new)
            assert field(page, title).get() == new, title
            assert str(page.doc.piece) != before[1], title
            page.travel(False)
            page.update()
            assert field(page, title).get() == old and str(page.doc.piece) == before[1], title
    assert not studio.errors, studio.errors


def test_problem_blocks_publishing_and_selects_its_part(studio):
    page = kw.open_kits(studio, "cdu_column")
    page.slug.set("wide")
    page.doc.move("parts", 1, 40, 4)
    page.refresh()
    assert str(page.publish_button.cget("state")) == "disabled"
    page.problem_list.selection_set(0)
    page.pick_problem(None)
    assert page.selected == ("parts", 1)


def test_draft_reopens_from_the_kit_list(studio, monkeypatch):
    page = kw.open_kits(studio, "cdu_column")
    page.add("lights", "Beacon")
    page.update()
    page.name.set("Column with beacon")
    assert page.save()
    page.leave()
    chooser = studio.kit_page
    assert isinstance(chooser, kw.KitChooser) and "Column with beacon" in chooser.listing.get(0)
    chooser.open()
    assert len(studio.kit_doc.piece["lights"]) == 2 and not studio.kit_doc.dirty
    studio.kit_page.add("lights", "Flood")
    monkeypatch.setattr(messagebox, "askyesnocancel", lambda *_a, **_k: None)
    studio.kit_page.leave()
    assert studio.kit_doc is not None, "cancel keeps the unsaved kit open"
    monkeypatch.setattr(messagebox, "askyesnocancel", lambda *_a, **_k: False)
    assert kw.confirm_leave(studio)


def test_updating_a_kit_swaps_only_the_chosen_piece(studio):
    studio.commit(two_flares(), rebuild=True)
    settle(studio)
    first, second = [iid for iid, row in instances(studio.drafts["Building"]) if row[2] == "flare_stack"]
    page = kw.open_kits(studio, "flare_stack", first)
    page.update()
    assert page.swaps[first].get() and not page.swaps[second].get()
    type_in(page, "Workers", "2")
    type_in(page, "Clearance (bays)", "0")
    page.slug.set("crewed")
    assert str(page.publish_button.cget("state")) == "disabled", "smaller clearance needs consent"
    page.accept_clearance.set(True)
    page.gate()
    page.publish()
    placed = dict(instances(studio.drafts["Building"]))
    assert placed[first][2] == "flare_stack__crewed" and placed[second][2] == "flare_stack"
    assert studio.kit_doc.base["piece_id"] == "flare_stack__crewed" and not studio.kit_doc.dirty
    studio.travel(False)
    assert {row[2] for _, row in instances(studio.drafts["Building"]) if "flare" in row[2]} == {"flare_stack"}
    assert not studio.errors, studio.errors


def test_a_locked_equipment_layer_refuses_the_swap_and_the_page_says_so(studio, monkeypatch):
    from art_pipeline_suite import design_lab

    monkeypatch.setattr(design_lab.messagebox, "showinfo", lambda *_a, **_k: None)
    studio.commit(two_flares(), rebuild=True)
    settle(studio)
    first = next(iid for iid, row in instances(studio.drafts["Building"]) if row[2] == "flare_stack")
    before = studio.drafts["Building"]
    monkeypatch.setattr(studio.plan.layers, "locked", lambda key: key == "equipment")
    page = kw.open_kits(studio, "flare_stack", first)
    type_in(page, "Workers", "2")
    page.slug.set("held")
    page.gate()
    page.publish()
    said = studio.kit_page.message.cget("text")
    assert studio.drafts["Building"] == before
    assert "Equipment layer is locked" in said and "Swapped" not in said, said


def test_library_button_opens_the_kit_page_for_the_placed_piece(studio):
    from art_pipeline_suite.equipment_library import open_library

    studio.commit(two_flares(), rebuild=True)
    settle(studio)
    study = studio.drafts["Building"]
    iid, row = next((i, r) for i, r in instances(study) if r[2] == "flare_stack")
    win = open_library(studio, study.equipment.index(row))
    next(w for w in walk(win) if isinstance(w, tk.Button) and "this kit" in w.cget("text")).invoke()
    assert not win.winfo_exists() and studio.section == kw.SECTION
    assert studio.kit_page.swaps[iid].get()
    assert not studio.errors, studio.errors


def draws(page):
    return len(page.plan.find_all()), len(page.view.find_all())


def part_key(page, index, group="parts"):
    return page._key(group, index)


def test_layer_rows_hold_every_group_and_selecting_fields_shows_them(studio):
    page = kw.open_kits(studio, "cdu_column")
    page.update()
    tree = page.layers.tree
    assert list(tree.get_children()) == ["parts", "ports", "outlets", "lights", "fields"]
    assert len(tree.get_children("parts")) == len(page.doc.parts())
    page.pick_row("fields#simulation")
    page.update()
    captions = [w.cget("text") for w in walk(page.fields) if isinstance(w, tk.Label)]
    assert "Workers" in captions and "Width (bays)" not in captions
    assert str(page.remove_button.cget("state")) == "disabled"
    before = str(page.doc.piece)
    page.remove(), page.duplicate(), page.nudge(1, 0)
    page.pick_row("parts")
    page.remove()
    assert str(page.doc.piece) == before and "Pick one" in page.message.cget("text")
    page.pick_row(part_key(page, 1))
    assert page.selected == ("parts", 1) and page.focus_row is None
    assert not studio.errors, studio.errors


def test_hidden_rows_are_not_drawn_or_picked_but_still_checked_and_saved(studio):
    page = kw.open_kits(studio, "cdu_column")
    page.update()
    scale, ox, oy = page._frame()
    x, y, _ = page.doc.parts()[1]["offset_m"]
    page.select("parts", 1)
    assert page._hit(ox + x * scale, oy + y * scale) == ("parts", 1)
    before, piece = draws(page), str(page.doc.piece)
    page.layers.toggle_show(part_key(page, 1))
    assert draws(page)[0] == before[0] - 1 and draws(page)[1] < before[1]
    assert page._hit(ox + x * scale, oy + y * scale) != ("parts", 1)
    page.nudge(1, 0)
    assert str(page.doc.piece) == piece and "Hidden" in page.message.cget("text")
    page.layers.toggle_show("lights")
    assert page._hit(ox + page.doc.rows("lights")[0]["local_m"][0] * scale,
                     oy + page.doc.rows("lights")[0]["local_m"][1] * scale) != ("lights", 0)
    page.doc.move("parts", 1, 40, 4)
    page.refresh()
    assert any(p.index == 1 for p in page.problems), "checks use the whole kit"
    page.travel(False)
    page.update()
    page.name.set("Hidden rows")
    assert page.save()
    assert str(kd.open_draft(page.doc.path).piece) == piece, "saving keeps hidden rows and no view state"
    page.doc.set_field("game_height_m", 30.0)
    page.refresh()
    page.slug.set("tall")
    page.publish()
    published = studio.kit_doc.piece
    assert len(published["primitive"]["Group"]) == 2 and published["ports"] and published["lights"]
    assert studio.kit_page.layers.view.hidden, "the view stays with the published kit"


def test_locked_rows_cannot_be_moved_removed_or_resized_away(studio):
    page = kw.open_kits(studio, "cdu_column")
    page.update()
    page.select("parts", 1)
    page.layers.toggle_lock("parts")
    page.update()
    before = str(page.doc.piece)
    scale, ox, oy = page._frame()
    x, y, _ = page.doc.parts()[1]["offset_m"]
    at = lambda mx, my: SimpleNamespace(x=ox + mx * scale, y=oy + my * scale)
    page.press(at(x, y))
    page.move(at(x + 1, y))
    page.release(None)
    assert "Locked" in page.message.cget("text")
    w, d = (n * pk.BAY_M for n in page.doc.piece["footprint_bays"])
    page.press(at(w, d))
    page.move(at(w + 8, d))
    page.release(None)
    page.nudge(1, 0)
    page.remove()
    page.layers.tree.event_generate("<Delete>")
    page.update()
    assert str(page.doc.piece) == before and "Locked" in page.message.cget("text")
    assert str(page.remove_button.cget("state")) == "disabled"
    for title in ("Across (m)", "Width (bays)"):
        assert str(field(page, title).cget("state")) == "disabled", title
    assert any(isinstance(w_, tk.Label) and "Locked" in w_.cget("text") for w_ in walk(page.fields))
    page.layers.toggle_lock("parts")
    page.update()
    page.nudge(1, 0)
    assert str(page.doc.piece) != before
    assert not studio.errors, studio.errors


def test_layer_state_follows_its_row_and_survives_leaving_the_page(studio):
    page = kw.open_kits(studio, "cdu_column")
    page.add("parts", "Box")
    page.update()
    box = part_key(page, 2)
    page.layers.toggle_lock(box)
    page.update()
    page.select("parts", 0)
    page.remove()
    page.update()
    assert part_key(page, 1) == box and page.layers.locked(box) and not page.layers.locked(part_key(page, 0))
    studio.select("Building", "Plan")
    settle(studio)
    page = kw.open_kits(studio)
    page.update()
    assert page.layers.locked(box)
    page.travel(False)
    page.update()
    page.travel(False)
    page.update()
    assert box not in page.layers.view.locked, "state goes with a row that disappears"
    assert not studio.errors, studio.errors
