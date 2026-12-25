# Glacial history and rivers (PLAN-GLACIAL-HYDROLOGY-v1)

Give generated worlds an ice age before the rivers form, so valleys, lakes and rivers agree with each other. Physics comes first. A learned refiner may only add detail later.

## Contract

- **Order:** noise elevation → ice → sea limit → biome classification → rivers and lakes → water carving. The ice pass runs inside the terrain sampling worker, so nothing downstream sees the ground before the ice.
- **Owner:** world generation is the only writer. `glacial.rs` returns a new elevation raster and a `GlacialHistory`. The river solve reads the history.
- **Default:** the ice pass is off. The "Ice age" switch in the world panel turns it on. The river rules below apply to every generated world, so an existing seed keeps its raw ground but gets new rivers and lakes. Saves store the seed, so an old save loaded onto a regenerated world meets different rivers.
- **Storage:** needs chunk-authoritative terrain. Per-tile worlds fill their chunks from noise and would show the old ground, so the pass logs a warning and is skipped there.
- **Failure:** rasters that do not match the world size return no history, and generation continues without ice.

## What the passes do

| Step | Rule |
|:---|:---|
| Snowline | Set so that snow covers the highest 15% of the land, shifted by the temperature field. Every map with land gets ice |
| Ice | 400 m cells, 30 advance and 10 retreat steps. Ice moves once it is thicker than its yield thickness |
| Valleys | Ice presses harder on ground that lay below its surroundings before the ice, so it deepens valleys and leaves ridges |
| Bed | Abrasion follows ice flux and rock hardness. Debris travels with the ice and drops where it melts |
| Basins | New closed basins are recorded as overdeepening and stay lakes |
| Meltwater | Retreat meltwater adds runoff to the river solve |

## Rivers in every generated world

The water solver moves water only between tiles that share a side, and only downhill. World generation has to hand it channels that allow that.

| Step | Rule | Owner |
|:---|:---|:---|
| Routing | Flow crosses filled basins to their outlet | `hydrology/flow.rs` |
| Basins | A basin shallower than 2 m holds no water. Any other fills to its rim, never only its middle | `hydrology/flow.rs` |
| Basins on a river | Deeper than 20 m becomes a lake. Shallower is cut through | `hydrology/flow.rs` |
| Network | One network is drawn for the whole map before anything is dug. Rivers grow on a net of nodes 4 tiles apart. Each starts at a spring or a lake and takes the cheapest way down to a river already there, a lake, the sea or the map edge, so none stops halfway | `river_template.rs` |
| Way | Climbing and digging cost extra, and a cut over 8 m costs much more. A way that needs a cut over 18 m is refused | `river_template.rs` |
| Size | Water is added up from the springs down and sets each river's width: 1.5 tiles at the head, up to 7. Narrower where it falls fast | `river_template.rs`, `river_channels.rs` |
| Layers | Spring lakes, a second outlet for some of them, side streams and bends go on top of the finished network. A pond covers only ground within 5 m of its spring | `river_template.rs` |
| Bed | 5.5 m below the ground, 2.5 m of water in it, always falling to the lake, the sea or the map edge. The limit carries on through lakes, so no river or lake stands above its land | `river_channels.rs` |
| Lakes | Never above their own shore or the rivers that feed them. The floor slopes down from the shore | `river_channels.rs` |
| Land | River banks 3 m and lake shores 2 m above the water. Valley sides rise over 8 tiles | `river_channels.rs` |
| Drawing | Within 2 tiles of water the ground is drawn at its true height. The 50 m terraces return by 7 tiles | `render/pixel_world/field.rs` |
| Menu worlds | Use chunk storage, and get their simulation chunks on entering play. Opening the map editor turns the world into tile entities | `world_gen_panel.rs`, `world_chunks.rs` |

### Size of a river

A tile is 16 m in play. The sizes come from what stands on a river and what draws from it.

| User | Need |
|:---|:---|
| Dam | 12 tiles (192 m) long, with a dry tile at one end at least. The widest river is 7 tiles (112 m) |
| Turbines | 80 m³/s by design. The water system feeds each stream up to 60 m³/s, so a dam belongs below a junction |
| Nuclear cooling | 48 m³/s |
| Trucks | Swept away at 2 m of water, so a river needs a bridge |
| Bridges | Trestle 150 m, Bailey 200 m, girder 600 m. All cross the widest river |

A dam may be turned to cross a river that runs any way. Its bank check measures along its own length, and its powerhouse stands on the downstream side (`DamBody::downstream`).

Measured in the running game before the channels were widened (debug build, 2026-12-23):

| Scene | River tiles above the wet limit | Lake tiles wet | Banks that leak |
|:---|---:|---:|---:|
| City, before the valley work | 90.1% | 100% | 115 |
| City | 99.7% | 100% | 0 |
| PlayQuad (seed 50, was 8) | 99.8% | 100% | 0 |

Measured on generated worlds (2026-12-24):

