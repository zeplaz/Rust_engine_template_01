"""Studio · Test in game: coverage, massing hand-off and reading a game run."""
import json
import re
import time

import pytest
from PIL import Image

from rust_engine_mcp import game_test as gt
from rust_engine_mcp.design_study import Study
from rust_engine_mcp.paths import repo_root
from rust_engine_mcp import studio_promote
from rust_engine_mcp.study_preview import default_light


def test_unmeasured_variant_cannot_report_bay_parity(tmp_path):
    """The loader-read package report (cells/door_hint/equipment) must not mark "Bay detail" Reads
    when the dump has no committed site id, pose, mask or revision."""
    expected = dict(columns=4, floors_max=2, catalog_id="industrial_fuel_refinery")
    data = dict(presentation=dict(massing_columns=dict(max=4), massing_floors_max=dict(max=2),
                                  massing_studio_override=dict(max=1)),
                studio_package={"industrial_fuel_refinery": dict(cells="read", door_hint="read",
                                                                 equipment=dict(read=2, skipped=0))})
    findings, extra = gt.dump_findings(data, expected, tmp_path)
    assert extra["placements"] == []
    bay = next(f for f in findings if f["name"] == "Bay detail")
    assert bay["status"] == gt.NOT_IN_DUMP and "no committed placement" in bay["detail"]


def test_a_studio_plot_stocks_the_feed_a_plant_burns():
    assert gt.plot_stock("industrial_fuel_refinery") == {"Oil": gt.PLOT_STOCK_AMOUNT}
    assert gt.plot_stock("new_building") == {}
    assert "Labour" not in gt.plot_stock("utilities_coal_plant")
    assert gt.plot_stock("utilities_coal_plant")["Coal"] == gt.PLOT_STOCK_AMOUNT


def test_engine_constants_match_the_rust():
    massing = (repo_root()/"src/construction/voxel_massing.rs").read_text(encoding="utf-8")
    assert re.search(rf"MASSING_FLOORS_MAX: u8 = {gt.MASSING_FLOORS_MAX};", massing)
    assert f'STUDIO_MASSING_ENV: &str = "{gt.MASSING_ENV}"' in massing
    harness = (repo_root()/"src/construction/build_readability_harness.rs").read_text(encoding="utf-8")
    # buildread must keep a design loaded at startup instead of replacing it with its fixture.
    assert "if !studio.is_active()" in harness
    plot = (repo_root()/"src/scenario/studio_plot.rs").read_text(encoding="utf-8")
    assert f"pub const PLOT_SIDE: u32 = {gt.PLOT_SIDE};" in plot
    assert f"pub const PLOT_SIDE_MAX: u32 = {gt.PLOT_SIDE_MAX};" in plot
    # The pad grows for large designs by the same rule on both sides (studio_plot::pad_side_for).
    assert [gt.pad_side(t) for t in ((2, 2), (18, 12), (54, 29), (63, 40), (75, 35), (400, 400))] == [64, 64, 128, 160, 160, 256]
    assert all(len(gt.plot_slots(t)) == 6 for t in ((54, 29), (63, 40), (75, 35), (23, 15)))
    assert f'pub const STUDIO_PLOT_ENV: &str = "{gt.PLOT_ENV}";' in plot
    launch = (repo_root()/"src/engine/launch_args.rs").read_text(encoding="utf-8")
    assert f'"{gt.SCENE}" | "studio_plot"' in launch


def test_massing_is_tallest_bay_per_16_m_tile_capped_at_the_engine_limit():
    s = Study(shape="Block", width=6, depth=4, floors=6)
    cols = gt.massing_columns(s)
    assert [c["tile"] for c in cols] == [[0, 0], [1, 0]]
    assert all(c["floors"] == gt.MASSING_FLOORS_MAX for c in cols)
    assert [c["weight"] for c in cols] == [1.0, 0.5]


