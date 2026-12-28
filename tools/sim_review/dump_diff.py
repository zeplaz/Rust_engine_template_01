"""Compare two sim-run dumps field by field.

    python tools/sim_review/dump_diff.py <a.json> <b.json>

Prints the ignore list, then equal or each differing field with both values.
Exit 0 when equal, 1 when a compared field differs, 2 when a file cannot be read.
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

# Wall-clock, frame timing and run identity. Each entry is a dotted path prefix.
IGNORE = (
    ("run_id", "wall-clock stamp mixed into the run identity"),
    ("written_at_epoch_secs", "wall-clock time the dump file was written"),
    ("perf", "frame times, hitch samples and wall milliseconds"),
    ("system_ms", "per-system wall milliseconds"),
    ("system_span_ms", "per-system span wall milliseconds"),
    ("launch.cwd", "process working directory"),
    ("launch.log_path", "path of the run log"),
    ("launch.dump_path", "path of the dump file"),
)


def ignored(path: str) -> str | None:
    for prefix, reason in IGNORE:
        if path == prefix or path.startswith(prefix + "."):
            return reason
    return None


def walk(value, path=""):
    if isinstance(value, dict):
        for key in sorted(value):
            child = f"{path}.{key}" if path else str(key)
            yield from walk(value[key], child)
    elif isinstance(value, list):
        for i, item in enumerate(value):
            yield from walk(item, f"{path}[{i}]")
        if not value:
            yield path, value
    else:
        yield path, value


def diff_dumps(a, b):
    """Return differing compared fields as (path, left, right). Missing sections count."""
    left = dict(walk(a))
    right = dict(walk(b))
    rows = []
    for path in sorted(set(left) | set(right)):
        if ignored(path):
            continue
        if path not in left:
            rows.append((path, "<missing>", right[path]))
        elif path not in right:
            rows.append((path, left[path], "<missing>"))
        elif left[path] != right[path]:
            rows.append((path, left[path], right[path]))
    return rows


def load(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def main(argv=None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    print("ignore list:")
    for prefix, reason in IGNORE:
        print(f"  {prefix}: {reason}")
    if len(argv) != 2:
        print("usage: python tools/sim_review/dump_diff.py <a.json> <b.json>", file=sys.stderr)
        return 2
    try:
        a, b = load(Path(argv[0])), load(Path(argv[1]))
    except (OSError, json.JSONDecodeError) as err:
        print(err, file=sys.stderr)
        return 2
    rows = diff_dumps(a, b)
    if not rows:
        print("equal")
        return 0
    for path, left, right in rows:
        print(f"{path}: {left!r} | {right!r}")
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