| Seed | River tiles above the wet limit | Water outside the rivers | Random places where 8 m of water can stand |
|:---|---:|---:|---:|
| 7 | 99.3% | 0% | 70 of 80 |
| 42 | 99.0% | 0% | 67 of 80 |
| 77 | 99.5% | 0% | 71 of 80 |
| 1234 | 98.9% | 0% | 76 of 80 |
| 99001 (city) | 98.9% | 1.8% | 69 of 80 |

A dam that lies along its river is refused. At least 80% of the random places must work on every map.

## A dam anywhere on a river

No place is prepared for a dam. The player picks a spot, and the plan is worked out there from the ground as it is.

| Step | Rule | Owner |
|:---|:---|:---|
| Plan | The river must cross the dam and leave on its lower side. A dam with a river running into its end is refused | `construction/dam_site_plan.rs` |
| Banks | Low ground around the reservoir is closed with earth banks, along the line that takes the least earth | `construction/dam_site_plan.rs` |
| Level | 8 m above the river, or higher where the valley holds more with hardly any earth. Banks cost at most 400 000 m³ | `construction/dam_site_plan.rs` |
| Preview | Under the ghost the map shows flooded land in blue, banks to raise in orange and river bed to dig in red. The report gives the figures, warns of flooded buildings and says why a place is refused | `construction/dam_works.rs` |
| Adjust | Move, turn or stretch the dam. Page Up and Page Down set the level by 1 m, Home returns to the proposal | `construction/dam_works.rs` |
| Works | The placed dam keeps its plan. Crews move the earth outward from the dam, 120 m³ a second of game time. Works and height are saved | `construction/dam_works.rs` |
| Water | The dam holds water, and can be repaired, once its works are done | `construction/dam_barrier.rs`, `construction/site_repair.rs` |

A river rises at its headwater. While a dam stands on the reach between that spot and the far end of its lake, it rises at the far end instead, so the water comes in behind the dam.

Dams from scenarios and the AI have no plan and stand on the ground as it is.

- **Player agency:** the plan is a proposal. Nothing changes before the player places the dam.
- **Room in the world:** a higher level gives more water and takes more land, roads and buildings.
- **Readability:** the colours show the land lost and the work before it is paid for. The dam's card shows how much earth has been moved.
- **Trade-off:** the plan takes 0.2 to 0.5 s in the background, so the preview trails a moving ghost.
- **Play check:** place a dam on any river, raise the level by 2 m, and see the flooded land and the banks grow before building.

Open:

- A dam needs a road within 16 tiles, like every building without its own driveway. The game does not plan that road: a notice in the Build tray asks for it, and the player lays it. An AI faction decides and lays its own under SETTLE-PROJECT; no AI plans a dam yet.
- The dam preview has been seen in the running game (512-tile city map). Building one there from order to full reservoir has not.
- Lake shores still run straight for up to 21 tiles (seed 42, 320 and 512 tiles). WG-1 asks for 10.
- The menu path is covered by a test from generated world to seeded water, not by a run through the menu.

## Sea and beaches

At most 25% of a map up to 320 tiles a side is sea, rising to 45% at 640 (`coast.rs`). Where the noise gives more, the land is raised: higher ground stays higher, so coasts and hills keep their shape. Lakes come on top. Sand lies within 4 tiles of the sea; before, all ground up to 36 m above it was sand.

## Shorelines and towns

Shores ran straight because the sample warp was too weak and too broad to bend them. It now bends them about every 25 tiles by up to 7 tiles (`terrain_noise.rs`). This changes the ground of every seed. Turning or shifting the noise grid was tried first and measured no better.

A generated town goes to the nearest place where the 17 x 17 tiles of its core are dry, or to the place with the least water if there is none (`settlement/town.rs`).

## Maps from the editor

"Play this map" in the map editor hands the edited heights to world generation, which lays rivers and lakes on them and enters play (`edited_ground.rs`). A map that nobody changed gives back the same world. Unbaked road markers are lost.

DamFlood authors its own valley after generation and does not use these channels.

## Differences from the proposal

| Proposal | Decision |
|:---|:---|
| Latitude, axial tilt, wrap-around padding, seam parity across the wrap | Not used. The world is a bounded region of 19 to 624 km. The temperature field gives the cold belts |
| Neural river and lake layer | Later. It needs believable tensors first, and a training and inference path the engine does not have |
| Breaching every pit | Rivers cut through pits up to 20 m deep and fill deeper ones. Pits off the rivers keep the lake and wetland rules |

## Design review

- **Player agency:** the ice age is a choice at world creation and never changes a running world.
- **Room in the world:** broad valley floors give room for towns and roads. Lakes and moraines close off some routes and create natural edges.
- **Readability:** a chain of lakes in a wide valley with a river through it shows where the ice went.
- **Trade-off:** more standing water and flatter valleys, less rough high ground.
- **Play check:** start a chunk-authoritative scene with `WORLD_GEN_GLACIAL=1`, follow one river from a mountain lake to the map edge and find no gap.

## Tools

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib glacial_tensor_sweep -- --ignored --nocapture
```

```powershell
python tools/sim_review/world_tensors_chart.py
```

`WORLD_GEN_GLACIAL=1` turns the ice age on. `WORLD_GEN_TENSORS=1` writes the rasters of any generated world to `debug_runs/world_tensors/`.
