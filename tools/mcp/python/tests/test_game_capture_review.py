"""Contract tests for the optional game capture comparison window."""
from pathlib import Path


SUITE = Path(__file__).parents[2] / "art_pipeline_suite"


def test_capture_review_is_compact_and_tolerates_missing_files() -> None:
    source = (SUITE / "game_capture_review.py").read_text(encoding="utf-8")
    assert "def open_capture_review(parent" in source
    assert "Capture missing" in source
    assert "<Escape>" in source
    assert "thumbnail" in source


def test_capture_review_has_click_to_enlarge_and_theme_tokens() -> None:
    source = (SUITE / "game_capture_review.py").read_text(encoding="utf-8")
    assert "<Button-1>" in source
    assert "_enlarge(window" in source
    assert "aps_theme.COLOR_PANEL_BG" in source
