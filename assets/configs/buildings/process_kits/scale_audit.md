# Heavy industry kit scale audit

Draft review of the five base family RON files. Game width and depth are reserved footprint bays × 4 m. Game height is the authored height. The factors divide each game dimension by the corresponding authored reference dimension. A footprint can include access clearance, so the geometry on the sheet can occupy less ground than the footprint reserves.

Reference sizes are working estimates unless supported by the evidence column. A reported dimension for the same class of equipment can establish plausibility. Promoting a reference for a compound piece still requires dimensions for the same equipment boundary. The sheets use Studio’s piece geometry, a fixed orthographic isometric projection, a schematic 4 m vehicle and the same drawing scale across all families.

The 0.70 target applies per axis. The review flags values beyond ±0.02 on height and more than half a 4 m bay from target on the footprint. The half-bay allowance describes quantization in this audit. The tables record the known design decisions. Apart from reactor_containment and flare_tall, every larger sibling's footprint is within 3.0 m of 0.70 of its reference.

Family `compression` labels stay at 0.35 or 0.4 because the published pieces were not rescaled. Larger siblings sit beside them at about 0.70. Changing the family label to 0.70 would misdescribe the published pieces.

At 0.70, both 200 m stack references require a 140 m height. The tall power stack uses the 120 m engine ceiling. The legacy coal stack retains its authored 70 m height. Whole-room references must also be checked against the 96 m width and depth limits before choosing a kit module. The 400 m legacy potline hall would be 280 m deep at 0.70.

**Review status** · Sheets inspected 2026-12-28. Larger siblings read against the 4 m truck; legacy pieces stay small on purpose. Second sources added only where the fetched page states a dimension. Named sign-off is still open for all five families. Published pieces were not rescaled.

## Refinery

[scale_review_refinery.png](scale_review_refinery.png) · 18 pieces · family compression label 0.35

