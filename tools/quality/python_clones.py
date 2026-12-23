"""Compare normalized Python functions against the base tree, or report all groups."""
import argparse
import ast
import copy
import hashlib
import json
import os
from collections import defaultdict
from pathlib import Path
import subprocess


def git(*args):
    return subprocess.check_output(["git", *args])


def files(*args):
    return set(filter(None, git(*args, "--", "*.py", ":!docs/archive/**").decode().split("\0")))


class Locals(ast.NodeTransformer):
    def __init__(self, node):
        self.names = {}
        for part in ast.walk(node):
            if isinstance(part, ast.arg):
                self.names.setdefault(part.arg, f"v{len(self.names)}")
            elif isinstance(part, ast.Name) and isinstance(part.ctx, ast.Store):
                self.names.setdefault(part.id, f"v{len(self.names)}")

    def visit_Name(self, node):
        node.id = self.names.get(node.id, node.id)
        return node


def functions(source, path):
    tree = ast.parse(source, filename=path)
    for node in ast.walk(tree):
        if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            continue
        body = node.body
        if body and isinstance(body[0], ast.Expr) and isinstance(body[0].value, ast.Constant):
            body = body[1:]
        size = sum(1 for statement in body for _ in ast.walk(statement))
        if size < 100:
            continue
        # Keep nested definitions intact for their own fingerprints.
        normalized = Locals(node).visit(ast.Module(body=copy.deepcopy(body), type_ignores=[]))
        key = hashlib.sha256(ast.dump(normalized).encode()).hexdigest()
        yield key, dict(file=path, line=node.lineno, name=node.name, size=size)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--all", action="store_true")
    args = parser.parse_args()
    base = os.environ.get("QUALITY_BASE", "HEAD")
    tracked = files("ls-files", "-z")
    extra = files("ls-files", "--others", "--exclude-standard", "-z")
    changed = files("diff", "--no-renames", "--name-only", "-z", base)
    before = defaultdict(int)
    after = defaultdict(list)
    skipped = []
    for path in sorted(tracked | extra):
        if not Path(path).is_file():
            continue
        try:
            for key, row in functions(Path(path).read_bytes(), path):
                after[key].append(row)
                if not args.all and path not in changed | extra:
                    before[key] += 1
        except (SyntaxError, ValueError) as error:
            skipped.append([path, str(error)])
    if not args.all:
        existing = set(git("ls-tree", "-r", "--name-only", "-z", base).decode().split("\0"))
        for path in changed & existing:
            try:
                for key, _ in functions(git("show", f"{base}:{path}"), path):
                    before[key] += 1
            except (SyntaxError, ValueError):
                pass
    groups = [rows for key, rows in after.items() if len(rows) > max(1, before[key])]
    groups.sort(key=lambda rows: rows[0]["size"] * (len(rows) - 1), reverse=True)
    out = Path("debug_runs/quality")
    out.mkdir(parents=True, exist_ok=True)
    report = out / ("python_inventory.json" if args.all else "python_clones.json")
    report.write_text(json.dumps(dict(groups=groups, skipped=skipped), indent=2), encoding="utf8")
    print(f"{len(groups)} Python clone groups, {len(skipped)} skipped. See {report}")
    if not args.all and (groups or any(path in changed | extra for path, _ in skipped)):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
