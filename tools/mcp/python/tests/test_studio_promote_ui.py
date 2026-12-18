from types import SimpleNamespace

from art_pipeline_suite.operations_panel import promote_export
from rust_engine_mcp.design_study import Study


def test_promotion_requires_current_export(monkeypatch):
    from rust_engine_mcp import study_materials
    from art_pipeline_suite import operations_panel

    messages = []
    lab = SimpleNamespace(flush=lambda: True, draft=Study(), exports={},
                          status=SimpleNamespace(set=messages.append))
    monkeypatch.setattr(study_materials, "export_review", lambda _: {"enabled": True})
    monkeypatch.setattr(operations_panel.simpledialog, "askstring",
                        lambda *a, **k: (_ for _ in ()).throw(AssertionError("unexpected prompt")))
    promote_export(lab)
    assert messages == ["Export the current building draft before promotion."]


def test_promotion_rechecks_gate(monkeypatch):
    from rust_engine_mcp import study_materials

    messages = []
    lab = SimpleNamespace(flush=lambda: True, draft=Study(), exports={},
                          status=SimpleNamespace(set=messages.append))
    monkeypatch.setattr(study_materials, "export_review",
                        lambda _: {"enabled": False, "reason": "Local walls"})
    promote_export(lab)
    assert messages == ["Local walls"]
