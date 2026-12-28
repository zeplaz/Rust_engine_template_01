"""PK-4: kit review names what is missing or out of reach, and starters pass it."""
from dataclasses import replace

import pytest

from rust_engine_mcp import study_equipment as eq
from rust_engine_mcp import study_kit_review as kr
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.study_materials import export_review

REFINERY = Study(shape="Block", catalog_id="industrial_fuel_refinery")


def bad(study, check, family=None):
    return [r for r in kr.kit_review(study, family) if r["check"] == check and r["ok"] is False]


def without(study, pid):
    row = next(r for r in study.equipment if r[2] == pid)
    return eq.place(study, row[0], row[1], pid, remove=True)


def test_missing_column_warns_in_plain_words_and_can_be_added():
    plan = without(kr.starter(REFINERY, 1), "cdu_column")
    rows = bad(plan, "units")
    assert [r["text"] for r in rows] == ["Distillation is missing. Add CDU column."]
    fixed = kr.add_missing(plan)
    assert not bad(fixed, "units") and not bad(fixed, "aisle")
    assert set(plan.equipment) < set(fixed.equipment)
    assert kr.add_missing(fixed) == fixed


def test_blocked_aisle_warns_and_names_the_unit():
    plan = kr.starter(REFINERY, 1)
    x, y, pid, turn = next(r for r in plan.equipment if r[2] == "cdu_column")
    ring = kr._around(eq.cells(eq.library()[1][pid], x, y, turn))
    # A pool is open ground nobody can walk on.
    blocked = replace(plan, yard=tuple((cx, cy, "Pool") for cx, cy in sorted(ring)))
    rows = bad(blocked, "aisle")
    assert len(rows) == 1 and rows[0]["text"].startswith("CDU column cannot be reached")
    assert (x, y) in rows[0]["cells"] and rows[0]["game"] == "Not in engine yet"


def test_a_unit_walled_off_from_the_door_is_not_reachable():
    plan = kr.starter(REFINERY, 1)
    # Ground beside the unit is open, but a pool row cuts it off from the door side.
    door_y = plan.primary_door[1]
    cut = replace(plan, yard=tuple((x, door_y - 2, "Pool") for x in range(plan.width)))
    assert bad(cut, "aisle")


def test_flare_ring_optional_units_and_tank_walls_are_listed():
    rows = kr.kit_review(kr.starter(REFINERY, 1))
    flare = next(r for r in rows if r["check"] == "flare")
    assert flare["ok"] and "2 clear bays" in flare["text"]
    standard = next(r for r in kr.kit_review(kr.starter(REFINERY, 5)) if r["check"] == "flare")
    assert standard["ok"] and "1 clear bays" in standard["text"]
    assert "hydrocracking" in next(r for r in rows if r["check"] == "optional")["text"]
    pieces = eq.library()[1]
    assert kr.walled(pieces["product_tank_pen"]) and kr.walled(pieces["crude_tank_floating"])
    assert not kr.walled(pieces["tank_battery"])
    assert {r["game"] for r in rows} <= {"Reads", "Partly", "Not in engine yet"}


def cases():
    for family, kit in eq.library()[0].items():
        for recipe in kit["recipes"]:
            if kr.is_process(recipe):
                yield family, recipe["target"].get("Catalog", "")


@pytest.mark.parametrize("family,role", list(cases()))
def test_every_process_starter_passes_review_and_export(family, role):
    study = Study(shape="Block", catalog_id=role)
    seen = set()
    for seed in range(4):
        plan = kr.starter(study, seed, family)
        assert plan == kr.starter(study, seed, family)
        assert plan.equipment and kr.kit_review(plan, family)
        assert not [r for r in kr.kit_review(plan, family) if r["ok"] is False]
        assert not eq.review(plan) and export_review(plan)["enabled"]
        seen.add(plan.equipment)
    assert len(seen) > 1 or len(plan.equipment) == 1, "the seed changes nothing"


def test_every_process_family_has_a_starter():
    assert {f for f, _ in cases()} == set(eq.families()) - {"residential"} - {
        f for f in eq.families() if not eq.library()[0][f]["recipes"]}


def test_houses_and_unlinked_designs_have_no_kit_review():
    assert kr.kit_review(Study()) == []
    with pytest.raises(ValueError, match="no process equipment"):
        kr.starter(Study())


def test_review_page_adds_units_and_undoes_a_starter(monkeypatch):
    tk = pytest.importorskip("tkinter")
    from tkinter import messagebox
    try:
        root = tk.Tk()
    except tk.TclError as exc:
        pytest.skip(f"Tk unavailable: {exc}")
    root.withdraw()
    from art_pipeline_suite.design_lab import DesignLab
    from art_pipeline_suite.operations_panel import build_review_panels
    lab = DesignLab(root)
    try:
        lab.pack()
        first = without(kr.starter(REFINERY, 1), "cdu_column")
        lab.commit(first, rebuild=True)
        host = tk.Frame(root)
        build_review_panels(lab, host)
        lab.add_missing_button.invoke()
        fixed = lab.drafts["Building"]
        assert not bad(fixed, "units")
        monkeypatch.setattr(messagebox, "askyesno", lambda *a, **k: False)
        build_review_panels(lab, host)
        assert lab.add_missing_button is None
        lab.starter_button.invoke()
        assert lab.drafts["Building"] == fixed
        monkeypatch.setattr(messagebox, "askyesno", lambda *a, **k: True)
        lab.starter_button.invoke()
        assert lab.drafts["Building"] == kr.starter(fixed)
        lab.travel(False)
        assert lab.drafts["Building"] == fixed
    finally:
        root.destroy()
