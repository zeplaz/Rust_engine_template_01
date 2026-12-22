"""PK-2: place kit equipment in the Studio, export it in the package and preview it."""
from __future__ import annotations

import json
import shutil
import time
from dataclasses import asdict, replace

import pytest

from rust_engine_mcp import equipment_variants as variants
from rust_engine_mcp import process_kits as pk
from rust_engine_mcp import study_equipment as se
from rust_engine_mcp.design_study import Study, building_image, generate_maps, read_project, write_study
from rust_engine_mcp.paths import repo_root
from rust_engine_mcp.study_geometry import study_quads
from rust_engine_mcp.study_plan import catalog_building, export_plan, paint_bay


def open_refinery():
    """The 3x3-tile refinery with floors only on the back five rows; the street half is open ground."""
    _, study, _ = catalog_building("industrial_fuel_refinery")
    keep = {(x, y): h for (x, y), h in study.heights().items() if y < 5}
    edits = tuple((x, y, 0) for x in range(study.width) for y in range(study.depth) if (x, y) not in keep)
    return replace(study, edits=edits)


def equip(study, x, y, pid, turn=0):
    return paint_bay(study, x, y, se.BRUSH_PREFIX + pid, turn=turn)


def test_palette_follows_the_catalog_family():
    groups = dict(se.palette("industrial_fuel_refinery"))
    assert "cdu_column" in groups["Required"] and "hydrocracker" in groups["Optional"]
    assert not any(p in se.STARTER_PIECES for ids in groups.values() for p in ids)
    assert se.palette("") == []
    # A design with no catalog row picks a family; its only recipe (Chemicals) supplies the groups.
    assert "reactor_stirred" in dict(se.palette("", "chemical"))["Required"]


def test_rotation_turns_footprint_points_and_facings():
    piece = se.library()[1]["fired_heater"]  # 2 x 3 bays
    assert se.footprint(piece, 0) == (2, 3) and se.footprint(piece, 1) == (3, 2)
    assert se.rotate_point(piece, 0.0, 0.0, 1) == (12.0, 0.0)  # upper-left goes to upper-right, clockwise
    assert se.rotate_point(piece, 0.0, 0.0, 4) == (0.0, 0.0)
    assert se.rotate_facing("West", 1) == "North" and se.rotate_facing("Up", 3) == "Up"


def test_placement_rules_refuse_in_plain_words():
    s = open_refinery()
    s = equip(s, 1, 6, "cdu_column")
    for args, words in (
        ((2, 6, "vdu_column"), "overlaps"),
        ((10, 10, "fired_heater"), "runs off the plot"),
        ((0, 0, "cdu_column"), "open ground"),
        ((5, 6, "prop_vent"), "roof"),
    ):
        with pytest.raises(ValueError, match=words):
            equip(s, *args)
    door = replace(open_refinery(), features=((4, 4, "Door"),))
    with pytest.raises(ValueError, match="block a door"):
        equip(door, 4, 5, "flare_stack")
    roof = equip(open_refinery(), 0, 0, "lift_overrun")
    assert roof.equipment == ((0, 0, "lift_overrun", 0),)


def test_right_click_removes_the_piece_under_the_cursor():
    s = equip(open_refinery(), 1, 6, "cdu_column")
    assert paint_bay(s, 2, 7, se.BRUSH_PREFIX + "anything", remove=True).equipment == ()


def test_lot_resize_freezes_geometry_and_blank_extension(tmp_path):
    from rust_engine_mcp.design_study import yard_fills
    from rust_engine_mcp.study_plan import resize_lot
    source = replace(equip(open_refinery(), 3, 7, "fired_heater", 1), courtyard="Grass")
    enlarged = resize_lot(resize_lot(source, 15, 12), 15, 16)
    assert enlarged.heights() == source.heights()
    assert yard_fills(enlarged) == yard_fills(source)
    assert enlarged.equipment == source.equipment
    assert enlarged.detail_seed == source.detail_seed
    write_study(enlarged, 256, tmp_path)
    loaded, _ = read_project(tmp_path / "recipe.json")
    assert loaded.heights() == enlarged.heights() and loaded.equipment == enlarged.equipment
    assert resize_lot(enlarged, 12, 12).heights() == source.heights()
    with pytest.raises(ValueError, match="Move or clear"):
        resize_lot(source, 12, 8)  # Origin fits, final row of rotated heater does not.


