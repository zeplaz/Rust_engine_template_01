"""STU-VEH-PARTS leftovers and the vehicle side of STU-PAINT."""

import numpy as np
import pytest
from PIL import Image

from rust_engine_mcp import material_library as ml
from rust_engine_mcp import material_profiles as mp
from rust_engine_mcp import material_textures as mt
from rust_engine_mcp import vehicle_document as vd

from test_study_equipment import lab  # noqa: F401
from test_vehicle_document import garage  # noqa: F401
from test_vehicle_editor import machine, roles, show  # noqa: F401

pytest.importorskip("tkinter")
from art_pipeline_suite import vehicle_editor as ve  # noqa: E402

PID, RGB = "yard_green", (51, 102, 153)


@pytest.fixture
def shelf(tmp_path, monkeypatch):
    """A private repository with the shipped vehicles and one material of a known colour."""
    real = vd.grammar_dir()
    folder = tmp_path / "assets/configs/vehicles/grammar"
    folder.mkdir(parents=True)
    for path in real.glob("*.ron"):
        (folder / path.name).write_bytes(path.read_bytes())
    monkeypatch.setattr(vd, "grammar_dir", lambda: folder)
    monkeypatch.setattr(vd, "drafts_root", lambda: tmp_path / "assets/staging/artist_studio/VehicleShape")
    for module in (mp, mt, ml):
        monkeypatch.setattr(module, "repo_root", lambda: tmp_path)
    monkeypatch.setattr(mt, "PILOT_PROFILES", {})
    monkeypatch.setattr(mp, "PILOT_PROFILES", {})
    mt.texture_dir(PID).mkdir(parents=True)
    Image.new("RGB", (32, 32), RGB).save(mt.texture_dir(PID) / "albedo.png")
    return folder


# ---- STU-VEH-PARTS ---------------------------------------------------------------------------


def test_a_file_holding_another_vehicle_is_refused_with_the_reason(garage):  # noqa: F811
    (garage / "ural_01.ron").write_bytes((garage / "bus_01.ron").read_bytes())
    with pytest.raises(ValueError, match="named ural_01 but the vehicle inside it is called bus_01"):
        vd.VehicleDocument.open("ural_01")


def test_the_page_refuses_it_even_when_a_good_draft_exists(lab, garage, roles):  # noqa: F811
    doc = vd.VehicleDocument.open("ural_01")
    doc.set_part("cab", "size_m", 2.0, 1)
    doc.save_draft()
    (garage / "ural_01.ron").write_bytes((garage / "bus_01.ron").read_bytes())
    page = ve.open_vehicles(lab, "ural_01")
    page.update()
    assert page.doc is None and "called bus_01" in page.message.cget("text")
    assert "Open the game's file" not in page.banner_buttons
    said = [w.cget("text") for w in page.banner_bar.winfo_children() if w.winfo_class() == "Label"]
    assert said[0].startswith("✖ ural_01.ron cannot be read")


@pytest.mark.parametrize("reduced", [False, True])
def test_a_sweep_never_leaves_the_picture(lab, garage, roles, reduced):  # noqa: F811
    machine(garage)
    show(lab)
    page = ve.open_vehicles(lab, "excavator_01")
    for _ in range(3):
        page.update()
    poser = page.poser
    poser.reduced = lambda: reduced
    now = [0.0]
    poser.clock = lambda: now[0]

    def inside():
        page.draw(strip=False)
        scale, origin = page.frame
        points = np.concatenate([f[0] for f in vd.project(page.shown_quads(page.doc.value), page.facing)])
        at = points[:, :2] * scale + origin
        wide, tall = page.drawn_size
        assert at.min() >= 0 and at[:, 0].max() <= wide and at[:, 1].max() <= tall, (poser.pose(), at.min(0), at.max(0))
        return scale

    for facing in (2, 3, 0):
        page.face(facing)
        poser.sweep()
        sizes = {inside()}
        if reduced:
            while poser.sweeping:
                sizes.add(inside())
                poser.sweep()
        else:
            legs = 3 * len(poser.joints)
            for step in range(1, legs * 6):
                now[0] += 0.25
                if not poser.sweeping:
                    break
                poser.after_cancel(poser._job)
                poser._tick()
                if poser.sweeping:
                    sizes.add(inside())
            poser.stop()
        assert len(sizes) == 1, "the vehicle changed size during the sweep"


def test_at_150_percent_the_page_fits_1280_by_720(lab, garage, roles):  # noqa: F811
    machine(garage)
    top = lab.winfo_toplevel()
    if top.winfo_screenwidth() < 1280 or top.winfo_screenheight() < 720:
        pytest.skip("screen too small")
    before = top.tk.call("tk", "scaling")
    top.tk.call("tk", "scaling", before * 1.5)

    def walk(widget):
        for child in widget.winfo_children():
            yield child
            yield from walk(child)

    try:
        show(lab, 1280, 720)
        page = ve.open_vehicles(lab, "excavator_01")
        for _ in range(4):
            page.update()
        right, bottom = top.winfo_rootx() + top.winfo_width(), top.winfo_rooty() + top.winfo_height()
        for view in ("3D shape", "Role", "Check"):
            page.go(view)
            for _ in range(3):
                page.update()
            for w in walk(page):
                if not w.winfo_ismapped() or w.winfo_class() not in ("Button", "Radiobutton", "TEntry", "TCombobox"):
                    continue
                assert w.winfo_width() >= w.winfo_reqwidth() or w.winfo_class() == "TCombobox", (view, w)
                assert w.winfo_rootx() + w.winfo_width() <= right, (view, w)
                if ".!scrollableframe" not in str(w):
                    assert w.winfo_rooty() + w.winfo_height() <= bottom, (view, w)
        page.go("3D shape")
        page.update()
        art = next(w for w in walk(page.left) if w.winfo_class() == "Button" and w.cget("text").startswith("New art"))
        assert art.winfo_ismapped() and art.winfo_height() >= art.winfo_reqheight()
        assert art.winfo_rooty() + art.winfo_height() <= bottom
        assert page.canvas.winfo_height() >= 200 and page.layers.tree.winfo_height() >= 150
        print(f"parts list {page.layers.tree.winfo_height()} px, row {int(art.winfo_reqheight())} px")
    finally:
        top.tk.call("tk", "scaling", before)