def test_coverage_flags_gaps_with_authored_extent():
    s = Study(shape="Block", width=8, depth=6, floors=6, catalog_id="new_building",
              lights=(default_light(1, 1, "Beacon"),), features=((1, 1, "Smokestack"),))
    rows = {r["name"]: r for r in gt.coverage(s)}
    assert rows["Height"]["status"] == gt.PARTLY
    assert rows["Game building"]["status"] == gt.READS
    assert rows["Lights"]["status"] == gt.READS
    assert rows["Painted equipment"]["status"] == gt.MISSING
    assert rows["Effects (smoke, steam, fans)"]["status"] == gt.PARTLY
    assert rows["Entrances and doors"]["status"] == gt.PARTLY
    assert rows["Albedo"]["status"] == gt.READS
    assert "Use tags" not in rows  # nothing tagged, nothing to report
    text = gt.report("Test", s, list(rows.values()))
    assert "## Engine gaps this design hits" in text and "SEI-5 effects" in text


def test_read_run_compares_the_dump_with_the_design(tmp_path, monkeypatch):
    monkeypatch.setattr(gt, "repo_root", lambda: tmp_path)
    (tmp_path/"debug_runs/sim_review").mkdir(parents=True)
    (tmp_path/"debug_runs/captures").mkdir(parents=True)
    folder = tmp_path/"run"
    folder.mkdir()
    expected = dict(columns=4, floors_max=3, floors_sum=12, started=time.time()-5)

    def dump(cols, floors, override, package=None):
        pres = {"massing_columns": {"max": cols}, "massing_floors_max": {"max": floors},
                "massing_studio_override": {"max": override}}
        data = {"presentation": pres, "studio_package": {"new_building": package or {}}}
        (tmp_path/"debug_runs/sim_run_dump.json").write_text(json.dumps(data))

    dump(4, 3, 1)
    (tmp_path/"debug_runs/captures/tactical_rtt_live.png").write_bytes(b"png")
    run = gt.read_run(folder, expected, "")
    assert [f["status"] for f in run["findings"]] == [gt.READS, gt.NOT_IN_DUMP]
    assert run["capture"] == folder/"game_capture.png"

    dump(4, 3, 0)
    names = [f["name"] for f in gt.read_run(folder, expected, "")["findings"]]
    assert names == ["Design not loaded", "Clock"]

    dump(3, 3, 1)
    run = gt.read_run(folder, expected, "thread 'main' panicked at src/x.rs:1")
    assert [f["name"] for f in run["findings"]] == ["Engine error", "Height", "Clock"]

    expected["catalog_id"] = "new_building"
    dump(4, 3, 1, {"albedo": "read", "usage_tags": "ignored"})
    findings = {f["name"]: f["status"] for f in gt.read_run(folder, expected, "")["findings"]}
    assert findings == {"Height": gt.READS, "Albedo": gt.READS, "Use tags": gt.MISSING, "Clock": gt.NOT_IN_DUMP}

    dump(4, 3, 1, {"package": "fallback", "reason": "wrong mask dimensions"})
    assert gt.read_run(folder, expected, "")["findings"][-2] == dict(
        name="Studio package", status=gt.ERROR, detail="wrong mask dimensions")


def _tall_package_run(tmp_path, cells_state):
    study = Study(shape="Block", width=8, depth=8, floors=8, catalog_id="new_building")
    folder = tmp_path/"run"
    folder.mkdir(exist_ok=True)
    gt.export_plan(study, folder)
    package = json.loads((folder/"building_bays.json").read_text(encoding="utf-8"))
    placement = gt.expected_plot_placement(package, gt.footprint_tiles(study), 0)
    placement["catalog_id"] = "new_building"
    placement["revision"] = 1
    expected = dict(columns=4, floors_max=gt.MASSING_FLOORS_MAX, catalog_id="new_building",
                    placement=placement)
    origin = (21, 32)
    reported = [[x + origin[0], z + origin[1]] for x, z in placement["occupied_tiles"]]
    data = {"presentation": {"massing_columns": {"max": 4}, "massing_floors_max": {"max": gt.MASSING_FLOORS_MAX},
                             "massing_studio_override": {"max": 1}},
            "studio_package": {"new_building": {"cells": cells_state, "albedo": "read"}},
            "studio_placements": [dict(site_id=1, catalog_id="new_building", package_id="new_building",
                                       revision=1, origin=list(origin), occupied_tiles=reported,
                                       quarter_turns=0, mirror_x=False)]}
    findings, extra = gt.dump_findings(data, expected, folder)
    return study, dict(findings=findings, capture=None, **extra)


