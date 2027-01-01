"""The lamp kinds of the Street lamps page: reading, rules, writing, shaping, pictures and the real controls.

Everything is written to a temporary copy; the game's own file must come out untouched.
"""

import re
import shutil
import tkinter as tk

import numpy as np
import pytest

from art_pipeline_suite import lamp_kinds_model as lk
from art_pipeline_suite import lamp_panel
from rust_engine_mcp import street_lamp_document as sd
from test_study_equipment import lab  # noqa: F401  (fixture)


@pytest.fixture
def game(tmp_path, monkeypatch):
    kinds, styles = lk.path(), sd.path()
    before = kinds.read_bytes(), styles.read_bytes()
    shutil.copy(kinds, tmp_path / "kinds.ron")
    shutil.copy(styles, tmp_path / "styles.json")
    monkeypatch.setattr(lk, "path", lambda: tmp_path / "kinds.ron")
    monkeypatch.setattr(sd, "path", lambda: tmp_path / "styles.json")
    monkeypatch.setattr(sd, "drafts_root", lambda: tmp_path / "drafts")
    yield tmp_path / "kinds.ron"
    assert (kinds.read_bytes(), styles.read_bytes()) == before


def put(**values):
    return lambda row: row.update(values)


def test_every_shipped_row_is_read_and_passes(game):
    table = lk.parse(game.read_bytes())
    assert len(table.rows) == game.read_text(encoding="utf-8").count(" id: ")
    assert all(not lk.problem(row) for row in table.rows.values())
    assert set(table.sizes) == set(lk.SIZES)


def test_publish_touches_only_the_changed_values(game):
    before = game.read_text(encoding="utf-8")
    doc = lk.KindsDocument.open()
    doc.edit("town", lambda row: row["mount"].update(spacing_m=34.0))
    doc.edit("town", put(brightness=1.5))  # A field this row leaves out.
    doc.publish()
    after = game.read_text(encoding="utf-8")
    old, new = before.splitlines(), after.splitlines()
    assert len(old) == len(new)
    changed = [pair for pair in zip(old, new) if pair[0] != pair[1]]
    assert len(changed) == 2
    assert changed[0][1] == changed[0][0].replace("technology: Led,", "technology: Led, brightness: 1.5,")
    assert changed[1][1] == changed[1][0].replace("30.0", "34.0")
    doc.undo_publish()
    assert game.read_text(encoding="utf-8") == before


