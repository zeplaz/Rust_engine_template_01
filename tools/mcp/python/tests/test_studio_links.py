"""Every kind opens through one call, Back returns to the same item, and the search box is keyboard only."""

import threading
import time
from dataclasses import replace
from unittest.mock import Mock

import pytest

from art_pipeline_suite import studio_links, studio_related, studio_search, studio_search_box
from rust_engine_mcp import game_catalog, kit_document, material_library, studio_projects, vehicle_document
from rust_engine_mcp import study_equipment
from rust_engine_mcp.studio_projects import save_project
from rust_engine_mcp.study_plan import paint_bay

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
    box.changed()  # drop anything read ahead before the counting load was in place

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
    (said,) = box.listing.get(0, "end")
    assert said.startswith("Nothing matches “zzzz nothing” in designs") and "building roles" in said
    box.query.set("lamp motorway fallen")
    press("<Return>")
    assert lab.section == "Street lamps" and lab.lamp_tier.get() == "motorway" and box.popup is None
    assert load.call_count == 1
    box.focus_search()  # the page changed, so the lists are read once more
    assert load.call_count == 2
    root.withdraw()
    assert not lab.errors


def test_every_link_opens_and_back_returns_to_the_same_item(lab, tmp_path, monkeypatch):
    monkeypatch.setattr(kit_document, "drafts_root", lambda: tmp_path / "kits")
    monkeypatch.setattr(vehicle_document, "drafts_root", lambda: tmp_path / "vehicle_drafts")
    finish = next(m for m in study_equipment.finish_choices() if m in material_library.MaterialLibrary().ids())
    study = open_refinery()
    study = replace(study, surface=replace(study.surface, material=finish))
    study = paint_bay(study, 1, 6, study_equipment.BRUSH_PREFIX + "cdu_column")
    study = study_equipment.set_finish(study, 1, 6, "cdu_column", finish)
    role = next(r for r in game_catalog.row_ids() if r == study.catalog_id)
    path = tmp_path / "depot.json"
    save_project(path, "Building", "depot", study)
    monkeypatch.setattr(studio_projects, "list_projects", lambda: [(0, path, "Building", "depot")])
    lab.activate("Building", study, path, "depot")
    settle(lab)

    def plan():
        lab.editor()
        lab.select("Building", "Plan")
        lab.plan.cursor = (1, 6)

    def role_step():
        lab.editor()
        lab.select("Building", "Role & Game Link")

    def vehicle():
        lab.vehicles("bus_01")
        lab.vehicle_docs["bus_01"].paint_from("body", finish)

    def kit():
        assert studio_links.open(lab, "kit", "cdu_column")
        lab.kit_doc.set_field("material", finish)

    origins = {"plan": plan, "role": role_step, "kit": kit, "vehicle": vehicle, "material": lambda: lab.materials(finish),
               "catalogue": lambda: lab.game_buildings(role)}
    followed = {}
    for name, go in origins.items():
        go()
        settle(lab)
        here = place(lab)
        texts = [text for text, _ in studio_related.links(lab)]
        assert texts, name
        followed[name] = texts
        held = getattr(lab, "kit_doc", None)
        for text in texts:
            lab.kit_doc = held  # an earlier link may have opened another kit
            dict(studio_related.links(lab))[text]()
            settle(lab)
            assert lab.shell.go_back(), (name, text)
            settle(lab)
            assert place(lab)[0] == here[0], (name, text)
            if here[0] != "Create":
                assert place(lab)[1:] == here[1:], (name, text)
            else:
                assert lab.paths["Building"] == path, (name, text)
    said = {name: " | ".join(texts) for name, texts in followed.items()}
    assert "Edit this kit" in said["plan"] and "Open material" in said["plan"]
    assert f"Open role {role}" in said["role"]
    assert "Open material" in said["kit"] and "Show on plan" in said["kit"]
    for words in ("Open design depot", "Open kit", "Use on kit", "open design that uses it"):
        assert words in said["material"], words
    assert "Open material" in said["vehicle"]
    assert "Open vehicle" in said["material"] and "Use on vehicle" in said["material"]
    assert "Back to role step" in said["catalogue"]
    assert "Open vehicle role Light freight" in said["role"] and "Open vehicle role Passengers" in said["vehicle"]
    assert not lab.errors