def test_package_bays_report_authored_storeys_not_the_massing_cap(tmp_path):
    study, run = _tall_package_run(tmp_path, "read")
    assert run["package_storeys"] == 8
    height = next(f for f in run["findings"] if f["name"] == "Height")
    assert height["status"] == gt.NOT_IN_DUMP and "package bay mesh" in height["detail"]
    assert "8 storeys" in height["detail"] and "rendered shell height is not independently measured" in height["detail"]
    assert "4 floors" not in height["detail"]
    row = next(r for r in gt.coverage(study, run) if r["name"] == "Height")
    assert row["status"] == gt.NOT_IN_DUMP and "8 storeys" in row["detail"]
    text = gt.report("Tall", study, gt.coverage(study, run), run)
    assert "4 floors" not in text and "caps massing" not in text and "SEI-2" not in text

    # Without the package bays the old massing wording (and the 4-floor cap) stays.
    study, run = _tall_package_run(tmp_path, "ignored")
    assert run["package_storeys"] is None
    height = next(f for f in run["findings"] if f["name"] == "Height")
    assert f"up to {gt.MASSING_FLOORS_MAX} floors" in height["detail"]
    row = next(r for r in gt.coverage(study, run) if r["name"] == "Height")
    assert row["status"] == gt.PARTLY and row["plan"] == "SEI-2 bay massing"


@pytest.mark.parametrize("clock, status, reading, words", [
    (22 * 3600 + 4 * 60, gt.READS, "22:04", "4 min"),            # ran a little after the request
    (22 * 3600 + 30 * 60, gt.READS, "22:30", "30 min"),          # edge of the allowance
    (23 * 3600 + 47 * 60, gt.PARTLY, "23:47", "1 h 47 min later"),
    (21 * 3600 + 50 * 60, gt.PARTLY, "21:50", "10 min earlier"),
    (12 * 3600, gt.PARTLY, "12:00", "10 h 00 min earlier"),
])
def test_clock_compares_the_dump_with_the_requested_hour(tmp_path, clock, status, reading, words):
    (tmp_path/"studio_plot.json").write_text(json.dumps(dict(time_of_day_secs=22 * 3600)))
    data = {"day_clock": {"clock_secs_of_day": clock, "day": 1, "day_length_secs": 1440}}
    findings, extra = gt.dump_findings(data, dict(columns=0, floors_max=0), tmp_path)
    found = findings[-1]
    assert found["name"] == "Clock" and found["status"] == status
    assert reading in found["detail"] and words in found["detail"] and "22:00" in found["detail"]
    assert extra["clock"] == reading and extra["clock_requested"] == "22:00"


def test_clock_missing_from_older_dumps(tmp_path):
    (tmp_path/"studio_plot.json").write_text(json.dumps(dict(time_of_day_secs=61200)))
    findings, extra = gt.dump_findings({}, dict(columns=0, floors_max=0), tmp_path)
    assert findings[-1]["name"] == "Clock" and findings[-1]["status"] == gt.NOT_IN_DUMP
    assert "17:00" in findings[-1]["detail"] and extra["clock"] is None
    text = gt.report("Old", Study(shape="Block", width=4, depth=4),
                     gt.coverage(Study(shape="Block", width=4, depth=4)), dict(findings=findings, capture=None))
    assert "**Clock** · Not in dump" in text


def test_comparison_caption_shows_each_clock():
    from art_pipeline_suite import game_test_panel as panel
    shot = dict(label="Dusk · 100% · 0°", run=dict(clock="18:07"))
    assert panel.shot_caption(shot) == "Dusk · 18:07"
    assert panel.shot_caption(dict(label="Night · 100% · 0°", run={})) == "Night · clock not in dump"


def test_log_problems_merges_repeats_and_ignores_summaries():
    warn = ("\x1b[2m2026-12-17T16:37:17Z\x1b[0m \x1b[33m WARN\x1b[0m system{name=\"x::y\"}: "
            "proc_a::strategic::site::systems: commit_construction_site: land building on water rejected")
    log = "\n".join([warn, warn, "ERROR: 0 total, 0 distinct",
                     "2026-12-17T16:37:18Z ERROR render: proc_a::render::x: shader failed",
                     "thread 'main' panicked at src/a.rs:3:1"])
    errors, warnings = gt.log_problems(log)
    assert errors == ["shader failed", "thread 'main' panicked at src/a.rs:3:1"]
    assert warnings == ["commit_construction_site: land building on water rejected (×2)"]