# ---- STU-PAINT, vehicle side -----------------------------------------------------------------


def test_painting_takes_the_colour_keeps_the_link_and_undoes(shelf):
    doc = vd.VehicleDocument.open("civ_truck_01")
    start = doc.path.read_text(encoding="utf-8")
    alpha = doc.value["livery"]["glass"][3]
    assert doc.paint_from("glass", PID)
    assert doc.value["livery"]["glass"] == [0.2, 0.4, 0.6, alpha]
    assert doc.value["material_links"] == {"glass": PID}
    assert doc.changes()[-1] == f"material of glass: none → {PID}"
    assert doc.undo() and "material_links" not in doc.value and vd.to_ron(doc.value) == start
    assert doc.redo()
    assert doc.set_colour("glass", [1.0, 0.0, 0.0, alpha]) and "material_links" not in doc.value
    assert doc.undo() and doc.value["material_links"] == {"glass": PID}
    assert not [p for p in doc.problems() if p.blocks]
    doc.publish()
    text = doc.path.read_text(encoding="utf-8")
    assert f'    material_links: (\n        glass: "{PID}",\n    ),\n' in text
    assert vd.to_ron(vd.parse(text)) == text and vd.VehicleDocument.open("civ_truck_01").changes() == []


def test_a_material_that_is_gone_is_warned_about_and_does_not_block(shelf):
    doc = vd.VehicleDocument.open("civ_truck_01")
    doc.paint_from("body", PID)
    (mt.texture_dir(PID) / "albedo.png").unlink()
    warned = [p for p in doc.problems() if "no longer in the material library" in p.text]
    assert warned and not warned[0].blocks
    with pytest.raises(ValueError, match="no longer"):
        doc.paint_from("trim", PID)


def test_find_uses_names_the_painted_vehicle_published_drafted_and_open(shelf, lab):  # noqa: F811
    library = ml.MaterialLibrary()
    assert library.users(PID) == []
    truck = vd.VehicleDocument.open("civ_truck_01")
    truck.paint_from("body", PID)
    open_work = {ve.names("civ_truck_01"): truck.value}
    assert library.users(PID, open_work) == ["Open Civilian truck"]
    truck.save_draft()
    drafted = library.users(PID)
    assert drafted == ["assets/staging/artist_studio/VehicleShape/civ_truck_01.json"]
    bus = vd.VehicleDocument.open("bus_01")
    bus.paint_from("trim", PID)
    bus.publish()
    found = library.users(PID, open_work)
    assert "assets/configs/vehicles/grammar/bus_01.ron" in found
    with pytest.raises(ValueError, match="bus_01.ron"):
        library.delete(PID)
    rows = ve.vehicle_link_rows(lab, found)
    assert sorted(title for title, _command, _marked in rows) == ["Go to Bus", "Go to Civilian truck"]


def test_the_page_paints_a_part_opens_its_material_and_back_returns(shelf, lab, roles):  # noqa: F811
    show(lab)
    page = ve.open_vehicles(lab, "civ_truck_01")
    for _ in range(3):
        page.update()
    page.select("part:cab")
    page.update()

    def walk(widget):
        for child in widget.winfo_children():
            yield child
            yield from walk(child)

    def texts():
        return [str(w.cget("text")) for w in walk(page.fields) if w.winfo_class() in ("Label", "Button")]

    box = next(w for w in walk(page.fields) if w.winfo_class() == "TCombobox" and PID.replace("_", " ") in
               " ".join(w.cget("values")).lower())
    assert any("colour, not its texture" in t for t in texts())
    box.set(next(v for v in box.cget("values") if v.lower().replace(" ", "_").startswith(PID)))
    box.event_generate("<<ComboboxSelected>>")
    page.update()
    assert page.doc.value["material_links"] == {"trim": PID}  # the cab is painted with the trim colour
    assert "Open material" in texts()
    Image.new("RGB", (32, 32), (255, 0, 0)).save(mt.texture_dir(PID) / "albedo.png")
    page.build_fields()
    assert any("has changed since" in t for t in texts())
    next(w for w in walk(page.fields) if w.winfo_class() == "Button" and w.cget("text") == "Open material").invoke()
    lab.update()
    assert lab.section == "Materials" and lab.material_picked == PID
    lab.back_nav.invoke()
    for _ in range(3):
        lab.update()
    assert lab.section == "Vehicles" and lab.vehicle_page.part == "cab"
    lab.vehicle_page.travel(False)
    lab.update()
    assert "material_links" not in lab.vehicle_page.doc.value
    assert not lab.errors, lab.errors
