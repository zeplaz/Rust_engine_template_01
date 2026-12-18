from rust_engine_mcp.study_wall_finish import Finish, decode, encode, sign_stroke
from rust_engine_mcp.surface_rules import Surface
import pytest


def test_stroke_fills_skipped_pixels_in_both_directions():
    assert sign_stroke(0, 51) == (0, 17, 34, 51)
    assert sign_stroke(51, 0) == (51, 34, 17, 0)
    assert sign_stroke(127, 127) == (127,)


def test_stroke_rejects_outside_grid():
    with pytest.raises(ValueError):
        sign_stroke(0, 128)


def test_sign_pixels_roundtrip():
    pixels = sign_stroke(0, 51)
    layers = {(1, 2, 0, 3): Finish(Surface(), sign="EXIT", pixels=pixels)}
    assert decode(encode(layers)) == layers