def test_shape_reserves_rotated_ground_and_roof_supports():
    from rust_engine_mcp.study_plan import protect_equipment
    source = equip(equip(open_refinery(), 3, 7, "fired_heater", 1), 0, 0, "lift_overrun")
    block = replace(source, shape="Block", edits=(), floors=8)
    result = protect_equipment(source, block)
    assert not se.review(result)
    assert result.heights()[0, 0] == source.heights()[0, 0]
    assert all((x, y) not in result.heights() for x in range(3, 6) for y in range(7, 9))
    assert (7, 8) in result.heights()
    with pytest.raises(ValueError, match="Move the equipment"):
        paint_bay(source, 5, 8, "Height")


def test_generate_design_can_retain_existing_kit():
    from rust_engine_mcp.study_variants import generate_design
    source = equip(open_refinery(), 3, 7, "fired_heater", 1)
    candidate = generate_design(source, 17, respect_existing=True)
    assert source.equipment[0] in candidate.equipment
    assert not se.review(candidate)
    assert candidate == generate_design(source, 17, respect_existing=True)


def test_damage_removes_only_at_equipment_origin():
    from rust_engine_mcp.design_study import equipment_preview
    source = equip(open_refinery(), 3, 7, "fired_heater", 1)
    assert equipment_preview(source, source.heights(), {(5, 8)})
    assert not equipment_preview(source, source.heights(), {(3, 7)})


def test_review_flags_pieces_that_no_longer_fit():
    s = equip(open_refinery(), 1, 6, "cdu_column")
    built = replace(s, edits=tuple(e for e in s.edits if (e[0], e[1]) != (1, 6)))  # floors return under it
    assert [r["piece_id"] for r in se.review(built)] == ["cdu_column"]
    assert se.export_rows(built, {}) == []


def test_package_export_carries_equipment_outlets_and_kit_summary(tmp_path):
    s = open_refinery()
    s = equip(s, 1, 6, "cdu_column")
    s = equip(s, 3, 7, "fired_heater", turn=1)
    s = equip(s, 11, 11, "flare_stack")
    s = replace(s, features=((0, 0, "Vent"),))
    export_plan(s, tmp_path)
    pkg = json.loads((tmp_path / "building_bays.json").read_text())
    rows = {(r["piece_id"], r["x"], r["y"], r["turn"]) for r in pkg["equipment"]}
    assert ("fired_heater", 3, 7, 1) in rows and ("prop_vent", 0, 0, 0) in rows  # painted features too
    stack = next(o for o in pkg["outlets"] if o["outlet_id"] == "fired_heater_03_07_stack")
    # Heater stack at kit (4, 10.8, 35) turned once inside a 12 x 8 m footprint: x = 12 - 10.8, y = 4; Y is up.
    assert stack["local_m"] == [pytest.approx(4 * 3 + 1.2), 35.0, pytest.approx(4 * 7 + 4.0)]
    assert {o["kind"] for o in pkg["outlets"]} >= {"stack_smoke", "flare"}
    assert pkg["kit_summary"]["missing"] == ["storage", "cooling"]
    assert pkg["equipment_review"] == []


def test_recipe_round_trip_keeps_equipment(tmp_path):
    s = equip(open_refinery(), 1, 6, "cdu_column")
    write_study(s, 256, tmp_path)
    loaded, kind = read_project(tmp_path / "recipe.json")
    assert kind == "Building" and loaded.equipment == s.equipment


