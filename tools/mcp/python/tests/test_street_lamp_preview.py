from rust_engine_mcp.street_lamp_preview import STATES, fixture_for_state, load_styles, preview_image


def test_style_pack_has_tier_defaults():
    styles = load_styles()
    assert styles["paved"]["spacing_m"] == 30.0
    assert styles["motorway"]["pole_h_m"] > styles["gravel"]["pole_h_m"]


def test_preview_states_match_engine_read():
    assert fixture_for_state("washed_out", 0) == "gone"
    assert fixture_for_state("fallen", 0) == "gone"
    assert fixture_for_state("stripped", 0) == "gone"
    assert fixture_for_state("burnt_out", 1) == "burnt_out"
    assert fixture_for_state("flooded", 0) == "standing_dark"
    assert fixture_for_state("damaged", 1) == "standing_dark"
    assert fixture_for_state("damaged", 0) == "standing_lit"
    assert fixture_for_state("intact_night", 0) == "standing_lit"
    assert fixture_for_state("intact_night", 1, punched=(1,)) == "gone"
    gravel = preview_image("gravel", "intact_night")
    motorway = preview_image("motorway", "intact_night")
    assert gravel.size == motorway.size == (640, 180)
    for state in STATES:
        image = preview_image("paved", state)
        assert image.size == (640, 180)
