"""Sim review charts for agents: render matplotlib charts from a sim dump into `charts/<domain>/<label>/`.

Thin wrapper over `tools/sim_review/charts_all.py` (the one chart entry point; see
`tools/sim_review/chart_out.py` for where charts go). Runs it with the Python that has matplotlib:
`RUST_ENGINE_CHART_PYTHON`, else this interpreter, else `python` on PATH.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

from rust_engine_mcp import paths

# Keep in step with the plan list in tools/sim_review/charts_all.py.
DOMAINS = (
    "perf",
    "dam_flood",
    "logistics",
    "ecology_flood",
    "power",
    "overview",
    "network",
    "economy",
    "chain",
    "rail",
    "air_defense",
    "construction",
    "water_layers",
)


def _python() -> str:
    env = os.environ.get("RUST_ENGINE_CHART_PYTHON")
    if env:
        return env
    try:
        import matplotlib  # noqa: F401

        return sys.executable
    except ImportError:
        return shutil.which("python") or sys.executable


def render_charts(dump: str = "debug_runs/sim_run_dump.json", label: str = "latest",
                  domains: list[str] | None = None, timeout_s: int = 600) -> dict[str, Any]:
    """Render every chart the dump supports. Returns per-domain status and chart paths (repo-relative)."""
    repo = paths.repo_root()
    script = repo / "tools" / "sim_review" / "charts_all.py"
    try:
        dump_p = paths.allowed_path(dump, label="dump")
        label = paths.safe_name(label, label="label") if label else ""
    except ValueError as exc:
        return {"ok": False, "error": str(exc)}
    if not dump_p.is_file():
        return {"ok": False, "error": f"dump not found: {dump_p}"}
    unknown = [d for d in (domains or []) if d not in DOMAINS]
    if unknown:
        return {"ok": False, "error": f"unknown domains {unknown}; known: {list(DOMAINS)}"}
    cmd = [_python(), str(script), "--dump", str(dump_p), f"--label={label}"]
    if domains:
        cmd += ["--only", ",".join(domains)]
    r = subprocess.run(cmd, capture_output=True, text=True, cwd=repo, timeout=timeout_s)
    results = []
    for line in r.stdout.splitlines():
        line = line.strip()
        if line.startswith("{"):
            try:
                results.append(json.loads(line))
            except json.JSONDecodeError:
                pass
    out: dict[str, Any] = {"ok": r.returncode == 0, "label": label, "dump": str(dump_p), "domains": results}
    if r.returncode != 0:
        out["error"] = (r.stderr or "").strip().splitlines()[-5:]
    return out


def list_charts(domain: str | None = None) -> dict[str, Any]:
    """Charts kept in `charts/` (optionally one domain), newest first."""
    root = paths.repo_root() / "charts"
    try:
        base = root / paths.safe_name(domain, label="domain") if domain else root
    except ValueError as exc:
        return {"ok": False, "error": str(exc)}
    if not base.exists():
        return {"ok": True, "charts": []}
    files = [p for p in base.rglob("*") if p.suffix.lower() in (".png", ".gif", ".md") and p.is_file()]
    files.sort(key=lambda p: p.stat().st_mtime, reverse=True)
    return {"ok": True, "charts": [str(p.relative_to(root.parent)).replace("\\", "/") for p in files[:200]]}
