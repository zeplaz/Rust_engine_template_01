"""Shared APS pytest fixtures — one headless app per session (no multi-window spam)."""

from __future__ import annotations

import os
import shutil
import sys
import tempfile
from pathlib import Path

import pytest

_APS_MCP = Path(__file__).resolve().parents[2]
_APS_PY = _APS_MCP / "python"
for _p in (_APS_MCP, _APS_PY):
    if str(_p) not in sys.path:
        sys.path.insert(0, str(_p))


def _install_write_guard(config: pytest.Config) -> None:
    """Roll back every repo file this session (and its child Pythons) writes — see test_write_guard."""
    from rust_engine_mcp import paths, test_write_guard as guard

    if os.environ.get(guard.ENV_KEEP, "").strip() == "1":
        return
    inherited = os.environ.get(guard.ENV_LEDGER, "").strip()
    if inherited:
        guard.install(inherited, paths.repo_root())  # nested session: the owner restores
        return
    ledger = tempfile.mkdtemp(prefix="mcp_test_write_guard_")
    os.environ[guard.ENV_LEDGER] = ledger
    guard.install(ledger, paths.repo_root())
    config._mcp_write_guard_ledger = ledger  # type: ignore[attr-defined]


def pytest_unconfigure(config: pytest.Config) -> None:
    ledger = getattr(config, "_mcp_write_guard_ledger", None)
    if not ledger:
        return
    from rust_engine_mcp import test_write_guard as guard

    restored = guard.restore(ledger)
    guard.deactivate()
    os.environ.pop(guard.ENV_LEDGER, None)
    shutil.rmtree(ledger, ignore_errors=True)
    if restored:
        print(f"\n[mcp write guard] rolled back {len(restored)} repo file(s) written by tests "
              f"(keep them: {guard.ENV_KEEP}=1)")


def pytest_configure(config: pytest.Config) -> None:
    _install_write_guard(config)
    os.environ.setdefault("APS_TEST_HEADLESS", "1")
    os.environ.setdefault("RUST_ENGINE_BEVY_PREVIEW", "0")
    config.addinivalue_line(
        "markers",
        "aps_gui: Tkinter smoke (headless root; use pytest -k 'aps and not aps_gui' for fast gate)",
    )


@pytest.fixture(scope="session")
def _aps_headless_env() -> None:
    os.environ["APS_TEST_HEADLESS"] = "1"
    os.environ.setdefault("RUST_ENGINE_BEVY_PREVIEW", "0")


@pytest.fixture(scope="session")
def _aps_app_session(_aps_headless_env: None):
    """Single headless ArtPipelineSuiteApp for all GUI tests (one Tk root)."""
    pytest.importorskip("PIL")
    pytest.importorskip("tkinter")
    from art_pipeline_suite.app import ArtPipelineSuiteApp
    from art_pipeline_suite.aps_headless import apply_headless_root

    try:
        app = ArtPipelineSuiteApp(create_first=False)
    except Exception as exc:  # noqa: BLE001
        pytest.skip(f"no APS Tk display: {exc}")
    apply_headless_root(app)
    app._apply_lane("buildings", log=False)
    app.update_idletasks()
    try:
        yield app
    finally:
        try:
            app.destroy()
        except Exception:  # noqa: BLE001
            pass


@pytest.fixture
def aps_app(_aps_app_session):
    """Reset lane/geometry between tests."""
    from art_pipeline_suite.aps_theme import DEFAULT_WINDOW_SIZE

    w, h = DEFAULT_WINDOW_SIZE
    _aps_app_session.geometry(f"{w}x{h}")
    _aps_app_session._apply_lane("buildings", log=False)
    _aps_app_session.update_idletasks()
    return _aps_app_session


@pytest.fixture
def private_assemblies(tmp_path, monkeypatch):
    """Generated assembly snapshots go to a private folder, not to assets/staging."""
    from rust_engine_mcp import assembly

    monkeypatch.setattr(assembly, "SNAPSHOT_STAGING", str(tmp_path / "assemblies"))


@pytest.fixture
def tk_root(aps_app):
    """Alias — all GUI tests share the one session app (avoids second Tk / pyimage bugs)."""
    return aps_app


@pytest.fixture
def gui_panel_host(aps_app):
    """Off-screen frame for mounting a panel without disturbing app chrome."""
    from tkinter import ttk

    host = ttk.Frame(aps_app)
    host.place(x=-8000, y=-8000, width=640, height=480)
    aps_app.update_idletasks()
    try:
        yield host
    finally:
        host.place_forget()
        host.destroy()


def assembly_service_for(state):
    """AssemblyService wired like the app does, for panel-level tests."""
    from art_pipeline_suite.aps_event_bus import EventBus
    from art_pipeline_suite.aps_services.assembly_service import AssemblyService
    from art_pipeline_suite.aps_state_writer import SuiteStateWriter

    return AssemblyService(state, SuiteStateWriter(EventBus(scheduler=lambda fn: fn())))
