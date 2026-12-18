"""Role choice is an explicit metadata edit and preserves the authored plan."""
from dataclasses import replace

import pytest

from rust_engine_mcp import game_test, study_equipment
from rust_engine_mcp.study_plan import catalog_building
from rust_engine_mcp.study_role import role_review, with_role


REFINERY = "industrial_fuel_refinery"


def test_utility_room_uses_promotion_key():
    from rust_engine_mcp.study_role import process_note
    _, base, _ = catalog_building(REFINERY)
    draft = replace(base, zones=tuple((x, y, "Utility room") for x, y in base.heights()))
    assert "2× base load" in process_note(draft)


def test_operating_profile_matches_engine_fixture():
    import json
    from pathlib import Path
    from rust_engine_mcp.study_role import operating_profile
    cases = Path(__file__).parent / "fixtures" / "studio_tag_numbers.json"
    for case in json.loads(cases.read_text(encoding="utf8")):
        profile = operating_profile(case["productive"], case["tags"])
        assert profile["workers"] == case["workers"]
        assert profile["buffer"] == pytest.approx(case["buffer"])
        assert profile["load_factor"] * case["base"] == pytest.approx(case["power"])


def test_role_review_preserves_geometry_ports_and_unlinked_draft():
    _, base, _ = catalog_building(REFINERY)
    empty = tuple((x, y, 0) for y in range(5, base.depth) for x in range(base.width))
    draft = replace(base, catalog_id="", edits=empty)
    draft = study_equipment.place(draft, 3, 7, "cdu_column")
    result = role_review(draft, REFINERY)
    assert draft.catalog_id == ""
    assert result["candidate"] == replace(draft, catalog_id=REFINERY)
    assert with_role(result["candidate"], "") == draft
    # The CDU stands beyond the authored street face.
    assert result["link"]["status"] == game_test.ERROR
    assert result["envelope"] == (3, 3)
    assert result["occupied_tiles"] == 6
    assert result["built_m2"] == len(draft.heights()) * 16
    assert result["open_m2"] == base.width * (base.depth - 5) * 16
    assert result["recipe"]["missing"]
    assert result["recipe"]["present"]
    assert sum(result["ports"].values()) == len(study_equipment.library()[1]["cdu_column"]["ports"])


def test_role_conflict_agrees_with_game_report_without_replacing_plan():
    _, base, _ = catalog_building(REFINERY)
    draft = replace(base, catalog_id="", width=8)
    result = role_review(draft, REFINERY)
    assert result["link"]["status"] == game_test.READS
    assert result["candidate"].width == draft.width
    assert result["candidate"].heights() == draft.heights()
    report = game_test.coverage(result["candidate"])
    assert result["link"] in report
    assert role_review(draft, "")["link"]["status"] == game_test.PARTLY
    with pytest.raises(ValueError, match="Unknown role"):
        with_role(draft, "no_such_catalogue_role")
