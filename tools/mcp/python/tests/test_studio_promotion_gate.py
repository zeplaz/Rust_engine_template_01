"""Exercise the Review command without installing assets in the checkout."""
from types import SimpleNamespace

import pytest

from art_pipeline_suite import operations_panel as panel
from rust_engine_mcp import studio_promote


@pytest.mark.parametrize("case", ["blocked", "stale", "destination", "cancel", "install"])
def test_promotion_rechecks_draft_and_destination(monkeypatch, case):
    draft = SimpleNamespace(catalog_id="source")
    messages, installed, prompts = [], [], []
    lab = SimpleNamespace(
        flush=lambda: True, draft=draft, status=SimpleNamespace(set=messages.append),
        exports={"Building": ("folder", object() if case == "stale" else draft, 256)},
    )

    def review(study, base_catalog_id=None):
        assert study is draft
        allowed = case != "blocked" and not (case == "destination" and base_catalog_id == "target")
        return {"enabled": allowed, "reason": "limit"}

    def install(folder, row, *, variant, display_name):
        assert variant == "target"
        assert display_name
        installed.append((folder, row))
        return {"package": "result"}

    monkeypatch.setattr(panel.sm, "export_review", review)
    monkeypatch.setattr(panel.simpledialog, "askstring", lambda *a, **kw: " target ")
    monkeypatch.setattr(panel.messagebox, "askyesno",
                        lambda *a, **kw: prompts.append(True) or case != "cancel")
    monkeypatch.setattr(studio_promote, "install_report", install)
    panel.promote_export(lab)
    assert bool(prompts) == (case in {"cancel", "install"})
    assert installed == ([("folder", "target")] if case == "install" else [])