| Piece | Reference W × D × H m | Game W × D × H m | W / D / H factors | Reference evidence | Compression exception |
| --- | ---: | ---: | --- | --- | --- |
| cdu_column | 8 × 8 × 55 | 8 × 8 × 40 | 1.000 / 1.000 / 0.727 | Luanda Refinery gives a 65,000 bpd atmospheric column of about 40–55 m by 5–8 m. Operator Zone gives 30–60 m by 3–12 m for the class. The 8 × 8 × 55 m kit envelope sits at the top of that class. Condenser plan envelope still open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| vdu_column | 12 × 12 × 38 | 8 × 8 × 28 | 0.667 / 0.667 / 0.737 | Nash gives vacuum columns up to 14 m diameter and 50 m height. A Hydrocarbon Processing case gives a VDU middle section of 32.8 ft by 137.8 ft (10.0 m by 42.0 m). The 12 × 12 × 38 m kit envelope sits in that class. Structure beyond the shell remains open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| fired_heater | 14 × 22 × 40 | 8 × 12 × 35 | 0.571 / 0.545 / 0.875 | A Homs cabin heater is 20.000 × 4.800 × 19.650 m. Rijeka and Sisak cylindrical radiant sections are 1.5–13 m diameter and 2.5–25 m high. The 14 × 22 × 40 m kit envelope is larger than those shells; stack and access remain open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| hydrocracker | 40 × 60 × 32 | 12 × 16 × 26 | 0.300 / 0.267 / 0.812 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| fcc_unit | 60 × 60 × 70 | 16 × 16 × 50 | 0.267 / 0.267 / 0.714 | EPA plot plans give an FCC regenerator 18.1 m diameter by 10.7 m on a 30.5 m structure, and a reactor about 9.7 m by 14.3 m on 23.4 m. An FCC module in that study is 150 m by 90 m. The 60 × 60 × 70 m kit is a plot envelope around those vessels, smaller than the EPA module. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| reformer | 30 × 60 × 25 | 8 × 16 × 16 | 0.267 / 0.267 / 0.640 | EPA plot plans give a catalytic reformer module of 75 m by 75 m. Inspectioneering records a Gulf Coast reformer vessel over 38 m tall. The 30 × 60 × 25 m kit is shorter than that vessel and smaller than the EPA module. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| hydrotreater | 25 × 40 × 28 | 8 × 12 × 20 | 0.320 / 0.300 / 0.714 | EPA plot plans give a naphtha hydrotreater module of 180 m by 102 m. Vessel envelope still open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| delayed_coker | 40 × 40 × 90 | 12 × 12 × 60 | 0.300 / 0.300 / 0.667 | Great Lakes Carbon gives coke drums 4–9 m diameter with a straight side around 25 m. EPA plot plans give a delayed coker and coke storage module of 366 m by 180 m. The 40 × 40 × 90 m kit is a derrick envelope, not the drum alone. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| sulfur_recovery | 25 × 25 × 60 | 8 × 8 × 40 | 0.320 / 0.320 / 0.667 | EPA plot plans give a gas concentration and sulfur recovery module of 75 m by 60 m. Vessel and stack envelope still open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| crude_tank_floating | 60 × 60 × 18 | 12 × 12 × 10 | 0.200 / 0.200 / 0.556 | Tank shell: 60 m diameter × 18 m in AOS, 60 m × 22 m in RIVM. EPCLand records a 60 m × 18 m floating-roof crude tank. Bund envelope open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| product_tank_pen | 50 × 50 × 16 | 12 × 12 × 8.5 | 0.240 / 0.240 / 0.531 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| loading_rack | 12 × 40 × 10 | 8 × 16 × 8 | 0.667 / 0.400 / 0.800 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| crude_tank_large | 60 × 60 × 18 | 44 × 44 × 13 | 0.733 / 0.733 / 0.722 | Tank shell: 60 m diameter × 18 m in AOS, 60 m × 22 m in RIVM. EPCLand records a 60 m × 18 m floating-roof crude tank. | Footprint rounded up to whole 4 m bays (at most 2.0 m from 0.70). Height rounded up to a whole metre (+0.4 m). |
| product_tank_large | 50 × 50 × 16 | 36 × 36 × 11 | 0.720 / 0.720 / 0.688 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 1.0 m from 0.70). |
| hydrocracker_block | 40 × 60 × 32 | 28 × 44 × 23 | 0.700 / 0.733 / 0.719 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 2.0 m from 0.70). |
| cooling_cell_bank | 14 × 40 × 14 | 12 × 28 × 10 | 0.857 / 0.700 / 0.714 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 2.2 m from 0.70). |
| flare_tall | 3 × 3 × 90 | 8 × 8 × 63 | 2.667 / 2.667 / 0.700 | ÇimteK reports 90 m for the STAR refinery flare stacks. Footprint and second height source open. | Height follows 0.70 of the 90 m reference. Footprint stays two 4 m bays so the lattice and guyed base still stand on whole bays. |
| loading_gantry | 17 × 114 × 11 | 12 × 80 × 8 | 0.706 / 0.702 / 0.727 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 0.2 m from 0.70). Height rounded up to a whole metre (+0.3 m). |

## Metals

[scale_review_metals.png](scale_review_metals.png) · 26 pieces · family compression label 0.35