def test_bad_equipment_rows_are_refused():
    for row in ((30, 0, "x", 0), (0, 0, "../x", 0), (0, 0, "x", 4)):
        with pytest.raises(ValueError):
            Study(equipment=(row,))


def test_preview_and_blender_quads_draw_the_primitives():
    s = equip(open_refinery(), 1, 6, "cdu_column")
    rules = asdict(s)
    columns = [dict(x=x, y=y, floors=h) for (x, y), h in s.heights().items()]
    with_piece = list(study_quads(columns, rules))
    without = list(study_quads(columns, dict(rules, equipment=())))
    extra = len(with_piece) - len(without)
    assert extra > 20
    # The building is 5 m at most; only the 40 m column reaches 40 m.
    assert max(v[2] for _, q in without for v in q) < 20
    assert max(v[2] for _, q in with_piece for v in q) == pytest.approx(40.0)
    image = building_image(s, generate_maps(s.surface, 256))
    plain = building_image(replace(s, equipment=()), generate_maps(s.surface, 256))
    assert image.tobytes() != plain.tobytes()


# ---------------------------------------------------------------- ART-KIT-SAFE: variant publish

def _kit_root(tmp_path):
    """A scratch kit library holding only refinery.ron, so publishes never touch the repo."""
    kit_dir = tmp_path / "assets" / "configs" / "buildings" / "process_kits"
    kit_dir.mkdir(parents=True)
    shutil.copy(repo_root() / pk.KIT_DIR / "refinery.ron", kit_dir / "refinery.ron")
    return tmp_path


def _pieces(root):
    return {p["piece_id"]: p for kit in pk.load_kits(root).values() for p in kit["pieces"]}


def test_variant_save_never_overwrites_the_original_kit(tmp_path):
    root = _kit_root(tmp_path)
    original = root / pk.KIT_DIR / "refinery.ron"
    before = original.read_bytes()
    new_id = variants.save("cdu_column", "small", 3, 4, root=root)
    assert new_id == "cdu_column__small"
    # The source kit file and its piece stay byte-for-byte / field-for-field untouched.
    assert original.read_bytes() == before
    assert _pieces(root)["cdu_column"]["footprint_bays"] == [2, 2]
    # The variant lands in a new, separate file pair, never an edit of the original.
    assert (root / pk.KIT_DIR / "zz_variant_cdu_column__small.ron").exists()
    assert (root / pk.KIT_DIR / "zz_variant_cdu_column__small.json").exists()


def test_save_refuses_a_stale_expected_source_after_reopen(tmp_path):
    root = _kit_root(tmp_path)
    current = _pieces(root)["cdu_column"]
    stale = dict(current, footprint_bays=[9, 9])  # what the modifier captured before a kit edit
    with pytest.raises(ValueError, match="Reopen the footprint modifier"):
        variants.save("cdu_column", "small", 3, 4, root=root, expected_source=stale)
    assert not list((root / pk.KIT_DIR).glob("zz_variant_*"))


def test_failed_atomic_write_preserves_original_bytes_and_layout(tmp_path, monkeypatch):
    root = _kit_root(tmp_path)
    original = root / pk.KIT_DIR / "refinery.ron"
    before_bytes = original.read_bytes()
    before_kits = pk.load_kits(root)

    real = variants._publish_new

    def flaky(path, content):
        if path.suffix == ".ron":
            raise OSError("simulated disk failure")
        return real(path, content)

    monkeypatch.setattr(variants, "_publish_new", flaky)
    with pytest.raises(OSError, match="simulated disk failure"):
        variants.save("cdu_column", "small", 3, 4, root=root)

    assert original.read_bytes() == before_bytes
    assert pk.load_kits(root) == before_kits
    assert not list((root / pk.KIT_DIR).glob("zz_variant_*"))