@pytest.mark.parametrize("windows", [False, True])
def test_a_new_kind_goes_behind_its_base_and_nothing_else_moves(game, windows):
    if windows:
        game.write_bytes(game.read_bytes().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n"))
    before = game.read_bytes().decode()
    doc = lk.KindsDocument.open()
    ids = list(doc.table.rows)
    made = doc.copy("bollard", "Tall bollard")
    doc.edit(made, lambda row: lk.set_height(row, 1.6))
    doc.edit(made, lambda row: (row.update(size="Small"), lk.set_aimed(row, True)))
    shown = doc.row(made)
    doc.publish()
    after = game.read_bytes().decode()
    table = lk.parse(after)
    at = ids.index("bollard") + 1
    assert list(table.rows) == [*ids[:at], "tall_bollard", *ids[at:]]
    assert table.rows[made] == lk._rounded(shown)
    node = table.nodes[made]
    start = after.rindex(",", 0, node.start) + 1
    assert after[:start] + after[node.end + 1:] == before
    assert after.count("\r\n") == (after.count("\n") if windows else 0) or not windows


@pytest.mark.parametrize("tail", ["", ",", ", // kept", " // kept"])
def test_a_copy_of_the_last_row_keeps_notes_and_commas(game, tail):
    text = re.sub(r"\),\s*\],\s*\)\s*$", lambda _m: ")" + tail + "\n    ],\n)", game.read_text(encoding="utf-8"))
    table = lk.parse(text)
    last = list(table.rows)[-1]
    row = {**table.rows[last], "id": "extra", "name": 'A "quoted" é'}
    out = lk.write(table, {}, {"extra": {"from": last, "edits": lk.changes_between(table.rows[last], row)}})
    assert lk.parse(out).rows["extra"] == row
    assert out.count("// kept") == tail.count("// kept")


REFUSED = {
    "Brightness": put(brightness=9.0), "Reach": put(reach=.1), "Glow": put(glow=float("nan")), "name": put(name="  "),
    "Beam width": lambda row: row["beam"].update(half_angle_deg=85.0),
    "point somewhere": lambda row: row["beam"].update(out=0.0, up=0.0),
    "must shine": lambda row: [part.update(finish="Steel") for part in row["parts"]],
    "larger than 0": lambda row: row["parts"][0].update(size=[.2, 0.0, .2]),
    "40 m": lambda row: row["parts"][0].update(at=[60.0, 0.0, 0.0]),
    "Spacing": lambda row: row["mount"].update(spacing_m=2.0),
    "Comes on": lambda row: row["mount"].update(on_from_night=1.2),
    "colour": lambda row: row["mount"].update(colour="white"),
    "light comes from": lambda row: row["mount"].update(heads=[]),
    "above the ground": lambda row: row["mount"].update(heads=[[0.0, 0.0, 0.0]]),
}


@pytest.mark.parametrize("words", REFUSED)
def test_a_row_the_game_refuses_is_not_published(game, words):
    before = game.read_bytes()
    doc = lk.KindsDocument.open()
    doc.edit("town", REFUSED[words])
    with pytest.raises(ValueError, match=words):
        doc.publish()
    assert game.read_bytes() == before and not lk.undo_path().exists()


def test_the_rules_keep_up_with_the_game():
    """Every check of the game's loader has its own refusal here; a new one there fails this test."""
    rust = (lk.repo_root() / "src/render/pixel_world/power_lights/lamp_kinds.rs").read_text(encoding="utf-8")
    body = rust[rust.index("fn check(&self)"):rust.index("pub struct LampTable")]
    assert len(re.findall(r"\bneed\(", body)) == 18
    for limits in ("0.05..=5.0", "0.25..=3.0", "0.0..=3.0", "10.0..=80.0", "<= 40.0", "5.0..=200.0", "beam.out >= 0.05"):
        assert limits in body, limits


@pytest.mark.parametrize("old,new,words", [("glow: 0.55", "glwo: 0.55", "glwo"), ('id: "town"', 'id: "path"', "twice"),
                                           ("size: Large", "size: Huge", "size"), ("reach: 1.15,", "reach: 1.15 ", "missing")])
def test_a_damaged_file_is_named(game, old, new, words):
    with pytest.raises(ValueError, match=words):
        lk.parse(game.read_text(encoding="utf-8").replace(old, new, 1))


def test_hand_edits_elsewhere_survive(game):
    doc = lk.KindsDocument.open()
    doc.edit("town", put(glow=.8))
    game.write_text(game.read_text(encoding="utf-8").replace('name: "Path"', 'name: "Lane"'), encoding="utf-8")
    with pytest.raises(ValueError, match="changed"):
        doc.publish()
    doc.publish(replace_newer=True)
    rows = lk.parse(game.read_bytes()).rows
    assert rows["path"]["name"] == "Lane" and rows["town"]["glow"] == .8


def test_draft_and_undo(game):
    doc = lk.KindsDocument.open()
    made = doc.copy("main_road", "Harbour road")
    for metres in (2.0, 2.5, 3.0):
        doc.edit(made, lambda row, m=metres: lk.set_arm(row, m), merge="drag")
    doc.save_draft()
    again = lk.KindsDocument.open()
    assert not again.dirty and again.rows() == doc.rows() and lk.arm(again.row(made)) == 3.0
    doc.undo()
    assert lk.arm(doc.row(made)) == 1.6  # The whole drag is one step.
    doc.undo()
    assert made not in doc.rows()


def test_shaping_moves_the_head_and_comes_back(game):
    for lid, row in lk.parse(game.read_bytes()).rows.items():
        if row["mount"]["type"] == "Wall":
            continue
        start, tall, arm = lk.deepcopy(row), lk.height(row), lk.arm(row)
        drop = tall - row["mount"]["heads"][0][1]
        lk.set_height(row, tall + 2)
        assert lk.height(row) == pytest.approx(tall + 2, abs=.01), lid
        assert lk.height(row) - row["mount"]["heads"][0][1] == pytest.approx(drop, abs=.01), lid
        if arm >= .5:
            lk.set_arm(row, arm + 1)
            assert lk.arm(row) == pytest.approx(arm + 1), lid
            assert not lk.problem(row), lid
            lk.set_arm(row, arm)
        lk.set_height(row, tall)
        for now, was in zip(row["parts"], start["parts"]):
            assert np.allclose(lk.bounds(now), lk.bounds(was), atol=.01), lid


def test_tilt_reads_back(game):
    row = lk.parse(game.read_bytes()).rows["town"]
    for degrees in (-90, -30, 0, 45, 90):
        lk.set_tilt(row, degrees)
        assert lk.tilt(row["beam"]) == pytest.approx(degrees, abs=.1) and not lk.problem(row)


def light(row, table, **view):
    picture, _ = lk.scene(row, table.sizes, (240, 180), lk.View(beam=False, **view))
    return np.asarray(picture, float).mean()


def test_the_picture_follows_the_light(game):
    table = lk.parse(game.read_bytes())
    row = table.rows["town"]
    lit = light(row, table)
    assert light({**row, "brightness": 2.0}, table) > lit > light(row, table, state="short") > light(row, table, state="dark")
    assert light({**row, "mount": {**row["mount"], "on_from_night": 1.0}}, table, night=.9) < light(row, table, night=.9)
    for other in table.rows.values():
        picture, lamps = lk.scene(other, table.sizes, (200, 150), fine=False)
        assert picture.size == (200, 150) and lamps


# ---- the page ---------------------------------------------------------------------------------


def walk(widget):
    yield widget
    for child in widget.winfo_children():
        yield from walk(child)


@pytest.fixture
def page(lab, game):  # noqa: F811
    lab.street_lamps()
    lab.update()
    found = lamp_panel._page(lab)
    found.choose(("kind", "town"))
    lab.update()
    yield found
    assert not lab.errors


def entry(page, title):
    caption = next(w for w in walk(page.panel) if isinstance(w, tk.Label) and w.cget("text") == title)
    return next(w for w in caption.master.winfo_children() if w.winfo_class() == "TEntry")


def type_in(page, title, text):
    box = entry(page, title)
    box.delete(0, "end")
    box.insert(0, text)


def test_pick_change_and_publish(page, game):
    assert len(page.tiles) == 4 + len(page.kinds.table.rows)
    first = str(page.picture.cget("image"))
    type_in(page, "Height (m)", "7.5")
    page.buttons["Publish"].invoke()  # A typed value is taken without pressing Enter.
    page.update()
    assert lk.height(lk.parse(game.read_bytes()).rows["town"]) == 7.5
    assert page.status.cget("text").startswith("Published") and str(page.picture.cget("image")) != first
    page.buttons["Undo last publish"].invoke()
    assert lk.height(page.kinds.row("town")) == 6.0


def test_refusal_reads_plainly_and_undo_clears_it(page, game):
    before = game.read_bytes()
    type_in(page, "Brightness (%)", "900")
    page.buttons["Publish"].invoke()
    assert "Not published" in page.status.cget("text") and "between 5 and 500%" in page.status.cget("text")
    assert game.read_bytes() == before
    page.buttons["Undo"].invoke()
    assert page.status.cget("text") == "Matches the game."


def test_new_kind_compare_and_remove(page, monkeypatch):
    monkeypatch.setattr(lamp_panel.simpledialog, "askstring", lambda *a, **k: "Quay")
    page.copy_button.invoke()
    page.update()
    assert page.lab.lamp_pick == ("kind", "quay") and page.lab.lamp_doc.dirty
    slider = next(w for w in walk(page.panel) if isinstance(w, tk.Scale))
    slider.set(200)
    page.update()
    assert page.kinds.row("quay")["brightness"] == 2.0
    for show in range(3):
        page.show_box.current(show)
        page.pick_show()
        page.update()
    page.reset_button.invoke()
    page.update()
    assert page.lab.lamp_pick == ("kind", "town") and not page.kinds.is_new("quay")


def test_every_lamp_opens_and_a_link_goes_to_the_plain_lamp(page):
    from art_pipeline_suite import studio_links

    for pick in list(page.tiles):
        page.choose(pick)
        page.update()
        assert page.lab.lamp_pick == pick and not page.lab.lamp_doc.dirty, pick  # Showing a lamp changes nothing.
    assert studio_links.open(page.lab, "lamp", "motorway/flooded")
    assert page.lab.lamp_pick == ("plain", "motorway")


def test_clicking_a_lamp_knocks_it_down_in_the_picture_only(page):
    number, (x0, y0, x1, y1) = page.lamps[0]
    page.knock((x0 + x1) / 2, (y0 + y1) / 2)
    page.update()
    assert number in page.view.punched and number not in [n for n, _ in page.lamps]
    page.stand_up()
    page.update()
    assert not page.view.punched and not page.lab.lamp_doc.dirty
