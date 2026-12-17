"""Studio art requests — Library queue for agents, debuggers and humans.

The running game does not write these files. Handoff is allowed at any status.
"""

from __future__ import annotations

import json
import time
import uuid
from pathlib import Path
from typing import Any

import jsonschema

from .paths import repo_root
from .schemas import _load_schema

STATUSES = ("queued", "claimed", "in_studio", "exported", "closed", "cancelled")
KINDS = ("new_lamp", "new_building", "update_design", "texture", "vehicle", "other")
ROLES = ("agent", "debugger", "playcheck", "studio_game_test", "human")


def requests_root() -> Path:
    path = repo_root() / "assets" / "staging" / "artist_studio" / "art_requests"
    path.mkdir(parents=True, exist_ok=True)
    return path


def _path(request_id: str) -> Path:
    name = str(request_id or "").strip()
    if not name or name in {".", ".."} or "/" in name or "\\" in name or ":" in name:
        raise ValueError(f"request_id must be a single folder name: {request_id!r}")
    return requests_root() / f"{name}.json"


def validate_art_request(data: dict[str, Any]) -> None:
    jsonschema.validate(instance=data, schema=_load_schema("art_request_v1.schema.json"))


def write_request(data: dict[str, Any]) -> Path:
    payload = dict(data)
    payload["updated_at"] = time.time()
    payload.setdefault("created_at", payload["updated_at"])
    validate_art_request(payload)
    path = _path(str(payload["request_id"]))
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(payload, indent=2), encoding="utf-8")
    tmp.replace(path)
    return path


def read_request(request_id: str) -> dict[str, Any] | None:
    path = _path(request_id)
    if not path.is_file():
        return None
    data = json.loads(path.read_text(encoding="utf-8"))
    validate_art_request(data)
    return data


def list_requests(*, limit: int = 50, include_closed: bool = False) -> list[dict[str, Any]]:
    rows: list[tuple[float, dict[str, Any]]] = []
    for path in requests_root().glob("*.json"):
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            validate_art_request(data)
        except (OSError, json.JSONDecodeError, jsonschema.ValidationError, ValueError):
            continue
        if not include_closed and data.get("status") in {"closed", "cancelled"}:
            continue
        rows.append((float(data.get("updated_at") or 0), data))
    rows.sort(key=lambda t: t[0], reverse=True)
    return [d for _, d in rows[: max(1, limit)]]


def submit(
    *,
    title: str,
    kind: str,
    why: str,
    role: str,
    name: str = "",
    evidence: str = "",
    catalog_id: str = "",
    project_path: str = "",
    style_id: str = "",
    request_id: str | None = None,
) -> dict[str, Any]:
    if kind not in KINDS:
        raise ValueError(f"kind must be one of {KINDS}")
    if role not in ROLES:
        raise ValueError(f"role must be one of {ROLES}")
    rid = (request_id or f"art_{uuid.uuid4().hex[:12]}").strip()
    payload: dict[str, Any] = {
        "schema_version": 1,
        "request_id": rid,
        "title": title.strip(),
        "kind": kind,
        "why": why.strip(),
        "source": {"role": role},
        "status": "queued",
    }
    if name:
        payload["source"]["name"] = name
    if evidence:
        payload["source"]["evidence"] = evidence
    link = {k: v for k, v in (("catalog_id", catalog_id), ("project_path", project_path), ("style_id", style_id)) if v}
    if link:
        payload["link"] = link
    write_request(payload)
    return read_request(rid) or payload


def _require(request_id: str) -> dict[str, Any]:
    data = read_request(request_id)
    if data is None:
        raise FileNotFoundError(f"art request not found: {request_id}")
    return data


def claim(request_id: str, claimed_by: str, *, status: str = "claimed") -> dict[str, Any]:
    if status not in STATUSES:
        raise ValueError(f"status must be one of {STATUSES}")
    data = _require(request_id)
    data["claimed_by"] = claimed_by.strip()
    data["status"] = status
    write_request(data)
    return _require(request_id)


def handoff(
    request_id: str,
    *,
    note: str,
    claimed_by: str = "",
    resume: str = "",
    status: str | None = None,
) -> dict[str, Any]:
    """Leave a handoff at any status. Status changes only when the caller sets one."""
    data = _require(request_id)
    data["handoff_note"] = note.strip()
    if claimed_by:
        data["claimed_by"] = claimed_by.strip()
    if resume:
        data["resume"] = resume.strip()
    if status:
        if status not in STATUSES:
            raise ValueError(f"status must be one of {STATUSES}")
        data["status"] = status
    write_request(data)
    return _require(request_id)


def set_status(request_id: str, status: str) -> dict[str, Any]:
    if status not in STATUSES:
        raise ValueError(f"status must be one of {STATUSES}")
    data = _require(request_id)
    data["status"] = status
    write_request(data)
    return _require(request_id)