def test_a_vehicle_role_opens_and_links_on_to_its_holder(lab, tmp_path, monkeypatch):
    monkeypatch.setattr(vehicle_document, "drafts_root", lambda: tmp_path / "vehicle_drafts")
    assert studio_links.open(lab, "vehicle_role", "cargo_heavy")
    settle(lab)
    page = lab.vehicle_page
    assert page.view.get() == "Role" and page.role_panel.role == "cargo_heavy"
    assert page.role_panel.pick("cargo_light")
    rows = dict(studio_related.links(lab))
    text = next(t for t in rows if t.startswith("Open vehicle role Light freight"))
    rows[text]()
    settle(lab)
    assert lab.vehicle_page.family == lab.role_doc.family("cargo_light")
    assert lab.vehicle_page.role_panel.role == "cargo_light"
    assert lab.shell.go_back()
    settle(lab)
    assert lab.vehicle_page.view.get() == "Role" and lab.vehicle_page.role_panel.role == "cargo_light"
    popup = studio_related.open_links(lab)
    assert all(item.cget("text").endswith(studio_related.ARROW) for item in popup.items)
    popup.close()
    assert not lab.errors


def test_every_search_kind_has_a_picture(tmp_path):
    path = tmp_path / "depot.json"
    save_project(path, "Building", "depot", open_refinery())
    for kind, key in (("vehicle", "civ_truck_01"), ("vehicle_role", "cargo_light"),
                      ("material", material_library.MaterialLibrary().ids()[0]), ("lamp", "paved/flooded"),
                      ("design", path), ("role", game_catalog.row_ids()[0])):
        image = studio_search_box.preview_of(kind, key)
        assert 0 < max(image.size) <= studio_search_box.PREVIEW_PX, kind


def test_links_button_lists_them_and_says_when_there_are_none(lab):
    root = lab.winfo_toplevel()
    root.geometry("1400x900+0+0")
    root.deiconify()
    lab.street_lamps()
    settle(lab)
    lab.links_button.focus_force()
    root.update()
    popup = studio_related.open_links(lab)
    assert [item.cget("text") for item in popup.items] == [studio_related.NOTHING]
    popup.close()
    root.update()
    assert lab.focus_get() is lab.links_button
    root.withdraw()


def test_lists_are_read_ahead_without_holding_the_window(lab, monkeypatch):
    release, box = threading.Event(), lab.search_box
    built = studio_search.build()

    def slow():
        release.wait(10)
        return built

    load = Mock(side_effect=slow)
    monkeypatch.setattr(box, "load", load)
    root = lab.winfo_toplevel()
    root.geometry("1400x900+0+0")
    root.deiconify()
    lab.library()
    settle(lab)
    box.read_ahead()
    box.focus_search()
    box.query.set("lamp motorway")
    root.update()
    assert box.listing.get(0, "end") == (studio_search_box.READING,)  # typing works while it reads
    release.set()
    deadline = time.monotonic() + 5
    while box.listing.get(0) == studio_search_box.READING and time.monotonic() < deadline:
        root.update()
    assert box.listing.get(0) == "STREET LAMPS" and load.call_count == 1
    box.escape()
    root.withdraw()


def test_a_saved_file_is_read_again_without_leaving_the_page(lab, tmp_path, monkeypatch):
    monkeypatch.setattr(kit_document, "drafts_root", lambda: tmp_path / "kits")
    box = lab.search_box
    box._refresh(check=True)
    assert not box.index.query("night flare")
    kit_document.KitDocument.new("refinery").save_draft("Night flare")
    box._refresh(check=True)
    assert box.index.query("night flare")
