# PLAN-LIGHTING-v1: night lighting of buildings, yards, roads, rails and vehicles

| Field | Value |
|:---|:---|
| Status | Proposed, 2026-12-31 |
| Basis | Read from the code. No game run, capture or timing was made for this review |
| Builds on | [Street lamps](plan_street_lamps_art_requests_v1.md), [depot lights](plan_truck_yards_v1.md#roads-are-built-from-depots), [GPU site lighting](gpu_site_review_v1.md) |
| Decision needed | Section 6: which roads get lamps, and whether lamps draw power |

In short: roads do have lamps, and lamps do follow power. Railways, crossings and signals have none. The main limit is that only 24 lamps at a time throw real light, and nearby windows can use most of them.

Paths below are in `src/render/pixel_world/` unless they say otherwise. One tile is one display unit and 16 m.

## 1. What exists

| Light | Drawn in | Follows | Real light | Adjustable today |
|---|---|---|---|---|
| Street lamp, gravel road or better, bridges included | `street_lamps.rs`, `power_lights.rs:523` | Grid point within 96 m, night, hours, flood, debris, damage | Yes, from the pool of 24 | Player: road card (style, night hours, strip, restore, relight), Options (on, spacing, entrances). Config: `assets/config/infrastructure/street_lamp_styles_v1.json` |
| Entrance lamp, one per power consumer | `power_lights.rs:559` | Building power | Yes, pool | On or off in Options |
| Building roof lamp, warm or blinking red | `power_lights.rs:1527` | Building power: red when cut off or short | Yes, pool | No |
| Studio lights: roof, wall, floodlight, beacon, sign, lighthouse | `power_lights.rs:1250` | Powered, Running or Warning | Yes, pool. Marker only glows | Artist, per light: colour, rhythm, size, glow, brightness, reach. Aim and turning for three kinds |
| Studio windows and entrance glass | `studio_facade.rs:617`, `power_lights.rs:1311` | Building power: full, 35% or dark | Yes, pool, at 35% strength | Which bays are lit, through the emission mask |
| Studio roof lamp placed as a plan feature | `studio_facade.rs:1489` | Building power | Glow only | Where it stands |
| Fire station and road depot windows, about 1 in 10 lit | `fire_station_look.rs:147`, `road_depot_look.rs` | Building power | Glow only | No |
| Fire station and depot symbols | `power_lights.rs:1087` | Building power | Yes, pool (small) | No |
| Fire station tower: corner lights, turning red beacon | `power_lights.rs:1135` | Power; turns while engines are out | Beacon only, while turning | No |
| Yard lighting mast | `yard_lights.rs:179` | Its own generator: always lit | Yes, pool (flood) | No |
| Yard beacon, yellow, or yellow to blue | `yard_lights.rs:188` | A truck being handled | While working | No |
| Yard and depot gate bollards | `yard_gate_look.rs:311`, `yard_lights.rs:202` | Night only, not power | Glow only | No |
| Refinery flare | `plant_motion.rs:211` | Plant work | Yes, 4 lights of its own, 144 m reach | No |
| Vehicle headlights and tail lights | `src/presentation/vehicle_voxel_mesher.rs:801` | Daylight below 0.35 (`truck_view.rs:399`) | No: coloured boxes | Sockets in the vehicle grammar RON |
| Fire engine flashers | `src/render/fire_vfx/water_jets.rs:57` | Engine at work | No: particles | No |
| Fires | `fire.rs`, `src/render/pipelines/light.rs` | Fire heat | Not in the voxel view: the 16 fire lights are in map space on another layer (`power_lights.rs:1657`) | No |
| Sun, moon, sky | `camera.rs:522` | Game clock | Yes, with shadows. Moon 260 lx, noon 3,200 lx | No |

**Missing, after a search of `src`:**

| Missing | What the code shows |
|---|---|
| Railway signals | The simulation publishes red, yellow and green (`src/economy/logistics/rail_dispatch.rs:419`). Nothing found that draws it |
| Level crossing lamps, station and platform lamps | Crossings exist as a junction kind only. Rails are set unlit (`roads.rs:53`) |
| Lamps that mark a junction, bridge or bend | Lamps are spaced evenly and know nothing of what they stand at |
| Obstruction lights on stacks and pylons | Process kits list `Beacon` points (`assets/configs/buildings/process_kits/common.ron:260`). No reader found |
| Lights of road works, dams, squares and parks | None found |
| Lamps on worn tracks and dirt roads | Dark on purpose (`roads.rs:53`). Keep |

## 2. Faults and limits

### Wrong today

F1 was fixed on 2026-12-31: lamps are built again when the view has moved on by 8 tiles.

| # | Fault | Where | What the player sees |
|---|---|---|---|
| F1 | Street lamps are culled to the camera view only when the lamp meshes are rebuilt. The rebuild key has no camera in it | `power_lights.rs:1417`, `:1553` | Likely: after moving the map at night, streets have no lamps until some lamp or building changes. Confirm first |
| F2 | A style's colour never reaches the game: the lamp record has no colour field | `power_lights.rs:335`, `:611` | Changing style alters the swatch on the road card, not the colour of the light |
| F3 | A short supply counts as a dead feed | `power_lights.rs:521`, `:565` | In a brownout, lamps beside a short building go black instead of dim, others stay full |
| F4 | Options text says "red = grid down", but street lamps go dark | `src/gui/options_street_lights_ui.rs:122`, `power_lights.rs:606` | The legend is wrong |
| F5 | A spacing of 30 m in Options means "use the style's own" | `street_lamps.rs:524` | 25 and 35 m change every road, 30 m does not |
| F6 | No save or load of the Options choice was found | `options_street_lights_ui.rs:20` | It would return to the default |
| F7 | Spacing restarts at every road piece. The function that joins pieces is used only by its test | `power_lights.rs:533`, `:214` | Uneven gaps. A piece shorter than half the spacing gets no lamp |
| F8 | The Studio calls floodlight, sign and lighthouse "studio only". The game draws them | `study_preview.py:80-87`, `design_lab.py:1881`, `power_lights.rs:1250` | Artists are told their light will not appear |

### Quality and cost limits

| # | Limit | Where | Effect |
|---|---|---|---|
| L1 | 24 real lights, at most 4 of them aimed, chosen by distance to the camera focus and dimness | `power_lights.rs:593`, `:1776` | Size, screen position and brightness do not count. Far lamps only glow |
| L2 | Every lit window bay asks for a light of its own | `power_lights.rs:1348` | One large facade can take most of the pool and darken the street before it |
| L3 | Choice is redone every 10 frames, with no fade and no preference for current holders | `power_lights.rs:1700` | Light pops on and off while the camera moves |
| L4 | The first two places own the shadows, and aimed lights come first | `power_lights.rs:596`, `:1789` | Shadows jump between lamps |
| L5 | Bulbs are cubes. A paved-road bulb is 2.2 m wide on a 6 m post 0.7 m thick, with no arm | `power_lights.rs:1051`, `:1058` | Lamps look like toys up close |
| L6 | The pool of light is one flat round disc about 0.5 m above one ground sample | `power_lights.rs:1011` | It cuts into slopes, crosses walls and kerbs, and is round under every lamp |
| L7 | Discs are added over real light, so nearby lamps are counted twice | `power_lights.rs:1069` | A lamp changes brightness when it gains or loses its real light |
| L8 | GPU-drawn windows and boxes use one daylight value; trees use the sun only | `assets/shaders/cull/pixel_world_site.wgsl:101`, `pixel_world_tree.wgsl:422` | Lamps do not light trees or these building parts |
| L9 | Voxel trucks use an unlit material | `roads.rs:780` | Trucks do not darken in shade or brighten under a lamp |
| L10 | One window colour, the same all night | `pixel_world_site.wgsl:83` | Towns look uniform, and midnight looks like dusk |
| L11 | Every aimed light has the same 45 degree half angle and downward tilt | `power_lights.rs:1738`, `:879` | No narrow spot, no wide yard flood |
| L12 | A lamp change rebuilds all lamp meshes and respawns every Studio glow. Each road lamp also searches all road pieces | `power_lights.rs:1422`, `:1538` | Cost grows with lamps times roads. Not timed |
| L13 | Drawing stops at 6,000 street lamps, in road order | `power_lights.rs:74`, `:535` | Later roads in a very large network stay without lamps |
| L14 | The light pool system takes 9 parameters; the project limit is 8 | `power_lights.rs:1660` | Split it when it is next changed |

The view has no HDR and no bloom by an earlier decision (LGT-06). This plan keeps that: glow comes from meshes and textures.

## 3. Proposed varieties

"Real" means it asks for a real light. "Field" means it lights the ground through the light field of section 5. "Glow" means it only shines itself. Grid-fed lights follow [island supply](#lamps-show-the-state-of-the-grid). The fixed 35% window level in section 1 describes the existing renderer.

| Light | Look | Size | Colour | Direction | On when | Throws |
|---|---|---|---|---|---|---|
| **Buildings** | | | | | | |
| Door button | Recessed square beside a door | Marker | 3000 K | None | Powered, night | Glow |
| Step strip | Thin line under a concrete stair or ledge | Marker, long | 2700 K | Down | Powered, night | Glow |
| Bulkhead lamp | Caged oval on raw concrete | Small | 3000 K | Off the wall, down | Powered, night | Field |
| Wall washer | Slot at the foot of a wall | Normal | 3500 K | Up, narrow | Powered, until midnight | Field |
| Soffit panel | Flat panel under an overhang | Normal | 4000 K | Down, wide | Powered, night | Field |
| Symbol sign | Glowing symbol, no words | Small to large | By use: flame red, road amber | Off the wall | Powered | Real for public buildings, else glow |
| Rooms | Windows with 3 warm tones and own hours | By window | 2700 to 4000 K | Outward | Powered, by hour | Field, one real light per facade |
| Obstruction light | Red point on stacks and masts over 45 m | Marker | Red | All round | Own battery, night | Glow |
| Warning lamp | Small caged red lamp, as today | Small | Red | All round | Cut off or short | Real |
| **Yards** | | | | | | |
| Gate bollard | As today | Marker | 3000 K | None | Night | Glow |
| Bay marker | Low stud at each truck bay | Marker | Amber, or green when free | Up | Night | Glow |
| Yard mast | Four heads on a trailer, as today | Flood | 4000 K | Down, 60 degrees | Own generator, night | Real |
| High mast | 20 m pole with a ring of heads, large depots | Flood | 4000 K | Down, wide | Powered, night | Real |
| Work beacon | As today | Large | Yellow to blue | Turning | Truck handled | Real |
| **Roads** | | | | | | |
| Path lamp | 4 m post, round head | Small | 2700 K | Down | Powered, night | Field |
| Town lamp | 6 m post, short arm over the road | Normal | 2700 K | Down, along the road | Powered, night | Field, real when near |
| Main road lamp | 8 m post, long arm | Normal | 3000 K | Down, along the road | Powered, night | Field, real when near |
| Motorway lamp | 12 m middle post, two arms | Large | 4000 K | Down, both sides | Powered, night | Field, real when near |
| Junction lamp | Taller and whiter than its street | Large | 4000 K | Down, wide | Powered, night | Real |
| Reflector post | Low post with a bright face | Marker | White, red on the right | At the traffic | Vehicle near, no power needed | Glow |
| Road works lamp | Amber lamp on a barrier | Marker | Amber | At the traffic | While works are open | Glow |
| **Bridges** | | | | | | |
| Rail lamp | Low lamp in the parapet, both sides | Small | 3000 K | Down, inward | Powered, night | Field |
| Pier light | Red or green point over a river | Marker | Red, green | Along the water | Powered, night | Glow |
| **Railways** | | | | | | |
| Block signal | Post with hood and position-coded lamps | Small | Red, yellow, green | At the train | Always, from the signal state | Glow |
| Crossing lamp | Two red lamps in turn, below 3 flashes a second | Small | Red | At the road | Train near | Glow |
| Platform lamp | Low concrete post with a flat head | Normal | 3500 K | Down | Powered, night | Field |
| Yard tower | Lattice tower, 18 m | Flood | 4000 K | Down, wide | Powered, night | Real |
| **Vehicles** | | | | | | |
| Headlights | Lamps, plus a soft cone on the road | Normal | 3500 K, older trucks 2700 K | Forward | Night, engine on | Field cone; real for the selected vehicle |
| Tail and brake lamps | Red, brighter when slowing | Marker | Red | Back | Night | Glow |
| Machine work lamps | Two lamps on the cab roof | Small | 4000 K | At the tool | Working, night | Field |
| Emergency lamps | As today, plus light on the ground | Small | Red, blue | Turning | On a call | Real, nearest 2 |

Signals and crossing lamps must also differ by position or shape, not by colour alone.

### First fixture presets

Proposed dimensions in metres. Keep reusable shape parts, local transforms and stable kind IDs in RON. Size sets defaults for brightness and reach independently of housing dimensions. At distance, a minimum screen size applies only to the glowing point. Keep the pool and power state unchanged.

| Kind | Size | Mount and fixture | Colour | Light |
|---|---|---|---|---|
| door_button | Marker | Recessed square 0.09 x 0.09 x 0.02 | 3000 K | Glow |
| step_strip | Marker | Under-lip strip 0.90 x 0.025 x 0.02 | 2700 K | Glow |
| bulkhead | Small | Caged oval 0.18 x 0.30 x 0.12 | 3000 K | Out and down |
| wall_washer | Normal | Ground slot 0.60 x 0.09 x 0.08 | 3500 K | Narrow upward |
| soffit_panel | Normal | Flush panel 0.60 x 0.30 x 0.05 | 4000 K | Wide downward |
| path | Small | 4 m post, round cap diameter 0.36, depth 0.14 | 2700 K | Down |
| town | Normal | 6 m post, 0.8 m arm, head 0.48 x 0.22 x 0.12 | 2700 K | Along street |
| main_road | Normal | 8 m post, 1.6 m arm, head 0.68 x 0.28 x 0.14 | 3000 K | Along street |
| motorway | Large | 12 m median post, opposing 2.4 m arms, heads 0.85 x 0.36 x 0.16 | 4000 K | Both sides |
| bridge_parapet | Small | Inset 0.32 x 0.10 x 0.06 at 0.75 m above deck | 3000 K | Inward and down |
| bridge_pier | Marker | Hooded point diameter 0.12, depth 0.10 | Red or green | Glow along water |

Reserve Flood for masts in this set. Give powered presets a technology, warm-up time and flicker sensitivity. Studio previews normal supply, brownout, instability and recovery using the same settings. Saving a style stores its nominal appearance without baking in the current outage.

## 4. How to adjust

| Setting | Artist tool, per light | Config, per kind | Player in game | Missing today |
|---|---|---|---|---|
| Size | Yes, 5 sizes | No: a Rust table (`power_lights.rs:671`) | Through the road's lamp style | Move the table to RON |
| Brightness | Yes, 0 to 300% | No | Adjust style | RON per kind; a brightness for each street style |
| Reach | Yes, 25 to 300% | No | No | As brightness |
| Glow | Yes, 0 to 300% | No | No | As brightness |
| Direction | Aim for 3 kinds | No | Adjust style | Up and down tilt; aim for wall lamps |
| Beam angle | No | No | No | Inner and outer angle, 10 to 80 degrees |
| Colour | Yes, any | Street styles only, ignored by the game (F2) | Through the style | Wire it up; kelvin presets in the Studio |
| Rhythm | Steady, pulse, blink, speed, irregularity | No | Reduced motion | Offer flicker, which the game already knows |
| Height | No: fixed at 2.2 m or on the roof | Street styles | Through the style | Height for wall lamps |
| When on | Powered, Running, Warning | Night level per street style | Night hours, strip, restore | "Until midnight" and "someone is near" |
| Spacing | Not used | Per street style | Options, all roads at once | A value per road: the save format has a field for it, but no control sets it |

Players can apply presets in one click. Expand **Adjust style** for colour, brightness, height, arm and aim. Artists also set beam limits, reach and glow.

## 5. Quality upgrades, best value first

| # | Upgrade | Solves | Cost | How to measure |
|---|---|---|---|---|
| Q1 | Fix F1 to F8 | Wrong or missing lamps | Small | Tests for each; two night captures before and after moving the camera |
| Q2 | Better choice: score by strength, distance and being on screen; one light per facade; current holders keep a 25% bonus; fade over 0.3 s | L1 to L4 | Small | On a fixed camera path, count light swaps per second. Target: at least 8 of 24 on street lamps in a town, no jump in brightness over 10% per frame |
| Q3 | Real lamp shapes: post, arm, head at true size, with a minimum size on screen when zoomed out | L5 | Small | Close and far captures of each kind |
| Q4 | **Light field:** one texture of summed lamp light around the camera, 4 cells per tile, redrawn when lamps change. Ground, buildings, trees and trucks read it | L1, L6 to L9, L13 | Medium | Frame time with 0, 500 and 6,000 lamps. Target: under 0.5 ms extra, lamp count free of the 24 limit |
| Q5 | Windows with 3 tones and hours by building use | L10 | Small | Lit window share at 20:00, 00:00 and 04:00 |
| Q6 | Beam angle, tilt and long road-shaped pools | L6, L11 | Small after Q4 | Studio and game captures side by side |
| Q7 | Fire light in the voxel view, through the same pool | Fires that light nothing | Medium | A burning building at night lights its neighbour's wall |
| Q8 | Headlight cones in the light field | Dark roads with traffic | Medium after Q4 | 200 moving trucks at night, frame time before and after |

Rules for Q4: the lamp books stay the only source, so nothing is extracted twice. One system writes the field, and shaders only read it. The real lights stay for shadows and strong lamps near the camera; the field leaves those lamps out, so nothing counts twice. The ground shader already reads a map texture in this way (`ground_material.rs`, ground scar).

## 6. Which roads get lamps

Today every road of gravel or better is lit along its whole length when a grid point is within 96 m. It is free and draws no power.

| | A. As today | B. Light where people are | C. Player places all |
|---|---|---|---|
| Rule | Every better road near the grid | Town streets fully; outside town only junctions, bridges and crossings; the rest dark with reflectors | No lamps until drawn |
| Agency | Remove or restyle afterwards | A good default; each road can be set to none, key points or full | Most control, much clicking |
| Room | No difference between town and country | Lit streets show the town's edge; open land stays dark | Depends on the player |
| Readability | A dark road means no grid, or a strip | A dark town street means a power problem; a dark country road is normal | A dark road may just be forgotten |
| Computer sides | Same rule | Same rule | Needs its own planner |
| Lamps to draw | Most | Fewer | Fewest |

**Chosen by the operator (2026-12-31): B as the starting point, with lamps on country roads where something joins, and every lamp open to change.** Country roads get lamps at junctions and where the drive of a house or other building meets the road. The player can add, remove, move and space out lamps anywhere, and choose how they look: see [the lamp tool in the game](#lamp-tool-in-the-game).

The trade-off of B: a dark road has two meanings, so the road card must say which: "not lit: country road", "dark: no grid within 96 m", "dark: grid down" or "dim: supply short".

| Question | Rule under B |
|---|---|
| Town street | Road piece with a powered building's entrance within 48 m on either side, or between two such pieces less than 100 m apart |
| Which road types | Gravel: path lamps in towns only. Paved and concrete: town and main road lamps. Motorway: lit at junctions, and along its length only in towns. Tracks and dirt: never |
| Spacing | Gravel 40 m, paved 30 m, concrete 28 m, motorway 36 m, as in today's styles. Counted along the whole street, not per piece |
| Side | One side up to 9 m road width, alternating sides above that, middle posts on a motorway. The other side where a drive or entrance is in the way, as today |
| Country road | Dark along its length. One lamp where the drive of a building meets it; junctions as below |
| Junctions | One junction lamp where 3 or more roads meet, 2 on a wide one. The nearest street lamp within half a spacing gives way |
| Bridges | Parapet lamps every 20 m on both sides if either end is lit or the bridge is longer than 60 m. Gone with a fallen deck, as today |
| Level crossings | Always warning lamps, on their own battery; a street lamp too when a grid point is in reach |
| Feed | Nearest live grid point within 96 m, as today. No line means a dark street |
| Power drawn | 100 W per street lamp, 250 W per motorway or junction lamp. 1 km of paved road is 33 lamps, 3.3 kW |
| Shortage | Street lamps dim first, then go off, before homes and works are cut. The player can protect a road |
| Player decides | None, key points or full for a road; every lamp by hand; style; night hours; protected or not |

The load is tiny beside a building, so lamps will not strain a grid. The choice that matters is where the power line runs. The kilowatts still belong on the card, so the rule is honest.

### Lamp tool in the game

The rule above only sets the start. Lamps the player has touched are the player's: the rule never moves or removes them, and a button gives a stretch back to the rule.

| Tool | What it does | Undo |
|---|---|---|
| Add | Click a road edge for one lamp, or drag along it for a row at the chosen gap | Yes |
| Remove | Click a lamp, or drag along a stretch to clear it | Yes |
| Move | Drag a lamp along the road or to the other side | Yes |
| Space out | Drag over a stretch, then a slider from 10 to 80 m; the lamps move while the slider moves | Yes |
| Side | Left, right, both, alternating, or the middle | Yes |
| Look | Choose a style with a picture; set colour, brightness, height, arm and aim for one lamp, a stretch or all roads of a kind | Yes |
| Copy | Take the look of one lamp and paint it on others | Yes |
| Save as my style | Keep a look under a name; it opens in the artist tool too | Not needed |

The tool shows where light will fall at night, also by day, and marks lamps without a power feed. Styles made in the artist tool appear in the same list, so one style file serves both.

**Editing a stretch.** Open Lamps on the road card. Show the road rule, cause of darkness and Add lamps action beside the map. Reuse the road stroke and draw an arrow for left and right. Explain why median placement is disabled where there is no divider. Anchor the first lamp and measure along bends. Show count and coverage while dragging or typing the gap. Keep moved lamps pinned unless the player selects **Include moved lamps**. Preserve deliberate gaps until explicitly filled or reset.

Default to the selection. Show the affected count before a road-class edit. Copy only the look. Preview the lamps and gaps affected by **Restore road rule**. Cancel discards the preview. Apply sends one request to LIGHT-ROADS through construction. Undo restores the whole edit, including prior overrides. Once LIGHT-LOAD is available, show actual kW, protection and the feed condition separately from the preview.

**Play check.** Add a row to a dark country bend, double the gap from 20 to 40 m, move one lamp across the road and remove another. Restyle, respace and reload. Check the pinned lamp and deliberate gap survive. Reset the stretch and undo once to recover both.

### Do lamps draw power

**Yes, a little (operator, 2026-12-31).** 100 W per street lamp, 250 W per motorway or junction lamp. LIGHT-LOAD builds it.

### Lamps show the state of the grid

Operator, 2026-12-31: lamps should be affected by brownouts, islanding and instability, with flicker. The power simulation already gives the share of demand served in each island, shed loads, overloaded lines, trips, recloses, and island splits and merges (`PowerFlowBook`, `PowerEventKind`). Voltage and frequency come with [grid dynamics](plan_grid_dynamics_v1.md): voltage sets how bright lamps are, frequency how steady.

| State of the grid | What lamps do | Read from |
|---|---|---|
| Supplied | Steady, full output | Served share 1 |
| Brownout | Dim and warmer in colour, down to about 30%, with a slow waver | Served share below 1 |
| Deep shortage | Off, before homes are cut | Lamps shed first |
| Cut off with a plant (island) | Follow the island's own supply: one side of town may be bright and the other dim | Served share of the lamp's island |
| Cut off without a plant | Off at once | Island with no supply |
| Island splits or merges | One short dip, then the new level | Split and merge events |
| Line trips, then recloses | Off, then back with a stutter; discharge lamps warm up over some seconds, LED at once | Trip and reclose events |
| Unstable: line overloaded, or supply that keeps jumping, such as wind alone | Uneven flicker, stronger the worse it is | Line loading, change of served share |

Rules: lamps on one feed waver together, so the player can see which area has the trouble; each lamp adds a little of its own. The same state drives windows, yard lights and signs. The road card names the cause. Flicker is a look only and never feeds back into the simulation. Reduced motion holds a steady dimmed level, and the combined effect stays below three flashes per second. LIGHT-LOAD supersedes the cosmetic-only assumption in the [street lamp plan](plan_street_lamps_art_requests_v1.md). LIGHT-ROADS owns placement in simulation. Lamps still need no entities: the power domain adds one load per road. Repair cost stays with D-7.

**Play check.** At night a new player sees a dark street in a lit town. Without help they open the road card, name the cause, run a power line to it, and see the lamps come on within seconds. They do not try to "repair" the dark road between two towns.

**Supply check.** Replay the same split, overload, trip and reclose with a fixed seed. Compare two feeds, one with local generation. Check coherent waver with small repeatable lamp offsets, a single dip per topology event and immediate LED recovery versus discharge warm-up. Repeat with Reduced motion and the camera elsewhere. The power totals must agree across runs. Use served demand for the steady level. Visual flicker never changes watts or the saved style.

## 7. Tickets in build order

`power_lights.rs` holds most of this and is 2,494 lines, so its tickets run one after another. LIGHT-POOL also moves the pool to a file of its own.

| Id | Work | Files | Needs | Accepted when |
|---|---|---|---|---|
| LIGHT-FIX | F1, F2, F3, F7 | `power_lights.rs`, `street_lamps.rs` | None | Lamps are there after moving the camera; styles differ in colour; short supply dims; spacing runs across pieces |
| LIGHT-OPTIONS | F4, F5, F6 | `options_street_lights_ui.rs`, settings save | None | The legend is true, 30 m means 30 m, the choice survives a restart |
| LIGHT-STUDIO | F8, flicker, kelvin presets | `study_preview.py`, `study_plan.py`, `design_lab.py` | None | Every kind the game draws is described as drawn |
| LIGHT-POOL | Q2, L14 | New `lamp_pool.rs`, `power_lights.rs` | LIGHT-FIX | Targets of Q2 met; no system over 8 parameters |
| LIGHT-KINDS | Size and kind table in RON; Q3 shapes | New `assets/configs/lighting/`, new `lamp_mesh.rs` | LIGHT-POOL | A new kind needs no Rust; captures approved |
| LIGHT-BEAM | Beam angle, tilt, wall lamp height and aim | `lamp_pool.rs`, `power_lights.rs`, Studio files | LIGHT-KINDS, LIGHT-STUDIO | Studio and game show the same beam; old packages look the same |
| LIGHT-FIELD | Q4 | New `lamp_field.rs`, ground, site, tree and truck materials | LIGHT-POOL, contract review | Targets of Q4 met |
| LIGHT-WINDOWS | Q5 | `studio_facade.rs`, `pixel_world_site.wgsl` | GPU-SITE-LIGHT | Lit share falls through the night; an outage still darkens all |
| LIGHT-ROADS | Section 6 rule and card text | New rule file in `src/infrastructure/`, `street_lamps.rs`, `road_info_card.rs` | LIGHT-FIX | Section 6 play check, for player and computer towns |
| LIGHT-TOOL | The lamp tool in the game | New `src/gui/hud/lamp_tool.rs`, lamp choices of LIGHT-ROADS | LIGHT-ROADS, LIGHT-KINDS | A player lights a country road, spaces it out and restyles it without help; it is the same after a load |
| LIGHT-LOAD | Load, island supply and recovery | `src/entities/production/power/` | LIGHT-ROADS | Streets dim first, the card shows kW and a split visibly separates feeds |
| LIGHT-RAIL | Signals, crossing and platform lamps | New `rail_lights.rs` | LIGHT-KINDS | A signal turns red behind a passing train and reads without colour |
| LIGHT-FIRE | Q7 | `lamp_pool.rs`, `fire.rs` | LIGHT-POOL | A fire lights the wall beside it |
| LIGHT-VEHICLE | Q8, brake and work lamps | `vehicle_voxel_mesher.rs`, `truck_view.rs`, `lamp_field.rs` | LIGHT-FIELD | Trucks light the road; frame time within target |

## Not verified

- F1 follows from the code; it has not been seen in play. The same holds for popping, uneven gaps and slope cutting.
- No frame time was measured. Costs and targets above are proposals.
- F6 and the "nothing found" rows rest on text searches of `src`.