| Piece | Reference W × D × H m | Game W × D × H m | W / D / H factors | Reference evidence | Compression exception |
| --- | ---: | ---: | --- | --- | --- |
| digester_row | 20 × 60 × 30 | 8 × 16 × 14 | 0.400 / 0.267 / 0.467 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| settling_tank | 40 × 40 × 12 | 12 × 12 × 5 | 0.300 / 0.300 / 0.417 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| calciner | 8 × 40 × 50 | 4 × 12 × 25 | 0.500 / 0.300 / 0.500 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| potline_hall | 40 × 400 × 20 | 12 × 40 × 10 | 0.300 / 0.100 / 0.500 | WA EPA and Kvande–Drabløs describe larger full potrooms. Basis for this 400 m hall open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| rectifier_yard | 30 × 30 × 10 | 8 × 8 × 6 | 0.267 / 0.267 / 0.600 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| potroom_hall | 137 × 28 × 18 | 96 × 20 × 13 | 0.701 / 0.714 / 0.722 | WA EPA gives 800 × 20 × 22 m for a whole potroom, Kvande–Drabløs give >1 km and examples about 50 m wide and 20 m tall. The 137 m module is a design subdivision. | End-to-end module sized against the 96 m piece limit. Seven modules make a 672 m game line. |
| casting_house | 120 × 60 × 18 | 84 × 40 × 13 | 0.700 / 0.667 / 0.722 | Kit estimate. External measurement open. | Footprint rounded down to whole 4 m bays (at most 2.0 m from 0.70). Height rounded up to a whole metre (+0.4 m). |
| anode_plant | 137 × 57 × 40 | 96 × 40 × 28 | 0.701 / 0.702 / 0.700 | Kit estimate. External measurement open. | Within review tolerance. |
| gas_treatment_centre | 40 × 28 × 60 | 28 × 20 × 42 | 0.700 / 0.714 / 0.700 | Kit estimate. External measurement open. | Within review tolerance. |
| alumina_silo | 30 × 30 × 45 | 24 × 24 × 32 | 0.800 / 0.800 / 0.711 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 3.0 m from 0.70). |
| rectifier_substation | 120 × 60 × 17 | 84 × 40 × 12 | 0.700 / 0.667 / 0.706 | Kit estimate. External measurement open. | Footprint rounded down to whole 4 m bays (at most 2.0 m from 0.70). |
| blast_furnace | 40 × 40 × 100 | 12 × 12 × 40 | 0.300 / 0.300 / 0.400 | steeluniversity gives a modern furnace hearth of 14–15 m and a body height of about 35 m. JFE gives about 80 m total height and about 16 m maximum internal diameter. The 40 × 40 × 100 m kit envelope includes the surrounding structure. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| hot_blast_stoves | 12 × 45 × 45 | 4 × 16 × 30 | 0.333 / 0.356 / 0.667 | JFE gives a hot stove about 12 m in diameter and about 55 m high. A row of stoves is longer than one shell. Second plan source for the row open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| coke_ovens | 20 × 120 × 100 | 8 × 20 × 45 | 0.400 / 0.167 / 0.450 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| converter_shop | 40 × 60 × 60 | 12 × 16 × 28 | 0.300 / 0.267 / 0.467 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| blast_furnace_large | 50 × 50 × 110 | 36 × 36 × 78 | 0.720 / 0.720 / 0.709 | Hyundai Steel No. 1 is 110 m high with a 17 m maximum width. JFE gives about 80 m total height for a large furnace. The 50 × 50 m plan is a structure-and-access envelope, not the shell diameter. | Footprint rounded up to whole 4 m bays (at most 1.0 m from 0.70). |
| stove_row | 15 × 60 × 50 | 12 × 44 × 36 | 0.800 / 0.733 / 0.720 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 2.0 m from 0.70). |
| coke_battery | 16 × 137 × 80 | 12 × 96 × 56 | 0.750 / 0.701 / 0.700 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 0.8 m from 0.70). |
| sinter_plant | 60 × 120 × 60 | 44 × 84 × 42 | 0.733 / 0.700 / 0.700 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 2.0 m from 0.70). |
| steel_shop | 60 × 137 × 70 | 44 × 96 × 49 | 0.733 / 0.701 / 0.700 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 2.0 m from 0.70). |
| rolling_mill_hall | 137 × 46 × 20 | 96 × 32 × 14 | 0.701 / 0.696 / 0.700 | Kit estimate. External measurement open. | End-to-end module sized against the 96 m piece limit. Six modules make a 576 m game line. |
| stock_yard | 137 × 69 × 14 | 96 × 48 × 10 | 0.701 / 0.696 / 0.714 | Kit estimate. External measurement open. | Within review tolerance. |
| digester_train | 34 × 114 × 40 | 24 × 80 × 28 | 0.706 / 0.702 / 0.700 | Kit estimate. External measurement open. | Within review tolerance. |
| thickener_tank | 60 × 60 × 11 | 44 × 44 × 8 | 0.733 / 0.733 / 0.727 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 2.0 m from 0.70). Height rounded up to a whole metre (+0.3 m). |
| precipitator_row | 34 × 137 × 40 | 24 × 96 × 28 | 0.706 / 0.701 / 0.700 | Kit estimate. External measurement open. | Within review tolerance. |
| calciner_unit | 34 × 57 × 70 | 24 × 40 × 49 | 0.706 / 0.702 / 0.700 | Kit estimate. External measurement open. | Within review tolerance. |

