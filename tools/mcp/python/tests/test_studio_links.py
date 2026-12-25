"""Every kind opens through one call, Back returns to the same item, and the search box is keyboard only."""

from unittest.mock import Mock

import pytest

from art_pipeline_suite import studio_links, studio_search, studio_search_box
from rust_engine_mcp import game_catalog, material_library, studio_projects, vehicle_document
from rust_engine_mcp import study_equipment
from rust_engine_mcp.studio_projects import save_project

from test_study_equipment import lab, open_refinery, settle  # noqa: F401  (lab is a fixture)


@pytest.fixture(autouse=True)
def no_boxes(monkeypatch):
    shown = Mock()
    monkeypatch.setattr(studio_links, "messagebox", shown)
    return shown


def place(lab):
    place = studio_links._place(lab)
    return place["section"], place.get("item"), place.get("path")


def test_each_kind_opens_and_back_returns_to_the_same_item(lab, tmp_path, monkeypatch):
    path = tmp_path / "depot.json"
    save_project(path, "Building", "depot", open_refinery())
    monkeypatch.setattr(studio_projects, "list_projects", lambda: [(0, path, "Building", "depot")])
    materials = material_library.MaterialLibrary().ids()
    kit = next(iter(study_equipment.library()[1]))
    items = [("material", materials[0]), ("material", materials[1]), ("vehicle", vehicle_document.families()[0]),
             ("lamp", "paved/flooded"), ("lamp", "gravel/fallen"), ("role", game_catalog.row_ids()[0]),
             ("design", path), ("kit", kit)]
    lab.library()
    seen = [place(lab)]
    for kind, key in items:
        assert studio_links.open(lab, kind, key), (kind, key)
        settle(lab)
        seen.append(place(lab))
    assert lab.kit_doc.piece["piece_id"] == kit
    for expected in reversed(seen[:-1]):
        assert lab.shell.go_back()
        settle(lab)
        assert place(lab)[0] == expected[0]
        if expected[0] in ("Materials", "Vehicles", "Game buildings"):
            assert place(lab)[1] == expected[1]
    assert not lab.errors


def test_a_gone_item_says_so_and_stays(lab, no_boxes, tmp_path):
    lab.materials()
    settle(lab)
    before, trail = place(lab), list(lab.shell.trail)
    for kind, key in (("design", tmp_path / "gone.json"), ("kit", "no_such"), ("kit_draft", tmp_path / "no.json"),
                      ("material", "no_such"), ("vehicle", "no_such"), ("lamp", "paved/no"), ("role", "no_such")):
        assert not studio_links.open(lab, kind, key)
    assert (place(lab), lab.shell.trail) == (before, trail)
    assert no_boxes.showinfo.call_count == 7 and "no longer there" in no_boxes.showinfo.call_args.args[1]


def test_leaving_asks_through_the_page(lab, monkeypatch):
    lab.game_buildings()
    settle(lab)
    monkeypatch.setattr(lab.game_page, "confirm_discard", lambda: False)
    assert not studio_links.open(lab, "lamp", "paved/flooded")
    assert lab.section == "Game buildings"


def test_search_box_by_keyboard(lab, monkeypatch):
    root = lab.winfo_toplevel()
    root.geometry("1400x900+0+0")
    root.deiconify()
    lab.library()
    settle(lab)
    home = lab.navigation["Library"]
    home.focus_force()
    root.update()
    box = lab.search_box
    load = Mock(side_effect=studio_search.build)
    monkeypatch.setattr(box, "load", load)

    def press(key):
        box.entry.event_generate(key)
        root.update()

    box.focus_search()
    root.update()
    assert lab.focus_get() is box.entry
    for text in ("l", "lamp", "lamp motorway"):
        box.query.set(text)
    assert load.call_count == 1 and box.popup.winfo_ismapped()
    assert box.listing.get(0) == "STREET LAMPS" and box.listing.curselection() == (1,)
    press("<Up>")  # wraps to the last result, never onto the heading
    assert box.listing.curselection()[0] > 1
    press("<Down>")
    press("<Escape>")
    assert box.popup is None and lab.focus_get() is home
    box.focus_search()
    box.query.set("zzzz nothing")
    assert box.listing.get(0, "end") == ("Nothing matches",)
    box.query.set("lamp motorway fallen")
    press("<Return>")
    assert lab.section == "Street lamps" and lab.lamp_tier.get() == "motorway" and box.popup is None
    assert load.call_count == 1
    box.focus_search()  # the page changed, so the lists are read once more
    assert load.call_count == 2
    root.withdraw()
    assert not lab.errors
