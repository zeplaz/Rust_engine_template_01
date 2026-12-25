"""How the game moves a wave or highlight mask: a preview of ``drifting_layer`` in water_field.wgsl.

Same steps and constants as the shader, on float32 and with nearest pixels. Picture space, y down.
"""
import numpy as np

CYCLE_S, BEND, STILL_FLOW = 5.0, 1.1, .012


def _hash(x, y):
    x, y = (x * .1031) % 1, (y * .1030) % 1
    add = x * (y + 33.33) + y * (x + 33.33)
    x, y = x + add, y + add
    return ((x + y) * x) % 1


def _noise(x, y):
    i, j = np.floor(x), np.floor(y)
    u, v = x - i, y - j
    u, v = u * u * (3 - 2 * u), v * v * (3 - 2 * v)
    top = _hash(i, j) * (1 - u) + _hash(i + 1, j) * u
    low = _hash(i, j + 1) * (1 - u) + _hash(i + 1, j + 1) * u
    return top * (1 - v) + low * v


def _step(low, high, x):
    x = np.clip((x - low) / (high - low), 0, 1)
    return x * x * (3 - 2 * x)


def _life(mask, x, y, vx, vy, t, shift, span):
    life = t / CYCLE_S + shift
    seed, age = np.floor(life) % 64 + shift * 34, life % 1
    qx = (x - vx * (age - .5) * CYCLE_S) / span
    qy = (y - vy * (age - .5) * CYCLE_S) / span
    at = _noise(qx * 1.7 + seed * 3.7, qy * 1.7 + seed * 1.3) * 6
    n = np.floor(at)
    h, w = mask.shape

    def read(k):
        u, v = (qx + (.754 * k) % 1) % 1, (qy + (.569 * k) % 1) % 1
        return mask[(v * h).astype(np.intp) % h, (u * w).astype(np.intp) % w]
    mix = _step(.3, .7, at - n)
    return (read(n + seed * 5) * (1 - mix) + read(n + 1 + seed * 5) * mix) * _step(0, .7, 1 - abs(1 - 2 * age))


def drift(mask, x, y, t, velocity, span, flow=(0., 0.)):
    """Strength (0 to 1) of ``mask`` (uint8) at tile points ``x, y`` after ``t`` seconds."""
    mask = np.asarray(mask, np.float32) / 255
    x, y, t = np.asarray(x, np.float32), np.asarray(y, np.float32), float(t)
    fx, fy = flow
    # Plain floats, so the arrays stay float32.
    velocity, span = [float(v) for v in velocity], float(span)
    current, speed = float(np.hypot(fx, fy)), float(np.hypot(*velocity))
    carried = float(_step(STILL_FLOW, STILL_FLOW * 3, current))
    vx, vy = (still * (1 - carried) + f / max(current, 1e-4) * speed * carried
              for still, f in zip(velocity, (fx, fy)))
    sx, sy, kx, ky = x * .23 + t * .05, y * .23 - t * .04, x * .71 - t * .13, y * .71 + t * .11
    bx = _noise(sx, sy) + .35 * _noise(kx, ky)
    by = _noise(sx + 19.3, sy + 7.1) + .35 * _noise(kx + 5.7, ky + 31.9)
    qx, qy = x + (bx - .675) * 2 * BEND, y + (by - .675) * 2 * BEND
    clock = t + _noise(x * .08 + 41, y * .08 + span) * 2 * CYCLE_S
    marks = sum(_life(mask, qx, qy, vx, vy, clock, shift, span) for shift in (0., .5))
    busy = _step(.2, .7, _noise((x - velocity[0] * t * .3) * .11 + span, (y - velocity[1] * t * .3) * .11 + 3))
    return np.minimum(1, marks * (.45 + .8 * busy))
