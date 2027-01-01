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


def _slot_case():
    tiles = [(0, 0), (1, 0), (0, 1)]
    slots = [dict(slot=name, origin=list(origin), catalog_id=BASE, revision=1,
                  quarter_turns=1, mirror_x=False, occupied_tiles=tiles)
             for name, origin in (("built", (10, 20)), ("served", (20, 20)))]
    expected = dict(columns=4, floors_max=2, catalog_id=BASE, placements=slots,
                    placement=dict(slots[0]))
    data = _dump(package=dict(cells="read"))
    data["studio_placements"] = [
        _placement(BASE, 1, slot["origin"], tiles, 1, False, i)
        for i, slot in enumerate(slots, 1)
    ]
    data["studio_plot_placements"] = [
        dict(**{k: row[k] for k in ("slot", "origin", "catalog_id", "revision", "quarter_turns", "mirror_x")},
             package_id=BASE, outcome="committed", site_id=i)
        for i, row in enumerate(slots, 1)
    ]
    return data, expected


def _slot_rows(data, expected, tmp_path):
    findings, _ = gt.dump_findings(data, expected, tmp_path)
    return [f for f in findings if f["name"] == "Studio placement"], findings


def test_slots_require_distinct_matching_sites(tmp_path):
    data, expected = _slot_case()
    rows, findings = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.READS, gt.READS]
    assert next(f for f in findings if f["name"] == "Bay detail")["status"] == gt.READS
    data["studio_plot_placements"][0]["site_id"] = 2
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert all(r["status"] == gt.ERROR for r in rows[:2])
    assert all("same site number" in r["detail"] for r in rows[:2])


def test_valid_sibling_does_not_hide_stale_revision_or_mask(tmp_path):
    data, expected = _slot_case()
    data["studio_placements"][1]["revision"] = 7
    data["studio_placements"][1]["occupied_tiles"].pop()
    rows, findings = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.READS, gt.ERROR]
    assert "design revision 7, requested design revision 1" in rows[1]["detail"]
    assert "map tile (20, 21) should be covered but is empty (1 tile(s) differ)" in rows[1]["detail"]
    assert next(f for f in findings if f["name"] == "Bay detail")["status"] == gt.NOT_IN_DUMP


@pytest.mark.parametrize("key", ["studio_plot_placements", "studio_placements"])
def test_malformed_extra_row_cannot_report_complete_parity(tmp_path, key):
    data, expected = _slot_case()
    data[key].append(None)
    rows, findings = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.READS, gt.READS, gt.ERROR]
    assert "Unreadable" in rows[-1]["detail"]
    assert next(f for f in findings if f["name"] == "Bay detail")["status"] == gt.NOT_IN_DUMP


def test_swapped_slot_ids_fail_even_with_identical_geometry(tmp_path):
    data, expected = _slot_case()
    data["studio_plot_placements"][0]["site_id"] = 2
    data["studio_plot_placements"][1]["site_id"] = 1
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.ERROR, gt.ERROR]
    assert all("starting tile" in r["detail"] for r in rows)


def test_duplicate_and_swapped_slot_names_fail(tmp_path):
    data, expected = _slot_case()
    data["studio_plot_placements"].append(dict(data["studio_plot_placements"][1]))
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert rows[1]["status"] == gt.ERROR and "2 build results" in rows[1]["detail"]
    data, expected = _slot_case()
    first, second = data["studio_plot_placements"]
    first["slot"], second["slot"] = second["slot"], first["slot"]
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.ERROR, gt.ERROR]


def test_pose_mismatch_is_reported_in_player_words(tmp_path):
    data, expected = _slot_case()
    data["studio_placements"][1].update(quarter_turns=3, mirror_x=True)
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert "turned 270 degrees, requested turned 90 degrees" in rows[1]["detail"]
    assert "mirrored, requested not mirrored" in rows[1]["detail"]


def test_legacy_single_copy_request_ignores_slot_evidence(tmp_path):
    data, expected = _slot_case()
    del expected["placements"], data["studio_plot_placements"]
    data["studio_placements"].pop()
    rows, findings = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.READS]
    assert next(f for f in findings if f["name"] == "Bay detail")["status"] == gt.READS