def test_plot_rows_and_framing_match_the_engine():
    plot = (repo_root()/"src/scenario/studio_plot.rs").read_text(encoding="utf-8")
    assert f"pub const SLOT_GAP_TILES: u32 = {gt.SLOT_GAP_TILES};" in plot
    assert f"const FEED_MARGIN_TILES: u32 = {gt.FEED_MARGIN_TILES};" in plot
    assert gt.plot_slots((2, 2)) == [(26, 28), (31, 28), (36, 28), (26, 33), (31, 33), (36, 33)]
    assert gt.plot_slots((30, 4)) == [(0, 23), (0, 30), (0, 37), (33, 23), (33, 30), (33, 37)]
    # On the small pad these fit once or not at all; the pad now grows to hold both rows.
    assert gt.plot_slots((40, 30), gt.PLOT_SIDE) == [(12, 17)] and gt.plot_slots((70, 4), gt.PLOT_SIDE) == []
    assert len(gt.plot_slots((40, 30))) == 6 and len(gt.plot_slots((70, 4))) == 6
    camera = (repo_root()/"src/render/pixel_world/camera.rs").read_text(encoding="utf-8")
    assert f"PIXEL_WORLD_ZOOM_RANGE: (f32, f32) = ({gt.ZOOM_RANGE[0]}, {gt.ZOOM_RANGE[1]:.1f});" in camera
    focus = gt.capture_focus(Study(shape="Block", width=8, depth=8, floors=3))
    x, z, zoom = (float(v) for v in focus.split(","))
    assert (x, z) == (32.0, 31.5) and 30 <= zoom <= 64


def test_prepare_writes_the_renderer_package_and_night_request(tmp_path, monkeypatch):
    monkeypatch.setattr(gt, "repo_root", lambda: tmp_path)
    monkeypatch.setattr(gt, "catalog_rows", lambda: ("new_building",))
    study = Study(shape="Block", width=8, depth=8, floors=3, catalog_id="new_building", sky="Night")
    folder, expected = gt.prepare(study, "Night Building")
    plot = json.loads((folder/"studio_plot.json").read_text(encoding="utf-8"))
    assert plot == dict(catalog_id="new_building", footprint=[2, 2], time_of_day_secs=22 * 3600)
    assert expected["catalog_id"] == "new_building"
    layout = json.loads((folder/"building_bays.json").read_text(encoding="utf-8"))
    assert layout["schema"] == "artist_bays_v1"
    for mask in layout["emission"]["maps"].values():
        with Image.open(folder/mask) as image:
            assert image.size == (64, 13)
    with Image.open(folder/"albedo.png") as image:
        assert image.size == (256, 256)
    gt.prepare(study, "Night Building", time_of_day_secs=0)
    assert json.loads((folder/"studio_plot.json").read_text(encoding="utf-8"))["time_of_day_secs"] == 0


def test_promotion_checks_catalog_and_installs_runtime_files(tmp_path, monkeypatch):
    monkeypatch.setattr(studio_promote, "repo_root", lambda: tmp_path)
    catalog = tmp_path/"assets/configs/buildings"
    catalog.mkdir(parents=True)
    (catalog/"new_building.json").write_text("{}", encoding="utf-8")
    source = tmp_path/"exports/study_42"
    source.mkdir(parents=True)
    gt.export_plan(Study(shape="Block", width=4, depth=4, floors=1), source)
    Image.new("RGB", (16, 16)).save(source/"albedo.png")
    (source/"plan.png").write_bytes(b"editor preview")
    with pytest.raises(ValueError, match="Unknown building"):
        studio_promote.promote(source, "missing")
    with pytest.raises(ValueError, match="Invalid catalog"):
        studio_promote.promote(source, "../new_building")
    destination = studio_promote.promote(source, "new_building")
    assert destination == tmp_path/"assets/buildings/studio/new_building"
    assert {p.name for p in destination.iterdir()} == {
        "building_bays.json", "frontage.json", "albedo.png", "emission_powered.png", "emission_brownout.png", "emission_off.png",
    }
    with pytest.raises(FileExistsError):
        studio_promote.promote(source, "new_building")