def test_save_still_publishes_a_separate_variant(tmp_path):
    root = _kit_root(tmp_path)
    new_id = variants.save("cdu_column", "wide", 4, 4, clearance_bays=1,
                           rated_capacity_per_tick=5.0, workers_required=4, root=root)
    assert new_id == "cdu_column__wide"
    ron = root / pk.KIT_DIR / "zz_variant_cdu_column__wide.ron"
    mirror = ron.with_suffix(".json")
    data = pk.parse_ron(ron.read_text(encoding="utf-8"))
    assert json.loads(mirror.read_text(encoding="utf-8")) == data
    piece = data["pieces"][0]
    assert piece["piece_id"] == new_id and piece["footprint_bays"] == [4, 4]
    assert piece["studio_variant_of"] == "cdu_column"
    assert piece["studio_variant_clearance_bays"] == 1
    assert piece["rated_capacity_per_tick"] == 5.0 and piece["workers_required"] == 4
    pieces = _pieces(root)
    assert pieces["cdu_column"]["footprint_bays"] == [2, 2] and new_id in pieces


def test_successor_keeps_lineage_root_and_every_previous_record(tmp_path):
    root = _kit_root(tmp_path)
    first_id = variants.save("cdu_column", "first", 3, 4, root=root)
    kit_dir = root / pk.KIT_DIR
    before = {p: p.read_bytes() for p in kit_dir.iterdir()}
    second_id = variants.save(first_id, "second", 4, 5, root=root)
    pieces = _pieces(root)
    assert pieces[first_id]["studio_predecessor_id"] == "cdu_column"
    assert pieces[second_id]["studio_variant_of"] == "cdu_column"
    assert pieces[second_id]["studio_predecessor_id"] == first_id
    assert all(path.read_bytes() == content for path, content in before.items())
    ron = kit_dir / f"zz_variant_{second_id}.ron"
    assert pk.parse_ron(ron.read_text(encoding="utf-8")) == json.loads(ron.with_suffix(".json").read_bytes())
    with pytest.raises(ValueError, match="already exists"):
        variants.save(first_id, "first", 4, 5, root=root)
    with pytest.raises(ValueError, match="already exists"):
        variants.save(first_id, "first", 4, 5, root=root, publish=False, overwrite_draft=True,
                      unused=lambda _: True)


def test_draft_overwrite_requires_explicit_action_and_complete_usage_check(tmp_path):
    root = _kit_root(tmp_path)
    pid = variants.save("cdu_column", "trial", 3, 4, root=root, publish=False)
    ron = root / pk.KIT_DIR / "_drafts" / f"zz_variant_{pid}.ron"
    mirror = ron.with_suffix(".json")
    before = ron.read_bytes(), mirror.read_bytes()
    assert pid not in _pieces(root)
    with pytest.raises(FileExistsError):
        variants.save("cdu_column", "trial", 4, 4, root=root, publish=False)
    for usage in (None, lambda _: False, lambda _: None):
        with pytest.raises(ValueError, match="complete check"):
            variants.save("cdu_column", "trial", 4, 4, root=root, publish=False, overwrite_draft=True, unused=usage)
    assert (ron.read_bytes(), mirror.read_bytes()) == before
    assert variants.save("cdu_column", "trial", 4, 4, root=root, publish=False, overwrite_draft=True,
                         unused=lambda checked_id: checked_id == pid) == pid
    after = pk.parse_ron(ron.read_text(encoding="utf-8"))
    assert after == json.loads(mirror.read_bytes())
    assert after["pieces"][0]["footprint_bays"] == [4, 4]
    assert pid not in _pieces(root)


