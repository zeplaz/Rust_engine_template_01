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