def test_three_lighting_runs_preserve_each_capture(tmp_path, monkeypatch):
    from art_pipeline_suite import game_test_panel as panel
    monkeypatch.setattr(gt, "run_dir", lambda name: tmp_path/name)
    requests = []

    def launch(folder, build):
        requests.append((json.loads((folder/"studio_plot.json").read_text()), build))
        return ""

    monkeypatch.setattr(panel, "_run_game", launch)
    monkeypatch.setattr(gt, "read_run", lambda folder, expected, log: dict(findings=[], capture=None))
    shots = panel.run_lighting_checks(Study(shape="Block", width=8, depth=4), "Shop"*16,
                                      tuple(gt.LIGHT_TIMES), 60, 1, True, close=True)
    assert len({r["folder"] for r in shots}) == 3
    assert all((r["folder"]/"report.md").is_file() for r in shots)
    assert [build for _, build in requests] == [True, False, False]
    assert [r["time_of_day_secs"] for r, _ in requests] == [43200, 61200, 79200]
    assert all(r["light_percent"] == 60 and r["quarter_turns"] == 1 for r, _ in requests)


def test_warhead_ids_read_the_ron_table_and_skip_default_id(tmp_path):
    ids = gt.warhead_ids()
    assert ids and "medium" in ids
    ron = tmp_path/"warheads.ron"
    ron.write_text('// id: "commented"\n(warheads: [(id: "small", mass_kg: 1.0), (\n  id : "big_one",\n)],\n'
                   ' default_id: "small")\n', encoding="utf-8")
    assert gt.warhead_ids(ron) == ("small", "big_one")
    assert gt.warhead_ids(tmp_path/"missing.ron") == ()


def test_prepare_writes_an_optional_strike(tmp_path, monkeypatch):
    monkeypatch.setattr(gt, "repo_root", lambda: tmp_path)
    monkeypatch.setattr(gt, "catalog_rows", lambda: ("new_building",))
    (tmp_path/"assets/configs/combat").mkdir(parents=True)
    (tmp_path/gt.WARHEADS).write_text('(warheads: [(id: "small"), (id: "large")], default_id: "small")',
                                      encoding="utf-8")
    study = Study(shape="Block", width=8, depth=8, floors=2, catalog_id="new_building")
    folder, _ = gt.prepare(study, "Struck")
    assert "strike" not in json.loads((folder/"studio_plot.json").read_text(encoding="utf-8"))
    gt.prepare(study, "Struck", strike="large")
    assert json.loads((folder/"studio_plot.json").read_text(encoding="utf-8"))["strike"] == dict(warhead="large")
    gt.prepare(study, "Struck", strike="small", strike_copy=2)
    assert json.loads((folder/"studio_plot.json").read_text(encoding="utf-8"))["strike"] == dict(warhead="small", copy=2)
    with pytest.raises(ValueError, match="Unknown warhead"):
        gt.prepare(study, "Struck", strike="nuke")
    with pytest.raises(ValueError, match="slot index"):
        gt.prepare(study, "Struck", strike="small", strike_copy=-1)


def test_panel_passes_the_strike_to_every_run(tmp_path, monkeypatch):
    from art_pipeline_suite import game_test_panel as panel
    monkeypatch.setattr(gt, "run_dir", lambda name: tmp_path/name)
    requests = []
    monkeypatch.setattr(panel, "_run_game",
                        lambda folder, build: requests.append(json.loads((folder/"studio_plot.json").read_text())) or "")
    monkeypatch.setattr(gt, "read_run", lambda folder, expected, log: dict(findings=[], capture=None))
    warhead = gt.warhead_ids()[0]
    shots = panel.run_lighting_checks(Study(shape="Block", width=8, depth=4), "Shop", ("Day",), 100, 0, False,
                                      strike=warhead)
    assert requests[0]["strike"] == dict(warhead=warhead) and warhead in shots[0]["label"]
    panel.run_lighting_checks(Study(shape="Block", width=8, depth=4), "Shop", ("Day",), 100, 0, False)
    assert "strike" not in requests[1]


def test_tooltip_explains_the_strike():
    from art_pipeline_suite.aps_tooltips import TOOLTIPS
    assert "warhead" in TOOLTIPS["studio_game_strike"].lower()


