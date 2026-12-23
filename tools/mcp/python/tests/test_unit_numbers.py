"""Installed equipment drives workers, power, capacity and construction cost (kit numbers)."""
from rust_engine_mcp.study_operations import installed_profile

CATALOG = "industrial_fuel_refinery"


def _rows(*ids):
    return [(i * 4, 0, pid, 0) for i, pid in enumerate(ids)]


def test_installed_profile_sums_kit_numbers():
    base = ["cdu_column", "fired_heater", "crude_tank_floating", "product_tank_pen", "flare_stack",
            "cooling_cells", "hydrocracker"]
    p = installed_profile(CATALOG, _rows(*base))
    assert p["equipment_workers"] >= 6 + 2 + 1 + 1 + 4  # flare/cooling live in common.ron
    assert p["equipment_power"] >= 10 + 4 + 8
    assert p["equipment_cost"] >= 40 + 15 + 15 + 15 + 50
    assert p["equipment_labour"] >= 12 + 4 + 3 + 3 + 12


def test_backup_units_add_up_per_fuel_and_draw_nothing():
    base = installed_profile(CATALOG, _rows("cdu_column"))
    p = installed_profile(CATALOG, _rows("cdu_column", "backup_generator_diesel", "backup_generator_diesel",
                                         "backup_solar_array", "backup_generator_gas"))
    assert base["equipment_backup"] == {}
    assert p["equipment_backup"] == {"Diesel": 20.0, "Solar": 5.0, "Gas": 25.0}
    assert p["equipment_power"] == base["equipment_power"]
    assert p["equipment_cost"] > base["equipment_cost"]


def test_a_custom_copy_of_a_backup_unit_keeps_its_rating():
    from rust_engine_mcp import equipment_variants as ev, process_kits as pk
    piece = next(p for p in pk.load_kits()["common"]["pieces"] if p["piece_id"] == "backup_generator_diesel")
    assert pk.parse_ron(ev._ron(piece))["backup"] == {"fuel": "Diesel", "mw": 10.0}


def test_capacity_is_min_over_required_stages():
    # Hydrocracking is optional here, so a second hydrocracker cannot raise the binding rate.
    required = ["cdu_column", "fired_heater", "crude_tank_floating", "flare_stack", "cooling_cells"]
    one = installed_profile(CATALOG, _rows(*required, "hydrocracker"))
    two = installed_profile(CATALOG, _rows(*required, "hydrocracker", "hydrocracker"))
    assert one["installed_capacity_per_tick"] == two["installed_capacity_per_tick"]
    assert two["equipment_workers"] == one["equipment_workers"] + 4
    assert two["equipment_power"] == one["equipment_power"] + 8
    assert two["equipment_cost"] == one["equipment_cost"] + 50
    # A second cdu_column doubles that stage; capacity stays limited by stages with no rate.
    cdu2 = installed_profile(CATALOG, _rows(*required, "cdu_column"))
    assert cdu2["equipment_workers"] == one["equipment_workers"] - 4 + 6