def test_draft_overwrite_rolls_back_exact_mirror_and_rejects_mismatched_pair(tmp_path, monkeypatch):
    root = _kit_root(tmp_path)
    pid = variants.save("cdu_column", "trial", 3, 4, root=root, publish=False)
    ron = root / pk.KIT_DIR / "_drafts" / f"zz_variant_{pid}.ron"
    mirror = ron.with_suffix(".json")
    before = ron.read_bytes(), mirror.read_bytes()
    real_replace = variants.os.replace

    def fail_ron(source, destination):
        if destination == ron:
            raise OSError("simulated draft RON failure")
        real_replace(source, destination)

    monkeypatch.setattr(variants.os, "replace", fail_ron)
    with pytest.raises(OSError, match="simulated draft RON failure"):
        variants.save("cdu_column", "trial", 4, 4, root=root, publish=False,
                      overwrite_draft=True, unused=lambda _: True)
    assert (ron.read_bytes(), mirror.read_bytes()) == before
    assert set(ron.parent.iterdir()) == {ron, mirror}
    mirror.write_text("{}", encoding="utf-8")
    with pytest.raises(ValueError, match="no matching RON and JSON pair"):
        variants.save("cdu_column", "trial", 4, 4, root=root, publish=False,
                      overwrite_draft=True, unused=lambda _: True)
    assert ron.read_bytes() == before[0] and mirror.read_text(encoding="utf-8") == "{}"


def test_draft_overwrite_rejects_known_recipe_reference_even_with_unused_claim(tmp_path):
    root = _kit_root(tmp_path)
    pid = variants.save("cdu_column", "trial", 3, 4, root=root, publish=False)
    kit_dir = root / pk.KIT_DIR
    base = kit_dir / "refinery.ron"
    base.write_text(base.read_text(encoding="utf-8").replace(
        'pieces: ["cdu_column"]', f'pieces: ["cdu_column", "{pid}"]', 1), encoding="utf-8")
    ron = kit_dir / "_drafts" / f"zz_variant_{pid}.ron"
    before = ron.read_bytes(), ron.with_suffix(".json").read_bytes()
    with pytest.raises(ValueError, match="kit dependencies"):
        variants.save("cdu_column", "trial", 4, 4, root=root, publish=False,
                      overwrite_draft=True, unused=lambda _: True)
    assert (ron.read_bytes(), ron.with_suffix(".json").read_bytes()) == before


def test_kit_validator_rejects_cycles_and_cross_root_predecessors(tmp_path):
    root = _kit_root(tmp_path)
    first = variants.save("cdu_column", "first", 3, 4, root=root)
    second = variants.save(first, "second", 4, 5, root=root)
    kits = pk.load_kits(root)
    pieces = {piece["piece_id"]: piece for piece in kits["refinery"]["pieces"]}
    pieces[first]["studio_predecessor_id"] = second
    assert any(issue.startswith(f"{first}:") and "cycle" in issue for issue in pk.validate(kits))
    pieces[first]["studio_predecessor_id"] = "vdu_column"
    assert any(issue.startswith(f"{first}:") and "must share the variant root" in issue
               for issue in pk.validate(kits))


# ---------------------------------------------------------------- Studio window

tk = pytest.importorskip("tkinter")


@pytest.fixture
def lab():
    try:
        root = tk.Tk()
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    root.withdraw()
    from art_pipeline_suite.design_lab import DesignLab

    errors: list[BaseException] = []
    root.report_callback_exception = lambda typ, value, tb: errors.append(value)
    widget = DesignLab(root)
    widget.pack(fill="both", expand=True)
    widget.errors = errors
    try:
        yield widget
    finally:
        settle(widget)
        root.destroy()


def settle(lab, seconds: float = 20.0) -> None:
    deadline = time.perf_counter() + seconds
    while lab.running or lab.timer:
        lab.update()
        assert not lab.errors, lab.errors
        assert time.perf_counter() < deadline
        time.sleep(0.01)
    lab.update()


