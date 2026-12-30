"""STU-ROLE-EDIT: the role document and its panel."""

import re

import pytest

from rust_engine_mcp import vehicle_document as vd
from rust_engine_mcp import vehicle_roles as vr
from rust_engine_mcp.paths import repo_root

from test_vehicle_document import garage  # noqa: F401

ROWS = (
    ("cargo_light", "civ_truck_01", "truck"), ("cargo_heavy", "ural_01", "truck"), ("passenger", "bus_01", "bus"),
    ("rail_engine", "train_engine_01", "train_engine"), ("rail_wagon", "train_wagon_01", "train_wagon"),
    ("unit_armor", "mbt_01", "armor"), ("unit_mechanized", "ifv_01", "ifv"), ("unit_artillery", "spg_01", "spg"),
    ("unit_air_defense", "aa_01", "aa"), ("unit_recon", "recon_01", "recon"),
    ("unit_engineer", "ural_01", "truck, dozer, excavator, loader, grader"),
    ("machine_dozer", "dozer_01", "dozer"), ("machine_excavator", "excavator_01", "excavator"),
    ("machine_loader", "loader_01", "loader"), ("machine_grader", "grader_01", "grader"),
    ("fire_engine", "fire_engine_01", "truck"))
TEXT = "// Looks only.\n(\n    schema_version: 1,\n    roles: [\n" + "".join(
    f'        (id: "{i}", family: "{f}", kinds: [{k}]), // {i} (keep)\n' for i, f, k in ROWS) + "    ],\n)\n"


@pytest.fixture
def roles(tmp_path, garage, monkeypatch):  # noqa: F811
    """The first role file and a second truck, in a private folder."""
    file = tmp_path / "vehicle_roles.ron"
    file.write_bytes(TEXT.encode())
    monkeypatch.setattr(vr, "path", lambda: file)
    truck = (garage / "civ_truck_01.ron").read_text(encoding="utf-8")
    (garage / "truck_b.ron").write_text(truck.replace('"civ_truck_01"', '"truck_b"'), encoding="utf-8")
    return file


def test_fit_rules_name_the_reason(roles):
    doc = vr.RoleDocument.open()
    assert vr.refusal(doc.roles["cargo_light"], "truck") == ""
    assert vr.refusal(doc.roles["cargo_light"], "bus") == "Needs a truck; this is a bus."
    assert vr.refusal(doc.roles["unit_engineer"], "loader") == ""
    with pytest.raises(ValueError, match="Passengers: Needs a bus"):
        doc.give("passenger", "truck_b", "truck")
    assert doc.value == {} and not doc.can_undo


def test_a_role_moves_with_undo_and_is_never_empty(roles):
    doc = vr.RoleDocument.open()
    with pytest.raises(ValueError, match="needs a vehicle"):
        doc.give("cargo_light", "", "truck")
    assert doc.give("cargo_light", "truck_b", "truck")
    assert doc.held_by("civ_truck_01") == [] and doc.held_by("truck_b") == ["cargo_light"]
    assert doc.undo() and doc.family("cargo_light") == "civ_truck_01" and not doc.dirty
    assert doc.redo() and doc.family("cargo_light") == "truck_b"
    assert doc.give("cargo_light", "civ_truck_01", "truck") and doc.changes() == []
    assert all(doc.family(r) for r in doc.roles)


@pytest.mark.parametrize("old, new, message", [
    ('family: "ural_01", kinds: [truck]), // cargo_heavy', 'family: "", kinds: [truck]), // cargo_heavy',
     "line 6: role cargo_heavy has no vehicle"),
    ('id: "passenger"', 'id: "cargo_light"', "line 7: role cargo_light is listed twice"),
    ('kinds: [bus]', 'kinds: [bus], speed: 9', "role passenger has an unknown entry: speed"),
    ('kinds: [bus]', 'kinds: []', "role passenger lists no kinds"),
    ('id: "passenger",', 'id: "passenger"', "line 7: cannot be read"),
    ("schema_version: 1", "schema_version: 2", "schema_version must be 1"),
])
def test_a_bad_file_is_refused_with_its_line_or_role(roles, old, new, message):
    assert old in TEXT
    roles.write_bytes(TEXT.replace(old, new, 1).encode())
    with pytest.raises(ValueError, match=re.escape(message)):
        vr.RoleDocument.open()


def test_publish_changes_only_the_family_in_only_that_file(roles, garage, tmp_path):  # noqa: F811
    doc = vr.RoleDocument.open()
    doc.give("cargo_light", "truck_b", "truck")
    doc.give("unit_engineer", "truck_b", "truck")
    doc.save_draft()
    again = vr.RoleDocument.open()
    assert again.from_draft and again.value == doc.value and not again.changed_elsewhere
    vr.draft_path().unlink()
    stamp = lambda: {p: p.read_bytes() for p in tmp_path.rglob("*") if p.is_file() and p != roles}
    before = stamp()
    doc.publish()
    want = TEXT.replace('"civ_truck_01"', '"truck_b"').replace(
        'family: "ural_01", kinds: [truck, ', 'family: "truck_b", kinds: [truck, ')
    assert roles.read_bytes() == want.encode() and stamp() == before
    assert not doc.value and not doc.can_undo


def test_a_file_changed_elsewhere_is_not_overwritten_blindly(roles):
    doc = vr.RoleDocument.open()
    doc.give("cargo_light", "truck_b", "truck")
    roles.write_bytes(TEXT.replace("// Looks only.", "// Edited.").replace('"bus_01"', '"bus_02"').encode())
    with pytest.raises(ValueError, match="changed after"):
        doc.publish()
    doc.publish(replace_newer=True)
    text = roles.read_text(encoding="utf-8")
    assert "// Edited." in text and '"bus_02"' in text and '"truck_b"' in text