def test_missing_outcome_site_and_rejected_commit_are_distinct(tmp_path):
    data, expected = _slot_case()
    data["studio_plot_placements"].pop()
    rows, findings = _slot_rows(data, expected, tmp_path)
    assert rows[1]["status"] == gt.NOT_IN_DUMP
    assert "no build result" in rows[1]["detail"]
    assert "Copies with no result: 1" in next(f for f in findings if f["name"] == "Studio placement counts")["detail"]
    data["studio_plot_placements"].append(dict(slot="served", outcome="rejected", reason="blocked"))
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert rows[1]["status"] == gt.ERROR and "was rejected: blocked" in rows[1]["detail"]
    data["studio_plot_placements"][1] = dict(slot="served", outcome="committed", site_id=99)
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert rows[1]["status"] == gt.NOT_IN_DUMP and "measured 0 times" in rows[1]["detail"]


def test_current_outcomes_are_read_like_the_older_ones(tmp_path):
    source = (gt.repo_root()/"src/scenario/studio_plot.rs").read_text(encoding="utf-8")
    assert all(f'"{word}"' in source for word in ("waiting", "placed", "refused", "not_seen"))
    data, expected = _slot_case()
    for row in data["studio_plot_placements"]:
        row["outcome"] = "placed"
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.READS, gt.READS]
    served = data["studio_plot_placements"][1]
    served.update(outcome="waiting", site_id=None)
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert rows[1]["status"] == gt.NOT_IN_DUMP and "not known yet" in rows[1]["detail"]
    served.update(outcome="refused", reason="Not built: pick free ground")
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert rows[1]["status"] == gt.ERROR and "was refused: Not built" in rows[1]["detail"]
    served.update(outcome="not_seen", reason=None)
    data["studio_placements"][1] = _placement(BASE, 1, (30, 20), [(0, 0)], 1, False, 9)
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert "placed elsewhere: site 9" in rows[1]["detail"]


@pytest.mark.parametrize("invalid_id", [0, -1, True, "2", [2], 2**64])
def test_unassigned_or_invalid_site_id_never_matches(tmp_path, invalid_id):
    data, expected = _slot_case()
    data["studio_plot_placements"][1]["site_id"] = invalid_id
    data["studio_placements"][1]["site_id"] = invalid_id
    rows, findings = _slot_rows(data, expected, tmp_path)
    assert rows[1]["status"] == gt.ERROR
    assert "unusable site number" in rows[1]["detail"]
    assert next(f for f in findings if f["name"] == "Bay detail")["status"] == gt.NOT_IN_DUMP


def test_partial_outcome_does_not_hide_known_stale_revision(tmp_path):
    data, expected = _slot_case()
    data["studio_plot_placements"][1]["mirror_x"] = None
    data["studio_placements"][1]["revision"] = 7
    data["studio_placements"][1].pop("occupied_tiles")
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert rows[0]["status"] == gt.READS
    assert rows[1]["status"] == gt.ERROR
    assert "design revision 7, requested design revision 1" in rows[1]["detail"]
    assert "build result lacks mirroring" in rows[1]["detail"]
    assert "measured site lacks covered tiles" in rows[1]["detail"]


def test_missing_geometry_and_duplicate_measured_site_are_distinct(tmp_path):
    data, expected = _slot_case()
    data["studio_plot_placements"][1]["mirror_x"] = None
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert rows[1]["status"] == gt.NOT_IN_DUMP
    data["studio_placements"].append(dict(data["studio_placements"][1]))
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert rows[1]["status"] == gt.ERROR and "measured 2 times" in rows[1]["detail"]


def test_plot_slot_layout_uses_rotated_footprint_and_clearance():
    slots = gt.expected_plot_slots((4, 3), 1, clearance=2)
    assert [name for name, _ in slots] == ["built", "served", "under construction", "idle", "brownout"]
    assert [origin for _, origin in slots] == gt.plot_slots((3, 4), clearance=2)[1:]
    # A large design gets a larger pad, up to the game's limit.
    assert gt.pad_side((63, 63)) == 224
    assert len(gt.expected_plot_slots((63, 63), 0)) == 5
    assert gt.expected_plot_slots((100, 100), 0) == []