## Chemical

[scale_review_chemical.png](scale_review_chemical.png) · 6 pieces · family compression label 0.35

| Piece | Reference W × D × H m | Game W × D × H m | W / D / H factors | Reference evidence | Compression exception |
| --- | ---: | ---: | --- | --- | --- |
| reactor_stirred | 4 × 4 × 10 | 4 × 4 × 8 | 1.000 / 1.000 / 0.800 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| reactor_tubular | 15 × 40 × 12 | 8 × 12 × 8 | 0.533 / 0.300 / 0.667 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| distillation_train | 20 × 60 × 60 | 8 × 16 × 30 | 0.400 / 0.267 / 0.500 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| pressure_sphere | 16 × 16 × 18 | 8 × 8 × 8 | 0.500 / 0.500 / 0.444 | Anton reports 15.7 m inside diameter. Singapore PEB gives a 16 m design example with 1.5 m ground clearance (17.5 m to shell top). Installed height remains open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| bullet_tank | 4 × 30 × 5 | 4 × 12 × 3.4 | 1.000 / 0.400 / 0.680 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| scrubber_tower | 4 × 4 × 30 | 4 × 4 × 16 | 1.000 / 1.000 / 0.533 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |

## Cement

[scale_review_cement.png](scale_review_cement.png) · 9 pieces · family compression label 0.4

| Piece | Reference W × D × H m | Game W × D × H m | W / D / H factors | Reference evidence | Compression exception |
| --- | ---: | ---: | --- | --- | --- |
| rotary_kiln | 6 × 90 × 10 | 8 × 32 × 6.6 | 1.333 / 0.356 / 0.660 | CemNet and UNIDO both report a 6 m diameter × 90 m kiln shell for Xuzhou. Bartin reports a smaller 4.2 × 62 m kiln, so installed height of the Xuzhou line remains open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| preheater_tower | 20 × 20 × 110 | 8 × 8 × 45 | 0.400 / 0.400 / 0.409 | DTU figure 23 gives 110 m. Bartin Cimento's six-stage tower is 100 m. TESPL gives 75–100 m for the class. Plan envelope open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| clinker_cooler | 15 × 30 × 15 | 8 × 12 × 8 | 0.533 / 0.400 / 0.533 | A FLSmidth model cooler is 36 m long, 4 m wide and 3 m tall. A BUA plant cooler is 30 m by 5 m. The 15 × 30 × 15 m kit is a housing envelope around a cooler of that length; housing height remains open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| silo_pair | 20 × 10 × 50 | 8 × 8 × 20 | 0.400 / 0.800 / 0.400 | Appenzeller reports typical 20,000 t cement silos at 20 m diameter and 60 m height, with diameters up to 30 m. The 20 × 10 m pair plan is narrower than two such shells side by side. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| kiln_line | 17 × 91 × 13 | 12 × 64 × 9 | 0.706 / 0.703 / 0.692 | CemNet and UNIDO report a 90 m shell at Xuzhou. Full envelope with drive, hood and piers open. | Within review tolerance. |
| preheater_tower_large | 26 × 26 × 103 | 20 × 20 × 72 | 0.769 / 0.769 / 0.699 | Kottmann reports about 100 m at Burglengenfeld. DTU figure 23 gives 110 m. Bartin Cimento's tower is 100 m. Plan envelope open. | Footprint rounded up to whole 4 m bays (at most 1.8 m from 0.70). |
| raw_mill_house | 50 × 40 × 40 | 36 × 28 × 28 | 0.720 / 0.700 / 0.700 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 1.0 m from 0.70). |
| clinker_store | 60 × 60 × 43 | 44 × 44 × 30 | 0.733 / 0.733 / 0.698 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 2.0 m from 0.70). |
| cement_silo_row | 23 × 91 × 56 | 16 × 64 × 39 | 0.696 / 0.703 / 0.696 | Appenzeller reports typical 20,000 t cement silos at 20 m diameter and 60 m height. A row of those shells is longer than one 20 m silo; the 91 m row length remains a kit layout figure. | Within review tolerance. |

