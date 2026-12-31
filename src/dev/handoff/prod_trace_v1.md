# PROD-TRACE: how a design, a plant line and a finished unit connect

Review only, 2026-12-31. Nothing was built or run, so no row is graded Shown; no row may become a fix card without review or its smallest test. Paths are under `src/`. Go by symbol if a line has moved.

Files: `research/engineering.rs`, `entities/production/core/{manufacturing_plugin,manufacturing,uas_line}.rs`, `combat/{formation,capability_toe}.rs`, `gui/hud/engineering_console.rs`, `assets/configs/research/engineering_doctrine_v1.ron`, `assets/configs/combat/capability_toe_v1.ron`. A few callers outside the scope lock were searched only to settle reach.

```
rg -n "recipe_for|record_production|recipe_from_design" src
rg -n "EngineeringCmd::" src
rg -n "cost_mul|quality_mean|quality_var|spare_availability|last_batch_quality|failure_bias" src
rg -n "request_retool|spawn_formation\(|DronePackage::|MissilePackage::" src
rg -n "DesignPointBook" src
```

## The seven rows

Line numbers without a file are `manufacturing_plugin.rs`.

| Row | Verdict | Where | Claim as settled | Reach in a normal game | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|---|
| 1 | Confirmed | `tick_manufacturing_nodes`: `recipe_for(0, …)` 290, `record_production(0, …)` 342, `yield_mul(MANUF_UAS_ASSEMBLY)` 267-269 | Every plant uses faction 0's doctrine, aspects and drone research, and credits faction 0's batches. Faction 0 is the player (`OwnerId::PLAYER`). The node query reads no owner. | Any AI-owned manufacturing plant | Traced | Two plants owned by factions 0 and 1, set faction 0 to Prototype; faction 1's throughput must not change (it will) | research + entities/production |
| 2 | Confirmed; "only the drone line can retool" dismissed for play | `tick_manufacturing_nodes` 290; `uas_line.rs` `UasAssemblyLine::request_retool` | The design key is the process blueprint (`mfg_*`), shared by all plants of that process and by several catalogue ids. `request_retool` has no caller outside tests, so no plant retools, the drone line included. | Every plant | Traced | Two drone plants share one `units_produced`; search finds no production caller of `request_retool` | research, entities/production, gui |
| 3 | Confirmed, and wider | `engineering.rs` `EngineeringCmd` (761); `gui/hud/engineering_console.rs` 251, 284; `ai/faction/engineering.rs` 52-77 | Only `SetFlow` and `SetDoctrine` have senders. `FieldFeedback`, `NoteScaleLine`, `SpendAspect` and `SupplyShock` have none. `scale_lines` stays 1, nothing comes back from the field, and banked design points (45 % of income) cannot be spent. | Always | Traced | Search for senders; in a run, pool only rises | gui, combat |
| 4 | Confirmed, with limits | 291-299, 326; `engineering.rs` `DesignRecipe` | Throughput and time scale `current_throughput`; failure rate cuts the buffered output (`kept`, line 326). Quality, variance, spares and `cost_mul` reach only the Engineering window (`cost_mul` not even that: nothing reads it). Concrete, aluminium and auxiliary power have no `output_buffer_tag`, so they stop at line 318: nothing consumes their `current_throughput` but presentation, and they record no batch. | Every plant | Traced | Change `quality_mean` and `cost_mul`, compare a dump: no difference | entities/production |
| 5 | Confirmed | `engineering.rs` `EngineeringStream::from_blueprint_id` (240) | The stream is guessed from substrings. Results: fibre draw is Comms, mine and dragon-teeth lines are Civil, concrete is Logistics, aluminium is Civil. | Every batch | Traced | Table test over the 11 blueprint ids | research |
| 6 | Mostly dismissed | `engineering_doctrine_v1.ron`; `engineering.rs` `default_doctrines` (129), `set_doctrine` (562), `record_production` (604), `earn_dp` (488) | The seven doctrine figures and recipe weights are now in the config file. Still in code: retool steps 8/20/35, learning factors 1.6/1.15/0.75, standardisation +0.05/-0.08, spare depth x0.85, 45 % bank split, scale-line figures, failure weight 0.35 at line 326. The built-in fallback `default_doctrines` repeats the file. | Always | Traced | Edit the file, check the recipe changes | research |
| 7 | Confirmed | `combat/formation.rs` `apply_refits` (66), `spawn_formation` (248); `combat/toe_refill.rs` `DronePackage::bump` (56) | Formations come from the faction start file, scenarios and saves only; no plant builds one. Refill raises strength, supply and counts. `vehicle.refit` sets `Formation.refitted` (fixed multipliers from the balance table, research-gated, no material cost) and meets no design. Drone refill stamps the role's built-in catalogue id whatever generation the plant built. | Always | Traced | Build every plant; formation count does not rise | combat, entities/production |