def test_profile_uses_base_package_but_checks_variant_identity(tmp_path):
    data, expected = _slot_case()
    profile = f"{BASE}-p7"
    expected["catalog_id"] = profile
    for slot in expected["placements"]:
        slot["catalog_id"] = profile
    for row in data["studio_placements"] + data["studio_plot_placements"]:
        row["catalog_id"] = profile
    rows, findings = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.READS, gt.READS]
    assert next(f for f in findings if f["name"] == "Bay detail")["status"] == gt.READS


def _pin(rows, catalog_id, revision):
    for row in rows:
        row.update(catalog_id=catalog_id, revision=revision)


def _publish(monkeypatch, tmp_path, *rows):
    """A variant package for ``BASE`` under a temporary repo root, with these revision rows."""
    monkeypatch.setattr(gt.studio_promote, "repo_root", lambda: tmp_path)
    package = gt.studio_promote.package_path(BASE)
    package.mkdir(parents=True)
    (package / "library.json").write_text("{}", encoding="utf-8")
    (package / "revisions.json").write_text(json.dumps({"revisions": list(rows)}), encoding="utf-8")


@pytest.mark.parametrize("pin, current", [(None, 7), (6, 6)])
def test_revision_comes_from_the_pin_or_the_design_never_the_requests(tmp_path, monkeypatch, pin, current):
    _publish(monkeypatch, tmp_path, dict(revision=6, profile="p6"), dict(revision=7, profile="p7"),
             dict(revision=8, profile="p8", status="withdrawn"))
    data, expected = _slot_case()
    for row in expected["placements"]:
        if pin is None:
            del row["revision"]
        else:
            row["revision"] = pin
    built = data["studio_plot_placements"] + data["studio_placements"]
    _pin(built, f"{BASE}-p{current}", current)
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.READS, gt.READS]
    _pin(built, f"{BASE}-p5", 5)  # every copy agrees on a wrong revision
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.ERROR, gt.ERROR]
    assert all(f"requested design revision {current}" in r["detail"] for r in rows)


def test_unpinned_design_without_a_package_is_built_at_revision_one(tmp_path, monkeypatch):
    monkeypatch.setattr(gt.studio_promote, "repo_root", lambda: tmp_path)
    data, expected = _slot_case()
    for row in expected["placements"]:
        del row["revision"]
    _pin(data["studio_plot_placements"] + data["studio_placements"], BASE, 7)
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert all("requested design revision 1" in r["detail"] for r in rows)


def _unseen(data):
    """The served copy as older captures record it when no site was seen for the request."""
    data["studio_plot_placements"][1].update(outcome="rejected", site_id=None, reason=gt._NO_SITE_REASON)


def test_a_copy_without_a_site_is_only_called_what_the_data_shows(tmp_path):
    data, expected = _slot_case()
    _unseen(data)
    data["studio_placements"].pop()
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert rows[1]["status"] == gt.ERROR and "missing, cause unknown" in rows[1]["detail"]
    assert "rejected" not in rows[1]["detail"]
    data["studio_placements"].append(_placement(BASE, 1, (30, 20), [(0, 0)], 1, False, 9))
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert "placed elsewhere: site 9 stands at starting tile (30, 20)" in rows[1]["detail"]
    data["studio_plot_placements"].pop()
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert "never asked for" in rows[1]["detail"]
    del data["studio_plot_placements"]
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert all("missing, cause unknown" in r["detail"] for r in rows[:2])


def test_disagreeing_or_foreign_requests_are_not_adopted(tmp_path):
    data, expected = _slot_case()
    _pin([data["studio_plot_placements"][1], data["studio_placements"][1]], f"{BASE}-p7", 7)
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows] == [gt.READS, gt.ERROR]
    data, expected = _slot_case()
    _pin(data["studio_plot_placements"] + data["studio_placements"], "another_design-p2", 2)
    rows, _ = _slot_rows(data, expected, tmp_path)
    assert [r["status"] for r in rows[:2]] == [gt.ERROR, gt.ERROR]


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
        "grid": {},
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