def test_an_unpublished_vehicle_cannot_reach_the_game(roles):
    doc = vr.RoleDocument.open()
    doc.give("cargo_light", "my_new_truck", "truck")
    with pytest.raises(ValueError, match="Publish the vehicle my_new_truck first"):
        doc.publish()
    assert roles.read_bytes() == TEXT.encode()


# ---- panel -----------------------------------------------------------------------------------

tk = pytest.importorskip("tkinter")
from tkinter import messagebox  # noqa: E402

from art_pipeline_suite import vehicle_role_panel as vp  # noqa: E402


@pytest.fixture
def root():
    try:
        made = tk.Tk()
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    made.geometry("600x720+0+0")
    errors = []
    made.report_callback_exception = lambda typ, value, tb: errors.append(value)
    yield made
    made.destroy()
    assert not errors, errors


def open_panel(root, family, **calls):
    panel = vp.RolePanel(root, vr.RoleDocument.open(), **calls)
    panel.pack(fill="both", expand=True)
    panel.show(family, vd.VehicleDocument.open(family).value)
    root.update()
    return panel


def press(widget, key):
    widget.focus_force()
    widget.update()
    widget.event_generate(key)
    widget.update()


def test_the_panel_is_driven_by_keyboard(root, roles, monkeypatch):
    heard = []
    panel = open_panel(root, "truck_b", on_changed=lambda: heard.append(1))
    assert panel.used.cget("text") == "Not used in the game"
    assert panel.fitting == ["cargo_light", "cargo_heavy", "unit_engineer", "fire_engine"]
    assert "Does not fit" in panel.others.cget("text") and "Passengers (needs a bus)" in panel.others.cget("text")
    assert "Civilian truck" in panel.listing.get(0) and panel.canvas.find_withtag("other")
    assert panel.listing.cget("takefocus") != "0"
    press(panel.listing, "<Return>")
    assert panel.doc.family("cargo_light") == "truck_b" and heard
    assert panel.used.cget("text") == "Used as: Light freight"
    press(panel.listing, "<Control-z>")
    assert panel.used.cget("text") == "Not used in the game"
    press(panel.buttons["redo"], "<Return>")
    assert panel.doc.family("cargo_light") == "truck_b"
    assert root.focus_get() is panel.listing  # Redo went grey.
    asked = []
    monkeypatch.setattr(messagebox, "askokcancel", lambda *a, **_k: asked.append(a[1]) or True)
    press(panel.buttons["publish"], "<Return>")
    assert "Light freight: Civilian truck" in asked[0] and '"truck_b"' in roles.read_text(encoding="utf-8")
    assert str(panel.buttons["publish"].cget("state")) == "disabled"


def test_the_page_can_take_over_publishing(root, roles):
    called = []
    panel = open_panel(root, "truck_b", on_publish=lambda: called.append(1))
    panel.give()
    press(panel.buttons["publish"], "<Return>")
    assert called and roles.read_bytes() == TEXT.encode()


def test_both_outlines_share_a_scale_and_a_large_vehicle_is_warned(root, roles):
    panel = open_panel(root, "truck_b")
    assert panel.warning.cget("text") == ""
    longer = vd.VehicleDocument.open("truck_b")
    longer.resize("length_m", 20)
    panel.show("truck_b", longer.value)
    root.update()
    assert "Larger than a parking bay" in panel.warning.cget("text")
    assert str(panel.buttons["give"].cget("state")) == "normal"
    mine, other = (panel.canvas.bbox(tag) for tag in ("mine", "other"))
    ratio = vp.size(vp.outline(longer.value))[0] / vp.size(vp.outline(vd.VehicleDocument.open("civ_truck_01").value))[0]
    assert (mine[2] - mine[0]) / (other[2] - other[0]) == pytest.approx(ratio, rel=.05)
    assert mine[2] <= other[0]


def test_the_bay_matches_the_game():
    text = (repo_root() / "src/construction/site_staging.rs").read_text(encoding="utf-8")
    tiles = {name: float(re.search(rf"YARD_BAY_{name}: f32 = ([\d.]+);", text)[1]) for name in "WL"}
    assert (vp.BAY_WIDTH_M, vp.BAY_LENGTH_M) == (tiles["W"] * 16, tiles["L"] * 16)


@pytest.mark.parametrize("length,width,expected", [(2, 1, 5), (4, 8, 9.6), (20, 3, 16)])
def test_sprite_preview_matches_game_limits(length, width, expected):
    data = {"proportions": {"length_m": length, "width_m": width}}
    assert vp.sprite_factor(data) * max(length, width) * 1.2 == pytest.approx(expected)


def test_role_panel_contrast():
    from art_pipeline_suite.studio_shell import contrast_ratio
    colours = vp.panel_palette()
    for surface in (colours.BG, colours.CARD):
        for ink in (colours.INK, colours.MUTED, colours.WARN, colours.ACCENT):
            assert contrast_ratio(ink, surface) >= 4.5


def test_sprite_toggle_preserves_role_draft_and_physical_warning(root, roles):
    panel = open_panel(root, "truck_b")
    longer = vd.VehicleDocument.open("truck_b")
    longer.resize("length_m", 20)
    panel.show("truck_b", longer.value)
    root.update()
    before = panel.warning.cget("text")
    def relative_width():
        mine, other = (panel.canvas.bbox(tag) for tag in ("mine", "other"))
        return (mine[2] - mine[0]) / (other[2] - other[0])
    original = relative_width()
    panel.game_size.set(True)
    panel.draw()
    assert relative_width() < original
    assert panel.warning.cget("text") == before and before
    assert not panel.doc.dirty
