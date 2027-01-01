"""STU-GEN: three generated designs side by side, one undo step to accept, and the seed kept with the draft."""
from __future__ import annotations

from dataclasses import replace
import json
import time

import pytest

from art_pipeline_suite import design_choices as dc
from rust_engine_mcp import studio_projects
from rust_engine_mcp.design_study import Study, home_starter, read_project

from test_study_equipment import equip, lab, open_refinery, settle  # noqa: F401  (lab is a fixture)

RAW_NAMES = ("facade", "detail_seed", "setback", "wing", "Kiln", "Corner L", "Ribbon", "_")


@pytest.fixture
def projects(tmp_path, monkeypatch):
    monkeypatch.setattr(studio_projects, "projects_root", lambda: tmp_path / "projects")
    return tmp_path / "projects"


def open_draft(lab, name, study):
    path = studio_projects.new_project("Building", name, study)
    lab.select("Building", "Plan")
    lab.activate("Building", study, path, name)
    lab.select("Building", "Plan")
    settle(lab)
    return path


def compare(lab):
    win = lab.compare_designs()
    wait(lab, win)
    return win


def wait(lab, win):
    deadline = time.perf_counter() + 30
    while win.poll_job:
        lab.update()
        assert not lab.errors, lab.errors
        assert time.perf_counter() < deadline
        time.sleep(.01)


def choices(win):
    return [item for item in win.found if isinstance(item, dc.Choice)]


@pytest.mark.parametrize("starter", ["Detached house", "Corner shop"])
def test_house_and_shop_accept_save_reopen_and_repeat(lab, projects, starter):
    start = home_starter(starter)
    path = open_draft(lab, starter, start)
    past = len(lab.history["Building"])
    win = compare(lab)
    row = choices(win)
    assert len(row) == 3 and len({c.seed for c in row}) == 3
    assert len({(c.heading, c.text) for c in row}) == 3
    for card, choice in zip(win.cards, row):
        assert card["seed"].cget("text").startswith(f"Seed {choice.seed}")
        words = card["heading"].cget("text") + card["text"].cget("text")
        assert "yours" in words and not any(raw in words for raw in RAW_NAMES), words
        assert card["picture"].photo.width() == dc.PICTURE[0]
    home = starter == "Detached house"
    assert all((c.design.door in ("Residential", "Brick entry")) == home or not home for c in row)
    assert lab.draft == start  # Looking changes nothing.

    win.cards[1]["use"].invoke()
    settle(lab)
    chosen = row[1]
    assert lab.draft == chosen.design and lab.draft.catalog_id == ""
    assert len(lab.history["Building"]) == past + 1
    assert not win.winfo_exists()
    lab.travel(False)
    assert lab.draft == start and lab.generated is None
    lab.travel(True)
    assert lab.draft == chosen.design and lab.generated["seed"] == chosen.seed

    assert lab.save_draft()
    other = home_starter("Flat")
    lab.activate("Building", other, studio_projects.new_project("Building", "Other", other), "Other")
    assert lab.generated is None
    lab.load_path(path, starter)
    lab.select("Building", "Plan")
    settle(lab)
    assert lab.draft == chosen.design and lab.generated["seed"] == chosen.seed
    again, _ = dc.make(lab.draft, chosen.seed, kind=dc.building_type(lab.draft, lab.generated),
                       record=lab.generated)
    assert again == chosen.design
    win = compare(lab)
    assert choices(win)[0].seed == chosen.seed and choices(win)[0].design == lab.draft
    assert "the design you have open" in win.cards[0]["text"].cget("text")
    assert win.cards[0]["use"].cget("state") == "disabled" and win.cards[1]["use"].cget("state") == "normal"
    win.destroy()
    lab.update()
    assert not lab.errors


@pytest.mark.parametrize("keep", [True, False])
def test_plant_repeats_from_its_saved_file_with_and_without_own_equipment(tmp_path, keep):
    source = replace(equip(open_refinery(), 3, 7, "fired_heater", 1), locks=((3, 7),))
    for seed in range(4):
        design, record = dc.make(source, seed, keep=keep)
        path = tmp_path / f"{seed}.json"
        studio_projects.save_project(path, "Building", "Plant", design)
        dc.write_record(path, record)
        draft, saved = read_project(path)[0], dc.read_record(path)
        assert draft == design and saved == record and saved["added"]
        assert dc.own_equipment(draft, saved) == source.equipment
        assert dc.make(draft, seed, record=saved)[0] == design


def test_two_accepted_designs_and_a_new_branch_keep_the_right_seed(lab, projects):
    open_draft(lab, "Shop", home_starter("Corner shop"))
    for seed in (4, 9):
        design, record = dc.make(lab.draft, seed, kind=dc.SHOP, record=lab.generated)
        assert lab.accept_generated(design, record, "")
    lab.commit(replace(lab.draft, density=3), True)
    assert lab.generated["seed"] == 9  # Editing keeps where the design came from.
    lab.travel(False)
    lab.travel(False)
    assert lab.generated["seed"] == 4
    lab.travel(False)
    assert lab.generated is None
    lab.commit(replace(lab.draft, density=5), True)
    lab.travel(False)
    lab.travel(True)
    assert lab.generated is None  # Redoing a plain edit brings no seed.
    settle(lab)


def test_old_and_damaged_seed_records_open_as_before(lab, projects):
    study = Study(shape="Block", width=6, depth=5)
    path = open_draft(lab, "Old", study)
    before = path.read_bytes()
    assert dc.FILE_KEY not in json.loads(before)
    assert lab.generated is None
    assert lab.save_draft()
    assert path.read_bytes() == before
    for bad in (None, 5, {}, {"seed": "3"}, {"seed": True}, {"seed": -1}, {"seed": 1, "added": [[1]]},
                {"seed": 1, "building_type": "Castle"}):
        path.write_text(json.dumps(dict(json.loads(before), generated=bad)), encoding="utf-8")
        assert dc.read_record(path) is None
        assert read_project(path)[0] == study


def test_row_controls_ask_again_and_refuse_a_bad_seed(lab, projects):
    open_draft(lab, "House", home_starter("Detached house"))
    win = compare(lab)
    first = [c.seed for c in choices(win)]
    win.more.invoke()
    wait(lab, win)
    assert min(c.seed for c in choices(win)) > max(first)
    win.first.set("lots")
    win.show()
    assert "whole number" in win.message.cget("text")
    win.first.set("7")
    win.show()
    win.kind.set(dc.SHOP)
    win.show()  # A second request replaces the first while it is still drawing.
    wait(lab, win)
    assert choices(win)[0].seed == 7 and choices(win)[0].record["building_type"] == dc.SHOP
    past = len(lab.history["Building"])
    win.show()
    win.destroy()  # Closing mid-draw leaves the draft alone.
    settle(lab)
    assert len(lab.history["Building"]) == past and not lab.errors
