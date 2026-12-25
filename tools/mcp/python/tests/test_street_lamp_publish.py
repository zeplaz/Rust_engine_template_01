"""Street-lamp publishing: the document and the real buttons. Everything is written to a temporary folder."""

import json
import tkinter as tk

import pytest

from art_pipeline_suite import lamp_panel
from rust_engine_mcp import street_lamp_document as sd
from test_study_equipment import lab  # noqa: F401  (fixture)

PACK = (b'{\r\n  "schema": "street_lamp_styles_v1",\r\n  "styles": {\r\n'
        b'    "paved": {"pole_h_m": 6.0, "bulb_half": 0.07, "spacing_m": 30.0, "on_from_night": 0.25,\r\n'
        b'              "colour": "#ffd27a", "power_draw":   1.50}\r\n  }\r\n}\r\n')


@pytest.fixture
def pack(tmp_path, monkeypatch):
    real = sd.path()
    before = real.read_bytes()
    game = tmp_path / "styles.json"
    game.write_bytes(PACK)
    monkeypatch.setattr(sd, "path", lambda: game)
    monkeypatch.setattr(sd, "drafts_root", lambda: tmp_path / "drafts")
    yield game
    assert real.read_bytes() == before


def test_publish_changes_only_the_edited_values_and_undoes(pack):
    doc = sd.LampDocument.open()
    doc.set("paved", "pole_h_m", 7.5)
    doc.set("paved", "colour", "#ffffff")
    assert doc.others("paved") == {"power_draw": 1.5}
    doc.publish()
    assert pack.read_bytes() == PACK.replace(b'"pole_h_m": 6.0', b'"pole_h_m": 7.5').replace(b"#ffd27a", b"#ffffff")
    assert not doc.value and doc.can_undo_publish()
    doc.undo_publish()
    assert pack.read_bytes() == PACK and not doc.can_undo_publish()


def _locked_once(monkeypatch):
    """The first swap of a file finds it held, as a virus scanner does on Windows."""
    import os

    real, tries = os.replace, []

    def replace(source, target):
        tries.append(target)
        if len(tries) == 1:
            raise PermissionError(5, "Access is denied")
        real(source, target)

    monkeypatch.setattr(os, "replace", replace)
    return tries


def test_a_file_held_for_a_moment_is_published_all_the_same(pack, tmp_path, monkeypatch):
    from rust_engine_mcp import vehicle_document as vd

    tries = _locked_once(monkeypatch)
    doc = sd.LampDocument.open()
    doc.set("paved", "pole_h_m", 7.5)
    doc.publish()
    assert b'"pole_h_m": 7.5' in pack.read_bytes() and len(tries) >= 2
    monkeypatch.undo()
    tries = _locked_once(monkeypatch)
    vd._write(tmp_path / "vehicle.ron", "(kept)")
    assert (tmp_path / "vehicle.ron").read_text(encoding="utf-8") == "(kept)" and len(tries) == 2
    assert not list(tmp_path.glob("*.tmp"))


@pytest.mark.parametrize("key,value,words", [("pole_h_m", 80.0, "between 3 and 12 m"),
                                             ("colour", "red", "#ffd27a"),
                                             ("on_from_night", float("nan"), "between 0 and 1")])
def test_refused_publish_leaves_the_file(pack, key, value, words):
    doc = sd.LampDocument.open()
    doc.set("paved", "spacing_m", 40.0)
    doc.set("paved", key, value)
    with pytest.raises(ValueError, match=words):
        doc.publish()
    assert pack.read_bytes() == PACK and not sd.undo_path().exists()


def test_values_the_studio_does_not_know_cannot_be_set(pack):
    with pytest.raises(ValueError):
        sd.LampDocument.open().set("paved", "power_draw", 9.0)


def test_later_hand_edit_blocks_publish_and_undo(pack):
    doc = sd.LampDocument.open()
    doc.set("paved", "spacing_m", 40.0)
    pack.write_bytes(PACK.replace(b"0.07", b"0.08"))
    with pytest.raises(ValueError, match="changed"):
        doc.publish()
    doc.publish(replace_newer=True)
    assert b"0.08" in pack.read_bytes() and b'"spacing_m": 40.0' in pack.read_bytes()
    pack.write_bytes(pack.read_bytes() + b"\n")
    with pytest.raises(ValueError, match="left as it is"):
        doc.undo_publish()


def test_draft_comes_back(pack):
    doc = sd.LampDocument.open()
    doc.set("paved", "spacing_m", 45.0)
    assert doc.dirty
    doc.save_draft()
    again = sd.LampDocument.open()
    assert again.styles()["paved"]["spacing_m"] == 45.0 and not again.dirty and pack.read_bytes() == PACK


def walk(widget):
    yield widget
    for child in widget.winfo_children():
        yield from walk(child)


@pytest.fixture
def page(lab, pack):
    plain = lab.street_lamps

    def with_panel():
        plain()
        lamp_panel.attach(lab)

    lab.street_lamps = with_panel
    lab.lamp_tier, lab.lamp_state = tk.StringVar(lab, "paved"), tk.StringVar(lab, "intact_night")
    lab.street_lamps()
    lab.update()
    return lab


def press(lab, words):
    found = [w for w in walk(lab.page) if isinstance(w, tk.Button) and w.cget("text") == words]
    assert len(found) == 1, words
    found[0].invoke()
    lab.update()


def entry(lab, title):
    for widget in walk(lamp_panel.current(lab)):
        if isinstance(widget, tk.Label) and widget.cget("text") == title:
            return next(w for w in widget.master.winfo_children() if w.winfo_class() == "TEntry")
    raise AssertionError(title)


def type_in(lab, title, text):
    box = entry(lab, title)
    box.delete(0, "end")
    box.insert(0, text)


def status(lab):
    return lamp_panel.current(lab).status.cget("text")


def test_two_steps_publish_from_the_page(page, pack):
    picture = lamp_panel.current(page).picture
    first = str(picture.cget("image"))
    type_in(page, "Post height (m)", "9")
    press(page, "Publish")  # A typed value is taken without pressing Enter.
    assert json.loads(pack.read_bytes())["styles"]["paved"]["pole_h_m"] == 9.0
    assert status(page).startswith("Published") and str(picture.cget("image")) != first
    press(page, "Undo last publish")
    assert pack.read_bytes() == PACK
    assert not page.errors


def test_unsaved_mark_undo_redo_and_refusal(page, pack):
    type_in(page, "Post spacing (m)", "500")
    press(page, "Publish")
    assert "Not published" in status(page) and "between 10 and 120 m" in status(page)
    assert pack.read_bytes() == PACK
    press(page, "Undo")
    assert status(page) == "Matches the game."
    press(page, "Redo")
    assert "1 change not published yet" in status(page) and page.lamp_doc.dirty
    press(page, "Save draft")
    assert "saved as a draft" in status(page) and sd.draft_path().is_file()
    assert lamp_panel.attach(page) is lamp_panel.current(page)
    words = " ".join(w.cget("text") for w in walk(lamp_panel.current(page)) if isinstance(w, tk.Label))
    assert "power_draw = 1.5" in words and "_m" not in words.replace("power_draw", "")
    assert not page.errors