## Five more the trace turned up

| # | Where | Claim | Reach | Grade | Smallest test | Owner |
|---|---|---|---|---|---|---|
| E1 | `tick_manufacturing_nodes` 339-342 (`units = kept.floor()`); `engineering.rs` `record_production` (retool countdown) | A batch is stamped only when one call keeps at least 1.0 unit, and only a batch counts down the retool. With a fresh design at x1 speed (one step per call), retool output is about 0.23 (Prototype), 0.48 (Iterate) or 1.15 (Mass) of the target before the failure cut. So under Iterate the drone line (2.0), and under Prototype every line below about 4.7 (all but the battery line at 6.0), records no batch: no learning, and "retooling" never ends. The countdown also runs once per plant batch, so two plants of one kind halve it. | Engineering window, Prototype or Iterate button on such a design; AI plants inherit it through row 1 | Traced (arithmetic, not run) | Drone plant, set Iterate, step 100 times: `retool_ticks_remaining` stays 20 | research + entities/production |
| E2 | `engineering.rs` `earn_dp` (504) | The 55 % of design points spent by flow weights goes to the made-up design `__stream.<name>`. `recipe_for` is only asked for blueprint ids, and the window hides `__stream` rows. The flow sliders change no plant. | Always; the flow buttons and the AI both send `SetFlow` | Traced | Two books with opposite weights, same production: recipes for a blueprint id are equal | research |
| E3 | `engineering.rs` `DesignPointBook`; `uas_line.rs` `UasAssemblyLine` | Neither is named in any save code, so doctrine, aspects, unit counts, pools and a line's product are lost on restart, and a load in the same process keeps the book of the world just left. | Save, then Load | Traced | Set a doctrine, save, start a new process, load | research + io |
| E4 | `engineering_console.rs` `engineering_doctrine_click_system` (248, `frame.designs.first()`); `ai/faction/engineering.rs` `design_id: "mfg_ai_primary"` | The player's doctrine button always acts on the first design in name order (no design filter is ever set). The AI sets the doctrine of an id no plant has, so AI doctrine does nothing. | Engineering window; every AI faction each 60 steps | Traced | Two designs: the button can change only the first. AI book: no `mfg_*` design changes | gui, ai |
| E5 | `tick_manufacturing_nodes` 327-335; `economy/logistics/orders/plugin.rs` `bridge_mfg_output_stock` | The drone line credits the same `kept` to `drone_airframe` and to `owa_prop_g1`, and the bridge copies every buffer tag into logistics stock. Only `drone_airframe` is consumed, so a second, never-used stock of equal size builds up. | Any working drone plant | Suspected (stock effect not followed through the order sim; `owa_prop_g1` is not in the cargo registry) | Run one plant, list the site's stock rows | entities/production + economy |

## What a faction can field

| Thing | Where it comes from | Consumes | Design / doctrine / quality touches it? |
|---|---|---|---|
| Truck (box, bulk, tanker, troop) | Starting fleet (`DepotStartingFleet`); `AddVehicle` (orders panel); automatic `BuildVehicle` at a depot (`orders/fleet_growth.rs`) | Built ones: 6+2, 10+3, 8+2, 5+2 Steel + Machinery; seeded and added ones: nothing | None |
| Mechanized, Armor, Artillery, Recon, Engineer, AirDefense formations | Faction start file, scenario, save (`spawn_formation`). No production path. | Upkeep: ammo, Diesel, rations, engineering, personnel | No design or quality. `vehicle.refit` (research) applies fixed multipliers |
| Infantry formations | Same | Same upkeep; losses refilled by `personnel` cargo, which depots regain over time (`orders/personnel_source.rs`) | None; refit excluded |
| Drones (six roles) | A `DronePackage` in production code comes from a scenario (`scenario/scenario_map.rs`); refill tops existing packages up | 1 `drone_airframe` + 1 `drone_battery` each (`capability_toe_v1.ron`); fibre demand is published for fibre packages | Indirectly only: player's doctrine and aspects change how fast and how many plants make parts. Flight figures come from the air-vehicle catalogue, with faction variants |
| Missiles (cruise, SAM short/medium, ABM) | Start loads (mobile AA, air defence sites, scenario), then refill from front stock | body + warhead + seeker (cruise, SAM medium); body + seeker (SAM short, ABM) | Same as drones: production rate and kept share only; no quality on the missile |

## Order suggested for fix cards (after review)

Row 1 first. Then E1 (a player can lock a line out), E2 and E4 (the controls do nothing), E3. Rows 2 and 7 need a design decision (product models, several lines per plant) before a fix.

## Not done

No test or playcheck was run. Commands on the card for the integrator: `cargo test -p proc_A_dine01 --lib engineering` and `playcheck.py --scene dam`, both through `tools/heavy.ps1`.