@pytest.mark.parametrize("state, status", [("read", gt.READS), ("ignored", gt.MISSING)])
def test_equipment_row_follows_the_dump_prop_hint(tmp_path, state, status):
    study = Study(shape="Block", width=8, depth=8, floors=2, catalog_id="new_building",
                  features=((1, 1, "Tank"),))
    folder = tmp_path/"run"
    folder.mkdir()
    gt.export_plan(study, folder)
    data = {"presentation": {"massing_columns": {"max": 4}, "massing_floors_max": {"max": 2},
                             "massing_studio_override": {"max": 1}},
            "studio_package": {"new_building": {"albedo": "read", "prop_hint": state}}}
    findings, extra = gt.dump_findings(data, dict(columns=4, floors_max=2, catalog_id="new_building"), folder)
    assert next(f for f in findings if f["name"] == "Painted equipment")["status"] == status
    run = dict(findings=findings, capture=None, **extra)
    name = "Painted equipment"
    row = next(r for r in gt.coverage(study, run) if r["name"] == name)
    assert row["status"] == status
    text = gt.report("Props", study, gt.coverage(study, run), run)
    gaps = text.split("## Engine gaps this design hits")[1] if "## Engine gaps" in text else ""
    assert (name in gaps) == (state == "ignored")
    # Without a run the row stays a gap.
    assert next(r for r in gt.coverage(study) if r["name"] == name)["status"] == gt.MISSING


def test_isolated_game_review_reports_refused_equipment_and_rejects_changed_package(tmp_path, monkeypatch):
    monkeypatch.setattr(gt, "run_dir", lambda name: tmp_path / name)
    study = Study(shape="Block", width=12, depth=12, floors=1, catalog_id="industrial_fuel_refinery",
                  equipment=((2, 2, "fired_heater", 1), (4, 7, "crude_tank_floating", 1),
                             (6, 2, "crude_tank_floating", 1)))
    folder, expected = gt.prepare(study, "refinery", isolated=True)
    second, _ = gt.prepare(study, "refinery", isolated=True)
    assert folder != second
    assert expected["equipment_exported"] == 0
    assert len(expected["equipment_rejected"]) == 3
    assert all("open ground" in row["reason"] for row in expected["equipment_rejected"])
    layout = json.loads((folder / "building_bays.json").read_text(encoding="utf-8"))
    assert layout["kit_summary"]["present"] == []
    assert layout["outlets"] == []
    data = {
        "launch": {"test_scene": "StudioPlot"},
        "presentation": {"massing_columns": {"max": expected["columns"]}, "massing_floors_max": {"max": 1},
                         "massing_studio_override": {"max": 1}},
        "studio_package": {"industrial_fuel_refinery": {
            "cells": "read", "prop_hint": "read", "equipment": {"read": 0, "skipped": 0},
        }},
    }
    (folder / "sim_run_dump.json").write_text(json.dumps(data), encoding="utf-8")
    result = gt.read_run(folder, expected, "")
    process = next(row for row in result["findings"] if row["name"] == "Process equipment")
    assert process["status"] == gt.PARTLY
    assert "0 exported · 3 rejected before export · 0 loaded" in process["detail"]
    (folder / "building_bays.json").write_text("{}", encoding="utf-8")
    assert any(row["name"] == "Run mismatch" and row["status"] == gt.ERROR
               for row in gt.read_run(folder, expected, "")["findings"])


def test_command_appends_scenario_only_when_given():
    assert "--scenario" not in gt.command()
    cmd = gt.command(scenario="a/b.scenario.ron")
    assert cmd[cmd.index("--scenario") + 1] == "a/b.scenario.ron"
    assert cmd[cmd.index("--scene") + 1] == "studio"


def test_refinery_outage_study_exports_the_hydrocracker_ids_and_matches_the_scenario(tmp_path, monkeypatch):
    monkeypatch.setattr(gt, "run_dir", lambda name: tmp_path)
    study = gt.refinery_outage_study()
    out, expected = gt.prepare(study, "refinery_outage_plot")
    assert expected["catalog_id"] == "industrial_fuel_refinery" and not expected["equipment_rejected"]
    rows = json.loads((out/"building_bays.json").read_text(encoding="utf-8"))["equipment"]
    assert sum(r["piece_id"] == "hydrocracker" for r in rows) == 2  # project units and roof props stay
    assert {r["instance_id"] for r in rows if r["piece_id"] == "hydrocracker"} == {"eq011", "eq012"}
    scenario = (repo_root()/"assets/scenarios/tests/refinery_outage_plot.scenario.ron").read_text(encoding="utf-8")
    assert "initial_sites" not in scenario.replace("no initial_sites", "")
    for iid in ("eq011", "eq012"):
        assert f'catalog_id: "industrial_fuel_refinery", instance_id: "{iid}"' in scenario


