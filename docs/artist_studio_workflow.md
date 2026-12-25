# Artist Studio · from a plan to a reviewed package

Run `python tools/mcp/art_pipeline_suite/run.py` from the checkout using the packages in `tools/mcp/requirements.txt`. See the [seven task reviews](artist_studio_task_reviews.md), [production window review](../src/dev/handoff/studio_links_v1.md) and [game asset audit](artist_studio_workflow.md#map-and-bake-contract).

> **Promote to game (standing).** When this work turns up an idea that would improve how the game renders, or how it shows a simulation need or outcome, promote it: open a board card with an engine owner, the contract it attaches to and one play check. When the game needs something that the studio or grammar cannot show or control, such as demand, supply, damage or circulation, bubble it up here. Weigh both directions and record the decision in [task reviews §7](artist_studio_task_reviews.md#7--bring-studio-and-grammar-ideas-into-the-game).

## Start and return to work

**Library → New building** asks for a name and saves an editable project under `assets/staging/artist_studio/Building/<name-id>/project.json`. **New texture** and **New vehicle** have their own folders. **Art requests** on Library lists work filed by agents, debuggers or play notes. Claim a row, then **Handoff** at any status with a note for the next person, or **Close** when the work is done. **Street lamps** previews the same fixture states the game draws: night, flooded, damaged, washed out, fallen, stripped, burnt-out after repair, and relit. Preview punch and restore stay in Studio. **Edit** reopens a design. **Folder** shows the project file. **Exports** opens the packages written for that design. Importing an older recipe creates a new library entry. **Start from a game building → Copy into a new design** starts a design from a game building: its footprint (each 16 m tile becomes 4 × 4 bays) and storeys, linked to that building so the Studio can show its real power draw. Nothing in the game changes. The design opens on the Plan page. Saved designs show the game building they link to and mark the one that is open. **Save copy** branches the current design. Save changes with Ctrl+S. Undo and redo use Ctrl+Z and Ctrl+Y within the current session.

**Create** is the editable design. Pin an image before experimenting, choose Compare to see it beside the new view and Restore pin to bring back its rules. The comparison hides the grid until you switch back to Single view. Pinning is temporary. Save a copy to keep an alternative.

## Building layers

| Step | What you add | What to inspect before moving on |
|---|---|---|
| Plan | Shape: preset, width and length, storeys, wing, setback and manual heights. Entrance & façade: door style and façade rhythm. Brush bar: heights, doors, equipment and use tags. Link to a game building: a read-only link that shows the power the game's grid supplies to it (add or edit game buildings on the Game buildings page) | Actual occupied area, access and scale. A bay is 4 × 4 m. Each floor adds 3 m. Dashed lines show 16 m intervals. Tags tint their cells, equipment shows as icons and the legend lists what the plan holds. Generate new details several times and check that hand edits survive. |
| Materials | Finish, joint layout, relief, wear and surface variation | Choose a saved Texture project to copy the finish. The copy is independent. Check the lit swatch, seams and map channels in the Texture editor. |
| Lighting | Time of day, lit-room percentage and authored lights: Roof lamp, Wall lamp, Floodlight, Beacon and Sign, each with a colour, Steady, Pulse or Blink, 0.1–5 Hz and irregularity, active when powered, running or on a warning | Paint lights on the plan, pick one with Select and step through the operating states at night. Use Blender preview for shadows and light spill. |
| Review & export | Resolution and package | Inspect inactive marks, the actual plan and Blender result. Export saves the design and writes a fresh folder inside its exports directory. |

**Preview state.** Under every building view, **Damage**, **Another placement** and **Operating** change only the preview and are never saved. Damage **Strikes** is how a missile hits in game: click the plan where it lands, pick the warhead (small, medium, large from the game's warhead table), and each 16 m column loses height by its distance from the impact, with the same ragged edge and collapse rule as the game's blast carve. Right click removes the nearest impact; several impacts add up. The four stages (Scarred, Compromised, Collapsed) are the game's fallback pattern when fire or flood damages a building without a strike: the game picks those tiles from the building's world position, so Another placement shows a different pattern. Either way a broken tile turns to jagged rubble, the inner walls it exposes scorch, and equipment and lights on it are lost. Operating uses the simulation's own states: running, idle, paused (output full), brownout and unpowered. Each state sets window light, lamps, the game's red warning lamp, symbolic smoke and steam, and fans. Paused looks like idle, as it does in game. **Pause motion** freezes the animation.

**Plan controls.** Left click adds one storey. Right click removes one down to zero. At least one occupied bay must remain in a design. Use arrow keys and Space or Delete for keyboard editing. Expand plan for dense layouts. Use **Edit shape / save preset** to draw, resize, clear and name an outline. It appears in the shape list. The saved shape contains occupied heights only. Each design embeds its own copy. Changing a preset replaces height edits. Resizing only hides out-of-range edits, so enlarging the grid can restore them.

**Palette.** Choose a tool, then left click an occupied bay. Right click removes that override. Clear suppresses generated equipment. Equipment and use tags are separate layers. Lights are painted on the Lighting step. Place a door on an exposed edge, including an inner courtyard. One entrance always faces the street. The Plan page can mark which street door is primary; otherwise the engine leads with the door nearest the facade centre. An industrial gate in Studio is a design proxy. Check its actual four-bay span before selecting production modules. The generator uses density and a separate detail seed, preserving manual overrides. Use tags feed the game through the catalog row: the export records floor area per tag, and promotion writes each tag's share of floor area into the row's `studio_tags` block, which drives power demand (Utility room), workers (Workshop), output buffer (Storage) and strike resistance (Reinforced) (APS-TAG-SIM).

**Courtyard.** The Courtyard setting on the Plan page chooses what fills every open bay inside the grid, such as the yard of an Open U or Corner L: Ground (the default, nothing drawn, the terrain shows), Grass, Paved, Trees (grass with seeded trees) or Pool (paving around a recessed basin). The Courtyard brushes paint one open bay with a different fill; right click returns it to the setting. Building a bay with the Height brush removes its fill. The export lists the fills under `yard` in `building_bays.json` (seeded by the detail seed) and leaves the key out when everything is Ground. The engine draws these fills as a look only: a pool has no water simulation, nobody swims in it and it does not interact with fire or floods. Open bays that still hold a stale painted feature, tag or light are inactive and stay Ground.

**Lighting.** Sun direction and cast shadows are preview concerns. The engine follows simulation time. The material maps remain independent of sun and power. The exported window, roof lamp and entrance channels retain the same occupancy pattern through an outage. Building outages still have a separate warning lamp in the engine. For a Blender study select Street, Rear or Roof and click Render draft after editing. A previous render is labeled when inputs change. The Blender material value nodes for occupied windows and lamps allow adjustment after import.

**What ships.** A building package includes preview images, a recipe, material maps, `building_bays.json` and three emission masks. For masks, each column is a bay specified by the layout, each row is four times the zero-based floor plus face index (east, south, west, north). The last row stores roof lamps. RGB channels represent windows, lamps and entrance glazing. Powered uses 255, brownout 89 and off 0. These small linear lookup textures are separate from UV material maps. The game currently uses its own window geometry. The Studio layout is a staging artifact pending a module and footprint importer.

## Texture and vehicle projects

For a brick example try four units across, eight courses, 50% stagger, 7% joint and 12 mm relief. Check a 3 × 3 repeat, then switch back to a single tile. Inspect the normal and depth under different lighting. The oblique swatch approximates a parallax offset. The target shader still determines final appearance.

For a vehicle, choose a body, bay count, axles and stripe. Apply a painted steel or bare alloy texture, check the lighting and export the side view. Use the vehicle toolbox to reference existing atlas sheets. The body editor does not generate multi-facing production sheets.

## Specialist tools

Related tools open the relevant existing editor in the same window. Return through **Create** without losing the draft. **Toolboxes** groups kits and assemblies, materials and effects, layout studies, landscape baking, fleet sheets and delivery. These tools work on their own production files. Use [Import Building Study or Import Studio Material](../tools/mcp/blender/addon/README.md) with a staged recipe to work directly on a design in Blender. An optional light collection preserves the existing world and exposure. Hide other rigs when comparing.

## Map and bake contract

| File | Meaning |
|---|---|
| albedo | sRGB base color, no scene lighting |
| normal | OpenGL tangent space, +Y, wraparound height gradients |
| height / depth | White outward / white inward. Complementary 8-bit values. Use the recipe relief in mm for displacement scale. |
| bump | Fine surface variation for a separate detail pass |
| roughness / metallic | Linear scalar inputs to Principled BSDF |
| ao / orm | Local cavity approximation and packed red occlusion, green roughness, blue metallic |

The Blender material wires color, normal, roughness and metallic. Other maps are named, unconnected Non-Color nodes. Connecting every relief source at once exaggerates depth. Use the depth map with a compatible parallax shader or height for displacement. Neither is automatically enabled in game. Production review still requires matching the orthographic camera, light rig, facing, load and state used by the target tile bake.

**Game facts to author against.** A bay is 4 x 4 m, a storey 3 m, a game tile 16 m (4 x 4 bays). A painted stack, vent, tank or transformer has no simulation function by itself; model names do not set power load.
Supply below 95 % reads as short (window light 35 %); shed or unconnected is dark. Real light comes from a camera-near pool of 24 lamps, the nearest two with shadows.
At the 2026-12-16 audit none of the 58 indexed GLBs bound an emissive texture.

## Grammar and pipeline findings

| Area | Current behavior and remaining work |
|---|---|
| Assembly | **Iterate grammar** reads each archetype's strategies and exposes massing, full, roof, facade, slot material and single placement edits. Review changed cells, including both corner faces, before saving. Missing partial replacements now report failure. Detail and age iteration remain deferred in `grammar_iterate.py`. |
| Footprints | The snapshot preview respects stored dimensions and footprint mode. The existing production path in `building_grammar.py` still adds yard tokens inside a rectangular envelope. `assembly.py` still seats a full roof. Design lab and Blender share exposed-face rules for the alternative study mesh. Production needs compatible roof pieces, corner joins, module validation and a bake comparison before adopting those shapes. |
| Architecture | `arch_build_grammar.py` stores DNA and pressure as metadata. Map each field to a measurable placement or tag effect and show which rules actually fired. Keep facade cadence, structural bays and style variation independently editable. |
| Massing | `massing_from_param_frame.py` uses limited hints. The 3 × 3 pilot editor rejects unsupported imports. The main plan editor supports 2–24 bays per side. |
| Materials | The pilot registry and design recipes remain separate. Validate tiling, color spaces and UV density on representative modules. Establish an approved profile ID and texture set before promoting. Check every assigned mesh in the bake. No automatic profile registration occurs. |
| Vehicles | Family selection exposes existing atlas art. A production grammar still needs metric wheelbase, axle clearance, load geometry and consistent facing × load × time-of-day sheets. The new side view tests silhouette and finish only. |
| Landscape | The sample batch remains a sample. Verify the selected preset drives real state images and successful packing before claiming a registered atlas. |
| Blender | Geometry jobs run in an isolated process and require a fresh GLB. The operator waits synchronously. Handoffs resolve repository paths and consume the newest marker once. A future nonblocking job viewer should expose completion and logs. |

Use the normal spec, validator, staging review and promotion process for game assets. The example studies are design references.

## Game buildings page

**Game buildings** (top bar) is where the game's building catalog is read and edited. A *game building* is one file in `assets/configs/buildings`: it sets what the game simulates (footprint in 16 m tiles, storeys, build cost, power drawn and generated, workers, production and roles). A *design* is how a building looks; it links to one game building and never changes it.

1. Pick a row in the catalog list (● marks rows a design links to) or search by name or id.
2. Edit the fields. **What the game makes of it** updates as you type: kind and family, footprint in metres, workers, build time, grid load and generation, and warnings for values the game ignores or flags.
3. **Save to game** asks first and names the changed fields. Fields the building loader does not read are kept. The game reads the catalog at start-up, so restart it to see the change.
4. **New game building** starts from a blank template; **Duplicate selected** copies the row. Both ask for an id, which becomes the file name and catalog id.
5. **New design from this building** starts a design with its footprint and storeys. **Link open design here** points the open design at the row.

**Beams.** Floodlights, beacons and lighthouses have a beam. Aim is in degrees from the street side (0°), clockwise seen from above: 90° is the left side of the plan, 180° the rear, 270° the right. Swivel Fixed holds the aim, Sweep swings across the arc centred on the aim, Rotate turns a full circle at the set rpm. Click the compass to aim.

**Blender preview.** Every light type is built in Blender with its own colour and a real lamp. Floodlights, beacons and lighthouses are spot lights: they light what they hit, cast shadows, and show as shafts in a thin haze. Wall lamps and signs replace the window in their bay. The window follows the **Operating** state under the Studio preview. **Still** renders one frame (about 5 s). **Animated · 3 s loop** renders 24 frames (about a minute) and loops them: lights blink and pulse, beams sweep and turn, the warning lamp flashes, smoke and steam rise and fans spin. Nothing in the preview is saved to the design.

**Review & export → Test in game** lists what the engine can display. The placed building uses authored bays up to 12 storeys, wall albedo, entrances, lamps and window masks. The green reference massing still stops at four floors. Equipment and operating effects remain open; use tags reach the game only through the catalog row written on promotion. A problem can indicate a mismatched catalog footprint or an invalid package.

Choose **Day** (12:00), **Dusk** (17:00, low warm sun before sunset) or **Night** (22:00), then select the building rotation and sun and ambient light level. The slider ranges from 0% to 200%. At 100% the game uses its normal lighting. Changing this setting leaves grid power and lamp supply unchanged. In the Studio game window, press **End** to cycle through the three times, **Page Up** to raise the light level by 10 percentage points or **Page Down** to lower it.

**Run game test** launches the small Studio plot. **Compare day, dusk and night** runs all three in order with the same view. Choose a shot under **Last game run** and click its thumbnail for the full image. Clear **Close view of power states** to include the reference massing and generator sites. Select **Build the game first** after engine changes. Only the first comparison run builds.

Each capture, report and simulation dump stays in its own run folder under `debug_runs/studio_game_test/`, including repeats with the same settings. **Copy engine gap report** copies the selected run. Review lists refused process-equipment bays and compares the exported count with the engine's loaded and skipped counts. Check the reported power states when comparing the supplied and short feeds.

For normal play, run `python -m rust_engine_mcp.studio_promote <study_directory> <catalog_id>` from `tools/mcp/python`. This installs a new package and its construction frontage under `assets/buildings/studio/<catalog_id>/`. The command refuses to overwrite an existing package.