def test_footprint_editor_previews_port_edit_and_gates_draft_overwrite(lab, tmp_path, monkeypatch):
    from tkinter import ttk

    from art_pipeline_suite.equipment_library import open_footprint_editor

    root = _kit_root(tmp_path)
    monkeypatch.setattr(variants, "repo_root", lambda: root)

    def descendants(widget):
        for child in widget.winfo_children():
            yield child
            yield from descendants(child)

    def button(widget, title):
        return next(child for child in descendants(widget)
                    if isinstance(child, tk.Button) and child.cget("text") == title)

    def show_text(widget, text):
        return any(text in child.cget("text") for child in descendants(widget) if isinstance(child, tk.Label))

    base = se.library()[1]["cdu_column"]
    editor = open_footprint_editor(lab.winfo_toplevel(), base, lambda _: None, study=open_refinery())
    name = next(child for child in descendants(editor)
                if isinstance(child, ttk.Entry) and str(child.cget("width")) == "18")
    name.insert(0, "ui_lineage")
    assert show_text(editor, "Root cdu_column")
    assert show_text(editor, "Predecessor cdu_column")
    button(editor, "Edit ports").invoke()
    port_dialog = next(child for child in editor.winfo_children() if isinstance(child, tk.Toplevel))
    frame = port_dialog.winfo_children()[0]
    direction = frame.grid_slaves(row=3, column=1)[0]
    resource = frame.grid_slaves(row=4, column=1)[0]
    direction.set("output")
    resource.insert(0, "crude_oil")
    button(port_dialog, "Apply").invoke()
    assert not port_dialog.winfo_exists()
    assert show_text(editor, "Port revisions")
    button(editor, "Undo").invoke()
    assert not show_text(editor, "Port revisions")
    button(editor, "Redo").invoke()
    assert show_text(editor, "Port revisions")

    button(editor, "Save unpublished draft").invoke()
    draft = root / pk.KIT_DIR / "_drafts/zz_variant_cdu_column__ui_lineage.json"
    port = json.loads(draft.read_bytes())["pieces"][0]["ports"][0]
    assert (port["direction"], port["resource_id"]) == ("output", "crude_oil")
    assert str(button(editor, "Overwrite unused draft").cget("state")) == "disabled"
    assert show_text(editor, variants.DRAFT_USAGE_UNKNOWN)
    assert not lab.errors, lab.errors


