"""Read the optional starter plans retained for pre-Studio building IDs."""
import json


def starter_plan(root, role_id, row):
    if not row.get("role_only"):
        return row
    path = root / "assets/configs/buildings/_legacy_plans.json"
    if not path.is_file():
        return {}
    return json.loads(path.read_text(encoding="utf-8")).get(role_id, {})