## Power

[scale_review_power.png](scale_review_power.png) · 19 pieces · family compression label 0.4

| Piece | Reference W × D × H m | Game W × D × H m | W / D / H factors | Reference evidence | Compression exception |
| --- | ---: | ---: | --- | --- | --- |
| boiler_house | 30 × 45 × 75 | 12 × 16 × 30 | 0.400 / 0.356 / 0.400 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| turbine_hall | 30 × 80 × 35 | 8 × 20 × 14 | 0.267 / 0.250 / 0.400 | Munmorah’s turbine hall is 270 m long and 35 m wide. The 30 × 80 m kit is a compressed module of that class. Hall height remains open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| cooling_tower_hyperbolic | 110 × 110 × 150 | 16 × 16 × 36 | 0.145 / 0.145 / 0.240 | JICA gives about 110 m base diameter and ≥140 m height. Lu'an gives 150 m height. Shazand towers are 110 m base diameter and 130 m high. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| coal_stack | 8 × 8 × 200 | 4 × 4 × 70 | 0.500 / 0.500 / 0.350 | Didcot A height is 199.5 m in ITV and about 200 m in the KHL site report. Diameter open. | Published piece kept at 70 m so existing sites keep their look until refitted. A 0.70 factor of 200 m would also exceed the 120 m height cap. |
| coal_yard | 120 × 120 × 15 | 16 × 16 × 10 | 0.133 / 0.133 / 0.667 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| precipitator | 25 × 25 × 30 | 8 × 8 × 14 | 0.320 / 0.320 / 0.467 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| turbine_enclosure | 15 × 30 × 12 | 8 × 12 × 8 | 0.533 / 0.400 / 0.667 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| hrsg | 20 × 40 × 30 | 8 × 16 × 22 | 0.400 / 0.400 / 0.733 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| gt_stack | 6 × 6 × 60 | 4 × 4 × 35 | 0.667 / 0.667 / 0.583 | Kit estimate. External measurement open. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| containment_dome | 45 × 45 × 65 | 12 × 12 × 26 | 0.267 / 0.267 / 0.400 | Vogtle containments are 140 ft (42.7 m) diameter and 226 ft (68.9 m) high. The French 900 MWe containment is 37 m diameter and 59 m high. Kit 45 × 45 × 65 m is near that class. | Published piece kept at its authored size so a site built before the rescale keeps its look until refitted. |
| boiler_unit | 50 × 60 × 75 | 36 × 44 × 53 | 0.720 / 0.733 / 0.707 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 2.0 m from 0.70). |
| turbine_hall_unit | 50 × 50 × 35 | 36 × 36 × 25 | 0.720 / 0.720 / 0.714 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 1.0 m from 0.70). |
| power_stack | 18 × 18 × 200 | 12 × 12 × 120 | 0.667 / 0.667 / 0.600 | Didcot A height is 199.5 m in ITV and about 200 m in the KHL site report. Diameter open. | 120 m engine height cap. A 0.70 factor of the 200 m reference would be 140 m. |
| coal_stockyard | 137 × 100 × 14 | 96 × 72 × 10 | 0.701 / 0.720 / 0.714 | Kit estimate. External measurement open. | Footprint rounded up to whole 4 m bays (at most 2.0 m from 0.70). |
| cooling_tower_large | 110 × 110 × 150 | 80 × 80 × 105 | 0.727 / 0.727 / 0.700 | JICA gives about 110 m base diameter and ≥140 m height. Lu'an gives 150 m height. Shazand towers are 110 m base diameter and 130 m high. | Footprint rounded up to whole 4 m bays (at most 3.0 m from 0.70). |
| switchyard | 100 × 70 × 17 | 72 × 48 × 12 | 0.720 / 0.686 / 0.706 | Kit estimate. External measurement open. | Footprint rounded to whole 4 m bays (at most 2.0 m from 0.70). |
| reactor_containment | 60 × 60 × 70 | 48 × 48 × 50 | 0.800 / 0.800 / 0.714 | APR1400 inside diameter is 45.72 m and inside height is 76.66 m. Vogtle is 42.7 m by 68.9 m. The 60 × 60 m kit plan includes the surrounding shield and access, not the shell alone. | Plan is 48 m so the shield and access stay on whole bays around a shell smaller than the 60 m reference. |
| nuclear_turbine_hall | 137 × 57 × 40 | 96 × 40 × 28 | 0.701 / 0.702 / 0.700 | Kit estimate. External measurement open. | Within review tolerance. |
| gt_power_block | 40 × 90 × 60 | 28 × 64 × 42 | 0.700 / 0.711 / 0.700 | Kit estimate. External measurement open. | Within review tolerance. |

