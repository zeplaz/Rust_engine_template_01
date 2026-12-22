"""Pure process-kit port validation shared by publication and connector preview.

Port metadata describes compatibility only; it never declares a simulation route.
"""
import math
import re


DIRECTIONS = {"input", "output", "bidirectional"}
KINDS = {"Pipe", "Conveyor", "Power", "Rail"}
FACINGS = {"North", "East", "South", "West", "Up"}
_ID = re.compile(r"[A-Za-z0-9_.-]{1,64}", re.ASCII)


def _finite_number(value):
    if type(value) not in (float, int):
        return False
    try:
        return math.isfinite(value) and abs(value) <= 3.4028234663852886e38
    except OverflowError:
        return False


def port_problem(port, span_x, span_y, height):
    """First malformed port field, in kit-local metres, or None."""
    if not isinstance(port, dict):
        return "port must be a record"
    if not isinstance(port.get("id"), str) or not _ID.fullmatch(port["id"]):
        return "port ID must be nonempty and folder-safe"
    if (not isinstance(port.get("kind"), str) or port["kind"] not in KINDS
            or not isinstance(port.get("facing"), str) or port["facing"] not in FACINGS):
        return "port has a bad kind or facing"
    local = port.get("local_m")
    if not isinstance(local, (tuple, list)) or len(local) != 3 or not all(map(_finite_number, local)):
        return "port local_m must contain three finite coordinates"
    if not all(0 <= n <= bound for n, bound in zip(local, (span_x, span_y, height))):
        return "port lies outside the piece"
    direction = port.get("direction")
    if direction is not None and (not isinstance(direction, str) or direction not in DIRECTIONS):
        return "port direction must be input, output or bidirectional"
    resource = port.get("resource_id")
    if resource is not None and (not isinstance(resource, str) or not _ID.fullmatch(resource)):
        return "port resource_id must be a nonempty stable ID"
    capacity = port.get("capacity_per_tick")
    if capacity is not None and (not _finite_number(capacity) or capacity < 1.401298464324817e-45):
        return "port capacity_per_tick must be finite and positive"
    clearance = port.get("clearance_m")
    if clearance is not None and (not _finite_number(clearance) or clearance < 0):
        return "port clearance_m must be finite and nonnegative"
    return None


def port_pair_problem(start, end, *, ordered=True):
    """Compatibility of two port definitions, not a claim of connected service.

    Missing direction/resource has no inferred semantics. Ordered runs retain their
    start/end order; for a browsing suggestion either direction may be considered.
    """
    if not isinstance(start.get("kind"), str) or start["kind"] not in KINDS or start["kind"] != end.get("kind"):
        return "port kinds are incompatible"
    a, b = start.get("resource_id"), end.get("resource_id")
    if a is not None and b is not None and a != b:
        return "port resources are incompatible"
    a, b = start.get("direction"), end.get("direction")
    if any(v is not None and (not isinstance(v, str) or v not in DIRECTIONS) for v in (a, b)):
        return "invalid port direction"
    forward = a != "input" and b != "output"
    reverse = b != "input" and a != "output"
    if not forward and (ordered or not reverse):
        return "port directions are incompatible"
    return None
