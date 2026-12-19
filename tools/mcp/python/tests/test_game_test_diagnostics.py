import json

import pytest

from rust_engine_mcp import game_test as gt

BASE = "industrial_fuel_refinery"
VARIANT = "industrial_fuel_refinery.par0"
AUTHORED_MASK = dict(w=4, d=3, cells=[1, 1, 0, 0, 1, 0, 1, 0, 1, 1, 1, 1])


@pytest.fixture
def parity_reference():
    return json.loads((gt.repo_root()/"tools/mcp/python/tests/fixtures/par0_refinery_v1.json").read_text(encoding="utf-8"))


def _authored_tiles(parity_reference, turn=0):
    """Occupied tile coordinates of the authored variant at ``turn`` (sorted)."""
    row = next(t for t in parity_reference["turns"] if t["turns"] == turn)
    return sorted(map(tuple, row["tiles"]))


def _placement(catalog_id, revision, origin, tiles, quarter_turns, mirror_x, site_id=1):
    return dict(site_id=site_id, catalog_id=catalog_id, package_id=BASE, revision=revision,
                origin=list(origin),
                occupied_tiles=[[x + origin[0], z + origin[1]] for x, z in tiles],
                quarter_turns=quarter_turns, mirror_x=mirror_x)


def _dump(catalog_id=BASE, *, package=None, placement=None):
    data = dict(presentation=dict(massing_columns=dict(max=4), massing_floors_max=dict(max=2),
                                  massing_studio_override=dict(max=1)))
    if package is not None:
        data["studio_package"] = {catalog_id: package}
    if placement is not None:
        data["studio_placements"] = [placement]
    return data


def test_par0_reference_mask_and_variant_identity(parity_reference):
    library = parity_reference["library"]
    assert library["variant_id"] == VARIANT
    assert library["base_catalog_id"] == BASE
    assert library["footprint"] == AUTHORED_MASK
    assert sum(library["footprint"]["cells"]) == parity_reference["occupied_tiles"] == 8
    assert len(parity_reference["equipment"]) == 3
    assert sum(row["piece_id"] == "bullet_tank" for row in parity_reference["equipment"]) == 2
    # Orientation: the four quarter turns keep the 8 occupied tiles and swap dims on odd turns.
    assert [t["dims"] for t in parity_reference["turns"]] == [[4, 3], [3, 4], [4, 3], [3, 4]]
    assert all(len(t["tiles"]) == parity_reference["occupied_tiles"] for t in parity_reference["turns"])
    assert _authored_tiles(parity_reference, 0) == [
        (0, 0), (0, 1), (0, 2), (1, 0), (1, 2), (2, 1), (2, 2), (3, 2)]


def test_placement_compares_mask_extent_and_orientation(tmp_path, parity_reference):
    """Positive control: a 3x3 solid copy diverges from the authored 4x3 mask (ART-PLACE repro)."""
    authored = _authored_tiles(parity_reference, 0)
    expected = dict(columns=4, floors_max=2, catalog_id=BASE,
                    placement=dict(quarter_turns=0, occupied_tiles=authored))
    solid_3x3 = [(x, y) for y in range(3) for x in range(3)]
    data = _dump(placement=_placement(f"{BASE}-p1", 1, (21, 32), solid_3x3, 0, False))
    findings, _ = gt.dump_findings(data, expected, tmp_path)
    row = next(f for f in findings if f["name"] == "Studio placement")
    assert row["status"] == gt.ERROR and "9 occupied tiles" in row["detail"]
    # The same mask and orientation reports Reads (mask/extent and pose are compared).
    data = _dump(placement=_placement(f"{BASE}-p1", 1, (21, 32), authored, 0, False))
    findings, _ = gt.dump_findings(data, expected, tmp_path)
    assert next(f for f in findings if f["name"] == "Studio placement")["status"] == gt.READS


def test_placement_reports_the_exact_variant_and_revision(tmp_path, parity_reference):
    """A matching mask/orientation still fails when the committed revision and resolved variant id
    differ from the authored base variant."""
    authored = _authored_tiles(parity_reference, 0)
    expected = dict(columns=4, floors_max=2, catalog_id=BASE,
                    placement=dict(quarter_turns=0, occupied_tiles=authored,
                                   catalog_id=BASE, revision=1))
    data = _dump(placement=_placement(f"{BASE}-p7", 7, (21, 32), authored, 0, False))
    findings, _ = gt.dump_findings(data, expected, tmp_path)
    row = next(f for f in findings if f["name"] == "Studio placement")
    assert row["status"] == gt.ERROR
    assert f"variant {BASE}, reported {BASE}-p7" in row["detail"]
    assert "revision 1, reported 7" in row["detail"]


def test_absent_placement_cannot_report_bay_parity(tmp_path, parity_reference):
    """The loader-read package report must not mark "Bay detail" Reads when the dump carries no
    committed site measurement: absent measurements cannot imply parity."""
    package = dict(cells="read", door_hint="read", usage_tags="ignored", equipment=dict(read=2, skipped=0))
    data = _dump(package=package)
    findings, extra = gt.dump_findings(data, dict(columns=4, floors_max=2, catalog_id=BASE), tmp_path)
    assert extra["placements"] == []  # no committed site measured
    bay = next(f for f in findings if f["name"] == "Bay detail")
    assert bay["status"] == gt.NOT_IN_DUMP
    assert "no committed placement" in bay["detail"]


def test_environment_preserves_log_filters_and_enables_plot(tmp_path):
    env = gt.environment(tmp_path, {"RUST_LOG": "bevy=warn,foo=debug"})
    assert env["RUST_LOG"] == "bevy=warn,foo=debug,studio_plot=info"
    assert gt.environment(tmp_path, env)["RUST_LOG"] == env["RUST_LOG"]


def test_plot_diagnostics_reads_power_and_strike_lines():
    text = (
        "2026-12-17T00:00:00Z INFO studio_plot: slot served: PowerLightState=On\n"
        "2026-12-17T00:00:00Z INFO studio_plot: slot brownout: PowerLightState=Short\n"
        "2026-12-17T00:00:00Z INFO studio_plot: strike warhead=medium slot 5 (brownout) "
        "origin=(1, 2) centre=(3.0, 4.0) m radius=40 m\n"
    )
    assert gt.plot_diagnostics(text) == {
        "power": {"served": "On", "brownout": "Short"},
        "strike": {"warhead": "medium", "slot": 5, "label": "brownout", "radius_m": 40.0},
    }


def test_requested_strike_without_log_is_not_success(tmp_path, monkeypatch):
    folder = tmp_path / "run"
    folder.mkdir()
    (folder / "studio_plot.json").write_text(json.dumps({"strike": {"warhead": "medium"}}))
    monkeypatch.setattr(gt, "repo_root", lambda: tmp_path)
    result = gt.read_run(folder, {"started": 9999999999, "columns": 0, "floors_max": 0}, "")
    strike = next(f for f in result["findings"] if f["name"] == "Strike")
    assert strike["status"] == gt.NOT_IN_DUMP
    assert "unknown" in strike["detail"]