## Sources

- [AOS, crude oil reservoir example on PDF p. 4](https://aos.ro/wp-content/anale/TVol16Nr1Art.7.pdf#page=4)
- [RIVM/INERIS, tank comparison in table 21](https://www.rivm.nl/bibliotheek/rapporten/620001002.pdf#page=54)
- [ÇimteK, STAR refinery project on PDF p. 9](https://cimtek.com.tr/wp-content/uploads/2024/09/CIMTEK-KATALOG-ING-REV-Son.pdf#page=9)
- [WA EPA, proposed potroom dimensions in §3](https://library.dbca.wa.gov.au/Journals/080239/080239-214.pdf#page=26)
- [Kvande–Drabløs, An Aluminum Production Plant](https://pmc.ncbi.nlm.nih.gov/articles/PMC4131935/)
- [Anton Oilfield Services, T-93310 vessel specification on PDF p. 5](https://mall.antonoil.com/uploads/20221013/2619a2cf04def2fb41a359417c057b78.pdf#page=5)
- [Singapore Professional Engineers Board, question 7](https://www1.peb.gov.sg/files/Downloads/Info%20on%20Exams/PPE2025.pdf#page=83)
- [CemNet, Xuzhou Polysius kiln](https://www.cemnet.com/News/story/146049/polysius-commissions-two-10-000-tpd-kiln-lines-in-china.html)
- [UNIDO, Xuzhou Polysius kiln on PDF p. 84](https://downloads.unido.org/ot/47/88/4788233/20001-_23053.pdf#page=84)
- [Kottmann, Burglengenfeld kiln modernization](https://kottmann-engineering.com/en/portfolio/burglengenfeld/)
- [DTU, cement preheating facilities, figure 23](https://backend.orbit.dtu.dk/ws/portalfiles/portal/96813711/Thesis_klar_til_tryk_ny_a4_format_Claus_Maarup.pdf#page=52)
- [JICA, natural draft cooling tower design on report p. 7-49](https://openjicareport.jica.go.jp/pdf/12267431_02.pdf#page=67)
- [Materials, Lu’an Power Station case study in §2.1](https://www.mdpi.com/1996-1944/12/13/2038)
- [ITV, Didcot A chimney dimensions](https://www.itv.com/news/meridian/2020-02-09/didcot-chimney-demolished-despite-strong-winds)
- [KHL, Didcot A site report](https://www.khl-group.com/digital-mag/DRI/2015/DRI-March-April-2015/files/assets/common/downloads/Access%20International%20May-June%202013.pdf#page=37)

- [Luanda Refinery, CDU column dimensions](https://luandarefinery.com/operations/process-units/)
- [Operator Zone, CDU column class dimensions](https://operatorzone.com/crude-distillation-unit-cdu-a-comprehensive-technical-guide/)
- [EPCLand, 60 m × 18 m crude tank example](https://epcland.com/refinery-storage-tanks/)
- [steeluniversity, modern blast furnace hearth and body](https://steeluniversity.org/courses/man0103300-blast-furnace/)
- [JFE, blast furnace and hot stove dimensions](https://www.jfe-21st-cf.or.jp/chapter_2/2d_1.html)
- [Hyundai Steel, No. 1 blast furnace 110 m](https://www.hyundainews.com/assets/documents/original/19072-HYUNDAISTEELSTARTSOPERATIONOFITSNO.1BLASTFURNACE.html)
- [Bartin Cimento, 100 m preheater and 4.2 × 62 m kiln](https://indiancementreview.com/2016/07/bartin-cimento-meets-guarantees-2/)
- [TESPL, preheater cyclone assembly 75–100 m](https://www.tespl.com/blog/WHRS-and-PP-for-Cement-Plants.php)
- [Shazand, cooling towers 110 m base and 130 m high](https://www.bolandpayeh.co.ir/en/shazand-powerplant)
- [Southern Nuclear, Vogtle containment 140 ft by 226 ft](https://www.southernnuclear.com/news-center/education/nuclear-containment.html)
- [Techniques de l'Ingénieur, 900 MWe containment 37 m by 59 m](https://www.techniques-ingenieur.fr/en/resources/power-and-energy-th4/nuclear-engineering-ti180/containment-enclosures-b3290/various-types-of-speaker-2)
- [NRC APR1400 DCD, containment 45.72 m by 76.66 m](https://www.nrc.gov/docs/ml1328/ml13281a729.pdf)
- [Nash, vacuum column diameter up to 14 m and height up to 50 m](https://www.nashpumps.com/en/industries/chemical/vacuum-distillation/)
- [Hydrocarbon Processing, CDU-VDU column sizes](https://www.hydrocarbonprocessing.com/news/2026/02/digital-exclusive-innovative-grassroots-cdu-vdu-configuration-pioneering-energy-efficiency-and-net-zero-pathways-in-modern-refineries)
- [IntechOpen, Homs cabin heater 20.000 × 4.800 × 19.650 m](https://cdn.intechopen.com/pdfs/11623/intech-fired_process_heaters.pdf)
- [Rijeka and Sisak process heaters, cylindrical radiant 1.5–13 m by 2.5–25 m](https://hrcak.srce.hr/120201)
- [arXiv, FLSmidth cooler model 36 m by 4 m by 3 m](https://arxiv.org/abs/2409.09076)
- [IOSRJEN, BUA cooler 30 m by 5 m](https://iosrjen.org/Papers/vol12_issue11/C1211012537.pdf)
- [EPA, Development of Petroleum Refinery Plot Plans](https://nepis.epa.gov/Exe/ZyPURL.cgi?Dockey=91010FV6.TXT)
- [Inspectioneering, catalytic reformer over 38 m](https://inspectioneering.com/journal/2022-04-28/10086/asset-integrity-case-study-catalytic-reformer-support-structure)
- [Great Lakes Carbon, coke drums 4–9 m diameter](http://coking.com/wp-content/uploads/sites/2/2013/11/DelayedCokingFundamentals.pdf)
- [Appenzeller, cement silos 20 m by 60 m](https://doi.org/10.1109/citcon.2011.5934558)
- [Engineers Australia, Munmorah turbine hall 270 m by 35 m](https://portal.engineersaustralia.org.au/system/files/engineering-heritage-australia/nomination-title/HRP.Munmorah%20Power%20Station.Nomination.V2.4%20Oct%202017.pdf)