def test_studio_palette_places_rotates_and_shows_ghost(lab):
    lab.select("Building", "Plan")
    settle(lab)
    lab.commit(open_refinery(), rebuild=True)  # rebuild syncs the form, so flush() keeps the design
    settle(lab)
    assert lab.equip_family.get() == "refinery"
    choice = next(t for t, p in lab.equip_choices.items() if p == "fired_heater")
    assert choice.startswith("Required")
    lab.equip_piece.set(choice)
    lab.pick_equipment()
    assert lab.brush.get() == se.BRUSH_PREFIX + "fired_heater"
    lab.rotate_equipment()
    assert lab.plan.turn == 1
    lab.plan.cursor = (3, 7)
    lab.plan.describe()
    info = " ".join(lab.plan.itemcget(i, "text") for i in lab.plan.find_withtag("info"))
    assert "3 × 2 bays" in info and "90°" in info
    lab.paint(3, 7)
    settle(lab)
    assert lab.draft.equipment == ((3, 7, "fired_heater", 1),)
    assert lab.plan.find_withtag("equipment")
    assert "Needs:" in lab.equip_note.cget("text") and "distillation" in lab.equip_note.cget("text")
    lab.plan.cursor = (0, 0)
    lab.plan.describe()
    info = " ".join(lab.plan.itemcget(i, "text") for i in lab.plan.find_withtag("info"))
    assert "open ground" in info
    # Drag: press on the heater (grabbed one bay in), move two bays right, release.
    def at(x, y):
        ox, oy, p = lab.plan.grid_box
        return type("E", (), dict(x=ox + x*p + p//2, y=oy + y*p + p//2, num=1))()
    lab.plan.click(at(4, 7))
    assert lab.draft.equipment == ((3, 7, "fired_heater", 1),)  # pressing a piece never places another
    lab.plan.drag_motion(at(6, 7))
    info = " ".join(lab.plan.itemcget(i, "text") for i in lab.plan.find_withtag("info"))
    assert "Moving Fired heater" in info
    lab.plan.drag_release(at(6, 7))
    settle(lab)
    assert lab.draft.equipment == ((5, 7, "fired_heater", 1),)
    lab.plan.click(at(6, 7))
    lab.plan.drag_motion(at(11, 7))
    lab.plan.drag_release(at(11, 7))
    settle(lab)
    assert lab.draft.equipment == ((5, 7, "fired_heater", 1),)  # off the plot: refused, piece stays
    assert "runs off the plot" in lab.status.get()
    # Finish: F paints the piece under the cursor; Kit default clears it again.
    assert "Paint oxide red" in lab.finish_ids
    lab.equip_finish.set("Paint oxide red")
    lab.plan.cursor = (6, 7)
    lab.plan.key(type("E", (), dict(keysym="f"))())
    settle(lab)
    assert lab.draft.finishes == ((5, 7, "fired_heater", "paint_oxide_red_01"),)
    lab.equip_finish.set("Kit default")
    lab.plan.key(type("E", (), dict(keysym="F"))())
    settle(lab)
    assert lab.draft.finishes == ()
    lab.paint(6, 8, remove=True)
    settle(lab)
    assert lab.draft.equipment == ()


def test_inspector_revises_position_turn_and_finish_together():
    source = equip(equip(open_refinery(), 3, 7, "fired_heater"), 8, 7, "vdu_column")
    source = se.set_finish(source, 8, 7, "vdu_column", "paint_oxide_red_01")
    changed = se.revise(source, 0, 4, 6, "fired_heater", 1, "paint_oxide_red_01")
    assert changed.equipment == ((4, 6, "fired_heater", 1), (8, 7, "vdu_column", 0))
    assert changed.finishes == ((4, 6, "fired_heater", "paint_oxide_red_01"), *source.finishes)
    with pytest.raises(ValueError):
        se.revise(changed, 0, 8, 7, "fired_heater", 1, None)
    assert se.finish_for(changed, 4, 6, "fired_heater") == "paint_oxide_red_01"


def test_canvas_prioritizes_installed_piece_and_keeps_height(lab):
    lab.select("Building", "Plan")
    settle(lab)
    lab.commit(equip(open_refinery(), 3, 7, "fired_heater", 1), rebuild=True)
    settle(lab)
    lab.set_brush("Height")
    inspected = []
    lab.plan.on_inspect = inspected.append
    lab.plan.cursor = (4, 8)  # non-origin bay
    lab.plan.activate(False)
    assert inspected == [0]
    lab.rotate_equipment()
    assert lab.draft.equipment == ((3, 7, "fired_heater", 2),)
    assert lab.equip_turn == 0
    lab.plan.activate(True)
    assert lab.draft.equipment == ()
    for _ in range(10):
        lab.plan.activate(False)
        assert lab.draft.heights()[4, 8] == 1
        lab.plan.activate(True)
        lab.plan.activate(True)  # blank bay
        assert (4, 8) not in lab.draft.heights()
        assert lab.brush.get() == "Height"


def test_move_keeps_turn_and_checks_rules():
    s = equip(equip(open_refinery(), 1, 6, "cdu_column"), 5, 6, "vdu_column")
    moved = se.move(s, 0, 2, 8)
    assert (2, 8, "cdu_column", 0) in moved.equipment
    with pytest.raises(ValueError, match="overlaps"):
        se.move(s, 0, 4, 5)


# ---------------------------------------------------------------- PK-9 finishes

def test_kit_pieces_name_textured_finishes_and_parts_keep_their_own():
    from rust_engine_mcp import process_kits
    pieces = se.library()[1]
    assert pieces["cdu_column"]["material"] == "insulation_cladding_01"
    heater = pieces["fired_heater"]
    assert heater["material"] == "refractory_casing_01"
    assert heater["primitive"]["Group"][1]["material"] == "weathered_steel_01"  # its stack
    assert pieces["hedge"]["material"] is None  # foliage stays untextured
    for p in pieces.values():
        for m in (p["material"], p["trim_material"]):
            assert m is None or m in process_kits.finishes()


def test_finish_override_follows_place_move_remove_and_exports():
    s = equip(open_refinery(), 1, 6, "cdu_column")
    assert se.finish_for(s, 1, 6, "cdu_column") is None
    s = se.set_finish(s, 1, 6, "cdu_column", "paint_oxide_red_01")
    with pytest.raises(ValueError, match="not an equipment finish"):
        se.set_finish(s, 1, 6, "cdu_column", "no_such_finish")
    s = se.move(s, 0, 4, 6)
    assert s.finishes == ((4, 6, "cdu_column", "paint_oxide_red_01"),)
    row = [r for r in se.export_rows(s, {}) if r["piece_id"] == "cdu_column"][0]
    assert row["material"] == "paint_oxide_red_01"
    s = paint_bay(s, 5, 7, se.BRUSH_PREFIX + "cdu_column", remove=True)
    assert s.equipment == () and s.finishes == ()
    s = paint_bay(s, 1, 6, se.BRUSH_PREFIX + "fired_heater", finish="paint_grey_vessel_01")
    assert se.finish_for(s, 1, 6, "fired_heater") == "paint_grey_vessel_01"
    back = read_project_roundtrip(s)
    assert back.finishes == s.finishes


def read_project_roundtrip(s):
    import tempfile
    from pathlib import Path
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "recipe.json"
        path.write_text(json.dumps(dict(schema="artist_study_v1", rules=asdict(s))), encoding="utf-8")
        return read_project(path)[0]


def test_preview_colours_follow_the_finish():
    s = equip(open_refinery(), 1, 6, "cdu_column")
    quads = list(se.piece_quads(se.library()[1]["cdu_column"], 1, 6, 0, 0.0, finish=True))
    assert {m for m, _ in quads} == {"insulation_cladding_01", "steel_grating_01"}
    red = se.set_finish(s, 1, 6, "cdu_column", "paint_oxide_red_01")
    a = building_image(s, generate_maps(s.surface, 256))
    b = building_image(red, generate_maps(s.surface, 256))
    assert a.tobytes() != b.tobytes()
    r, g, _ = se.finish_rgb("paint_oxide_red_01")
    assert r > g + 40


def test_escape_drops_tool_but_empty_right_click_keeps_it(lab):
    lab.select("Building", "Plan")
    settle(lab)
    lab.commit(open_refinery(), rebuild=True)
    settle(lab)
    lab.set_brush("Vent")
    lab.plan.key(type("E", (), dict(keysym="Escape"))())
    assert lab.brush.get() == ""
    info = " ".join(lab.plan.itemcget(i, "text") for i in lab.plan.find_withtag("info"))
    assert "Inspect" in info
    before = lab.draft
    lab.paint(1, 1)
    assert lab.draft == before and "Pick a brush" in lab.status.get()
    # A miss leaves the active brush and design intact.
    lab.set_brush("Vent")
    lab.paint(1, 1, remove=True)
    assert lab.brush.get() == "Vent" and lab.draft == before
    # Esc while dragging a piece only drops the drag; the piece stays.
    s = equip(lab.draft, 3, 7, "fired_heater", 1)
    lab.commit(s, rebuild=True)
    settle(lab)
    lab.set_brush(se.BRUSH_PREFIX + "fired_heater")
    lab.plan.drag = (0, (0, 0))
    lab.plan.key(type("E", (), dict(keysym="Escape"))())
    assert lab.plan.drag is None and lab.brush.get() == se.BRUSH_PREFIX + "fired_heater"
    assert lab.draft.equipment == ((3, 7, "fired_heater", 1),)
