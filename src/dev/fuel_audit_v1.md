# Fuel audit

Who makes, stores and burns each fuel. Checked against code and configs on 2026-12-29 (FUEL-SORT). Update a row when a use changes.

**Naming.** Always write the real fuel. `Fuel` alone is only read from older saves, where it means Diesel. `Gasoline` is written in full. Natural gas is `LNG`; `Gas` and `NaturalGas` are read from older saves as LNG. `Gas` remains correct for a plant type (`PowerPlantType::Gas`, `utility_role: "gas"`), an exhaust, and process gas such as `acid_gas`, `top_gas` and fume treatment.

## What uses which fuel

| User | Fuel | Where it is set | State |
|---|---|---|---|
| Coal power plant | Coal | `utilities_coal_plant.json` | Correct |
| Steel mill | Coal | `industrial_steel_mill.json` | Correct |
| Cement kiln | Coal | `concrete_cement_kiln.json` | Correct. The kiln's `fuel` pipe carries powdered coal |
| Geopolymer cement kiln | none | `concrete_cement_kiln_geopolymer.json` | Open: a kiln needs heat, and none is asked for |
| Gas turbine plant | LNG | `gas_turbine_cc.json` | Was `Gas`, which nothing could deliver. Runs at full power until LNG-STOCK adds deliveries |
| Oil power plant | Residue, crude or Diesel | `thermal_fuel_cover` | Residue added. No building of this type is in the game yet |
| Biomass power plant | Wood or `Biomass` | `thermal_fuel_cover` | No building of this type is in the game yet |
| Backup diesel set, import terminal's own set | Diesel | `common.ron`, `materials_import_terminal.json` | Correct |
| Backup gas set | LNG | `common.ron` | Was `Gas`. Burns no stock until LNG-STOCK |
| Alumina calciner | none | `aluminum_alumina_refinery.json` | Open: its `fuel` pipe would carry LNG. Add with LNG-STOCK, or the plant would stop today |
| Bauxite, metal and gravel mines | Diesel | building configs | Correct |
| Construction sites, roads | Diesel | `construction_demand.rs`, `road_tiers.ron` | Correct |
| Ground units | Diesel | `combat/supply.rs` | Correct |
| Drones | JetFuel | `combat/drone_missions.rs` | Counted. A sortie still flies when it runs out |
| Trucks and trains | none | `economy/logistics` | Planned (VEH-FUEL): they move without burning fuel |
| Civilian towns | Gasoline, JetFuel, Residue | market sales in `cargo_kinds_v1.ron` | Open: sold as surplus only, no real demand |

## Where fuel comes from

| Source | Makes |
|---|---|
| Oil well | Oil (crude) |
| Fuel refinery | Gasoline, Diesel, JetFuel, Residue, in shares set by the crude grade |
| Materials import terminal | Diesel, Coal |
| Nothing yet | LNG (LNG-STOCK, LNG-PROCESS, LNG-PORT) |

## What each tank holds

| Piece | Holds | Before |
|---|---|---|
| `crude_tank_floating`, `crude_tank_large`, `tank_battery` | Oil | Same |
| `product_tank_pen`, `product_tank_large`, `prop_tank` | One product the plant makes, uses or holds: Diesel, Gasoline, JetFuel or Residue | Always Diesel |
| `pressure_sphere`, `bullet_tank` | LNG | Diesel |

A new product tank takes the product with the fewest tanks so far, in the order Diesel, Gasoline, JetFuel, Residue. It keeps that product until the player picks another on the plant card; the tank is then pumped empty at 1 unit a second before it switches. A ruptured tank takes nothing until it is repaired, then refills. A plant with fewer tanks than products has no tank for the last ones; that stock counts but cannot spill. The published `industrial_fuel_refinery.tank_farm` has one tank for each product and one for crude.

## How each fuel spills and burns

| Fuel | Spread | Fire crosses the spill | Fully lit pool burns | Flame and smoke |
|---|---|---|---|---|
| Gasoline | Widest, 5 s | 9 m/s | 90 s | Tallest flame, least smoke |
| JetFuel | Wide, 8 s | 2.4 m/s | 150 s | Tall flame, moderate smoke |
| Diesel | Medium, 12 s | 1.4 m/s | 210 s | Medium flame, heavy smoke |
| Crude and Residue | Narrow and thick, 26 s | 0.8 m/s | 360 s | Low flame, heaviest smoke |
| LNG | Not built | Not built | Not built | See LNG-FIRE |

These are game balance values in `src/systems/fire/contents_spill.rs`, not engineering data.