def test_rendered_shell_height_is_reported_separately_from_equipment(tmp_path):
    study, run = _tall_package_run(tmp_path, "read")
    height = next(f for f in run["findings"] if f["name"] == "Height")
    assert height["status"] == gt.NOT_IN_DUMP
    assert "rendered shell height is not independently measured" in height["detail"]

    folder = tmp_path/"run"
    package = json.loads((folder/"building_bays.json").read_text(encoding="utf-8"))
    placement = gt.expected_plot_placement(package, gt.footprint_tiles(study), 0)
    placement["catalog_id"] = "new_building"
    placement["revision"] = 1
    expected = dict(columns=4, floors_max=gt.MASSING_FLOORS_MAX, catalog_id="new_building",
                    placement=placement)
    origin = (21, 32)
    reported = [[x + origin[0], z + origin[1]] for x, z in placement["occupied_tiles"]]
    data = {"presentation": {"massing_columns": {"max": 4}, "massing_floors_max": {"max": gt.MASSING_FLOORS_MAX},
                             "massing_studio_override": {"max": 1}},
            "studio_package": {"new_building": {"cells": "read", "albedo": "read"}},
            "studio_placements": [dict(site_id=1, catalog_id="new_building", package_id="new_building",
                                       revision=1, origin=list(origin), occupied_tiles=reported,
                                       quarter_turns=0, mirror_x=False)],
            "pixel_world": dict(studio_shell_height_m=24.0, studio_shell_vertices=64,
                                studio_equipment_height_m=31.5, studio_equipment_vertices=80,
                                studio_packages_measured=1)}
    findings, _ = gt.dump_findings(data, expected, folder)
    height = next(f for f in findings if f["name"] == "Height")
    assert height["status"] == gt.READS
    assert "Rendered shell 24.00 m from 64 vertices" in height["detail"]
    assert "equipment 31.50 m from 80 vertices" in height["detail"]
    assert "not independently measured" not in height["detail"]


@pytest.mark.parametrize("raw, status", [(None, gt.NOT_IN_DUMP), (3, gt.READS), (2, gt.ERROR)])
def test_wide_plot_uses_pre_lod_height_evidence(tmp_path, raw, status):
    expected = dict(columns=2, floors_max=3, floors_sum=4)
    pres = dict(massing_columns=dict(max=2), massing_floors_max=dict(max=1),
                massing_studio_override=dict(max=1), pixel_px_per_tile=5.3)
    if raw is not None:
        pres.update(massing_source_columns=dict(max=2), massing_source_floors_max=dict(max=raw),
                    massing_source_floors_sum=dict(max=raw+1))
    results, _ = gt.dump_findings(dict(presentation=pres), expected, tmp_path)
    assert next(f for f in results if f['name']=='Height')['status'] == status


def test_plot_power_no_lamp_is_not_truncated():
    assert gt.plot_diagnostics("INFO studio_plot: slot served: PowerLightState=no lamp")['power'] == {'served':'no lamp'}


def test_grid_startup_reports_zero_offer_shed_and_producer_dispatch_separately():
    log = ("INFO studio_plot: slot brownout: grid readiness=VariableZeroOffer producer=false "
           "available_mw=0.000000 demand_mw=12.000000 served_mw=0.000000 dispatched_mw=0.000000 shed=false\n"
           "INFO studio_plot: slot served: grid readiness=Available producer=true "
           "available_mw=30.000000 demand_mw=12.000000 served_mw=12.000000 dispatched_mw=12.000000 shed=false")
    parsed = gt.plot_diagnostics(log)["grid"]
    assert gt.grid_finding("brownout", parsed["brownout"])["status"] == gt.PARTLY
    assert gt.grid_finding("served", parsed["served"])["status"] == gt.READS
    assert gt.grid_finding("served", dict(parsed["served"], dispatched_mw=0))["status"] == gt.PARTLY
    assert "load shed" in gt.grid_finding("served", dict(parsed["served"], shed=True))["detail"]
    assert gt.grid_finding("brownout", dict(parsed["served"], producer=False))["status"] == gt.PARTLY
