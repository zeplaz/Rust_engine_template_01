# PLAN-STUDIO-EDITORS-v1 — kit, material and vehicle editors inside the Studio

Operator, 2026-12-22: add a way to update and modify equipment kits, review the old Artist Studio in full, and bring the material and vehicle editors up to the standard of the new Studio.

Evidence: source reads, focused tests and screenshots of the three new pages. No live game run (OPS-WATCH hold).

## Finding

The old tools are a second application. `app.py` hides the Studio and swaps in tabbed notebooks with their own state, theme and navigation. None of the old tab panels has undo.

## State 2026-12-22

| Editor | In the Studio | What reaches the game | Still open |
|---|---|---|---|
| Kits | **Equipment kits**: parts, ports, outlets, lights, fields, drafts, undo, publish as successor, swap one piece | All published fields | Swapped pair seen in the running game |
| Materials | **Materials**: edit, draw, duplicate, rename, delete, use, undo | [3D finish maps, water and reuse](#material-toolbox) | None |
| Vehicles | **Vehicles**: size, parts, colours, attach points, 8 angles, 7 states, all sheets, drafts, undo, publish | `assets/configs/vehicles/grammar/*.ron`, at the next start | Published change seen in the running game |

Defects found and fixed on the way: every vehicle file had its front at -X, so 3D trucks drove cab last. Loaded trucks lost their load at night. The registry refresh dropped custom profiles. Hand-made pictures could be overwritten. A failed publish blocked its own retry.

Known gaps: cargo bed, wreck pivot, headlights and taillights change the picture. Fire and smoke points wait for damage per vehicle (U-4). A new vehicle family needs a game mapping, which the [vehicle workflow](#vehicle-workflow) adds. The Create page's **Vehicle** is still a side-view sketch that no game code reads.

## Direction

1. **One shell.** Kits, materials and vehicles become Studio document types that use its commit, undo, save prompt, project store and preview worker. Old tabs stay reachable until their replacement passes.
2. **Published kits stay immutable** (ART-KIT-CONTRACT, adopted). **Update kit** publishes a successor, shows what changed, lists the instances on the open plan and swaps the ones the artist picks. Placed buildings and saves keep the kit they were built with. Drafts are freely editable.
3. **Edit what the game reads.** The material editor marks each field as *in game* or *Studio preview only*. The vehicle editor edits the grammar RON, which already drives 3D shape and sprite size.
4. **No silent loss.** Every editor has undo and redo, an unsaved prompt, drafts that reopen, atomic writes and a prompt before replacing hand-made art.

**Standing choices (expansion plan, closed 2026-11-24).** Tk stays the Studio shell; no Electron rewrite. The Studio is the authoring tool; Blender and audio tools are optional sinks on the same schemas through `StudioTask` (`rust_engine_mcp/studio_task.py`).
Dashboards are static HTML from JSON. Massing is presentation only and never writes occupation (`DR-VOXEL-OCCUPATION`).
The Blender add-on and headless runs call the same job schemas. Dashboards and Blender status show the grammar rule chain, seed and material choice.
Parametric frames and grammars come before mandatory backend calls. Instanced massing batches only if column count grows.

## Kit workspace

Layout: parts list on the left, plan and 3D preview in the center, inspector on the right, publish bar below.

- **Parts:** add, duplicate, reorder and remove primitives. Move and size them by handle or number, in metres.
- **Ports, outlets, lights:** add, remove, drag to place, set facing.
- **Kit fields:** height, body and trim finish, families, mount, damage type, workers, power, output, install cost and labour. Simulation fields are grouped apart from looks.
- **Checks:** one live list from `process_kits.validate`, each problem linked to its part. A clearance below a recipe rule needs explicit confirmation.
- **Start from:** an existing kit, a draft or a blank piece.

## Scans and outside programs

**Import scan** on the Materials page takes a scanned sheet (TIFF, 8 or 16 bit, converted to sRGB) and proposes one square per coloured patch. Click a square to drop it, drag to add one. Each square becomes a 512 px repeating material and the sheet becomes a pack: registry rows share `pack`, and IDs run `<pack>_01` onward. The import is one undo step. Searching the pack name lists it.

`albedo.png` stays the single source. **Edit in GIMP** and **Open in Blender** open that file; when either program saves it, the page draws normal and roughness again and adds an undo step. `manifest.json` `follows` holds the digest of the albedo the other maps were made from, which is how an outside edit is seen. Without the Studio open, run `material-follow-edits`.

| Command (`python -m rust_engine_mcp.cli …`) | Does |
|---|---|
| `material-pack-import <scan> <pack>` | Import with the proposed squares, no dialog |
| `material-follow-edits` | Redraw maps after an outside edit |
| `install-art-plugins [gimp] [blender]` | Install the GIMP 3 plug-in and the Blender add-on |

In GIMP, **Filters > Rust Engine** opens a pack as one layer per material and sends changed layers back. In Blender, **Import Texture Pack** in the Rust Engine sidebar adds the materials as assets with 4 m sample planes.

Limits: the seam blend hides hard edges, not a repeating mark. The game reads the albedo at 128 px. Light leaks in a scan stay in the tile.

## Material toolbox

Surface separates the source image from the material type and library group. A scan has a protected picture.
Generated patterns include woven fabric and water ripples. New material can copy any saved material as an
independent starting point. A type can supply suggested roughness and metallic values on request. Custom
types and groups become reusable through the saved profile. A blue fabric can coexist with a water swatch
made from the same picture. Only an explicit assignment changes world water.

Shading edits linear specular intensity and tint, clearcoat and coat roughness, anisotropy and direction
in degrees, normal strength and ambient occlusion. Values other than degrees are 0 to 1. The preview uses
a static light study. Game lighting varies with the weather, camera and time. Existing profiles without
the new keys retain their original 0.15 specular and have no coat, grain, relief or ambient darkening.
The 3D site renderer reads the colour and roughness images, optional normal image and saved profile when
loading packages. A building using a library finish needs a fresh export for the optional wall_finish
field. Per-section and equipment finishes retain their own slots. Signs and unassigned geometry stay matte.

Water shows the global strokes and foam sources. Confirming an assignment replaces that slot for the next
game start. Undo restores the previous file unless another editor changed it. In the 3D view the strokes
profile controls ink contrast, ripple strength, specular tint and intensity, metallic and roughness.
Foam gain comes from the foam profile. The flat view still reads the same pictures without 3D lighting.
Vehicle paint takes the colour only. No control changes collisions, flooding, layout or simulation state.

Review by comparing the lit sphere in daylight and low sun, then applying the same profile to a wall and a
piece. Check that reflections change with the viewing angle while windows, signage and adjoining unassigned
faces keep their original appearance. Inspect moving water at a river bend and on a still lake separately.

### Extracted water layers

Materials → Water → Wave finder & layer motion traces dark and bright peaks independently. Detection scale
affects smoothing. Output thickness affects the PNG, OpenRaster and SVG strokes. Length limits measure the
smoothed polyline in source pixels, with maximum zero meaning unlimited. The long-curve preset lowers both
thresholds and follows weak marks across gaps up to 22 px. Check the overlay for accidental joins and click
to exclude them. The preset preserves length and thickness. On texture_024_01 at minimum 200 px it yields
five waves and three highlights. A small gap and high continuation threshold keep nearby marks separate.

The adjacent motion preview follows enabled curves as you edit. Only selected, nonempty slots are saved.
Use saved masks to adjust motion on the existing pair. Speed is in world tiles per second. Each layer has its own
compass for still water: 0 is right and 90 is down on the picture and on the map. Where water flows, the layer follows
the current at its own speed. Curves bend as they travel, live about five seconds and read another part of the mask each
time, so the tile does not show. `wave_flow.py` previews the shader's `drifting_layer`. The curve compass only chooses which strokes are traced. Strength zero mutes a slot. Repeat sets the span in tiles.
Game layers repeat without cut edges: a stroke cut by one edge bends to meet its nearest partner on the
opposite edge, or runs on into the next tile (`tile_mask`). Exported curves and PNGs keep the scan as traced.
Save game layers publishes grayscale alpha masks and assets/materials/water_layers/layers_v1.json together.
A restart loads the pair into red and green channels, shared by flat and 3D water. Missing masks are silent.
These are visual details. Check that stopping one leaves the other moving without moving the shoreline.

## Round parts

Tyres, road wheels, track belts and gun barrels are rounded in the mesh: 12 sides for a tyre, 8 for the small
ones. Running gear uses its exact size, not the voxel step, so every wheel touches the ground. Both meshers follow one fixture.

## Vehicle workflow

Operator, 2026-12-24: assign vehicle roles easily, bring vehicles, materials and components into one design workflow with clear tabs, pop-ups and layers, and describe how the new vehicle systems fit in.

### How a vehicle works

| Piece | File or owner | What it decides |
|---|---|---|
| Shape | `assets/configs/vehicles/grammar/<family>.ron` | Size, parts, colours, attach points, states. One file per vehicle family |
| Moving parts | `turret`, `barrel` and `implements` in the same file | An implement is a named arm, blade or bucket with a pivot, a rest angle, a range and a parent. A child moves with its parent: boom, stick, bucket. `house` as parent means the turning upper body |
| Role | `assets/configs/vehicles/vehicle_roles.ron` | Which family does which job. Today this is fixed in code in three places |
| Pictures | `vehicle_atlas_catalog.ron` | Optional sprite sheets. Without its own sheets a vehicle is drawn from its shape |
| Work and price | Order simulation, machine data ([machines plan](plan_construction_machines_v1.md)) | Speed, load, rate, cost. The Studio shows these and never edits them |

### Roles

The file lists every role once: `(id: "cargo_light", family: "civ_truck_01", kinds: [truck])`. The game owns the list of roles and the kinds each accepts; the artist changes only `family`.

| Group | Roles |
|---|---|
| Freight | `cargo_light`, `cargo_heavy`, `passenger`, `rail_engine`, `rail_wagon` |
| Army | `unit_armor`, `unit_mechanized`, `unit_artillery`, `unit_air_defense`, `unit_recon`, `unit_engineer` |
| Construction | `machine_dozer`, `machine_excavator`, `machine_loader`, `machine_grader` |

- A role changes looks only. Speed, load and price stay with the simulation, so a swap never changes balance.
- A wrong or missing entry falls back to the built-in family with one warning. The game always starts.
- One family may hold several roles. A family without a role is marked *Not used in the game*.

### The artist's path

1. **Pick or copy** a vehicle on the Vehicles page. A copy gets its own name and file.
2. **Shape** it in the parts list. Hull, turret, gun, wheels and implements are rows; children sit under their parents. Each row can be hidden, locked or shown alone.
3. **Paint** it: pick a colour or take it from a material. The game reads vehicle colours, not vehicle textures, and the page says so.
4. **Pose** it: sliders for turret, gun and each implement, held to its range. Poses are for looking only.
5. **Give it a role.** The page shows which roles fit, who holds each now and the two side by side.
6. **Check and publish.** One list of checks for shape, sheets and role. Publishing the vehicle and the role is one step, with undo until then.

### One workspace

- **Tabs.** The header has one tab each for Designs, Equipment kits, Materials, Vehicles and Street lamps, in that order. A tab with unsaved work has a dot. Less used pages stay under *More*.
- **Pop-ups.** Short choices open next to the control that asked, close with Esc and give the keyboard back. Anything longer is a page or a side panel, never a window on a window.
- **Layers.** Kits, vehicles and the building plan use the same layer list with show, lock and show alone. Hidden is a view setting: it is never saved into the work and never published.
- **Links.** A material shows which walls, kits and vehicles use it. A kit or vehicle part opens its material, and Back returns to the same part.

### Main Studio and old catalogue

- **Every thing has one page.** A design, kit, material, vehicle, lamp or sheet opens on one page only. Every other place that names it links there and Back returns.
- **Similar features sit together.** Finishes, wall sections and texture checks belong to Materials; parts, sheets, checks and roles to Vehicles; parts, ports and starters to Equipment kits; variants, revisions and menu placement to Designs.
- **The old catalogue follows.** Each old page is either brought into its new tab, or restyled and linked from there with its name, purpose and way back. No page is a dead end, and no page offers a step that no longer works.
- **Search finds all.** One search over designs, kits, materials, vehicles and lamps opens the right page.
- Every page, link, doubled feature and build step is in the [link map](handoff/studio_links_v1.md).
- Old pages are taken out only after the operator approves the [old tab review](#old-tab-review).

### Flow on every tab

Each tab follows the same five steps, so an artist learns it once: **pick → edit → check → publish → see it in the game**.

| Tab | Main job | Goal from an open tab |
|---|---|---|
| Designs | Change a building and publish it | Reopen the last design in 1 step |
| Equipment kits | Update a kit and swap it on the open plan | Publish and swap in 4 steps |
| Materials | Change a finish and use it on a wall, kit or vehicle | Edit and use in 3 steps |
| Vehicles | Reshape a vehicle and give it a role | Copy, role and publish in 5 steps, plus the edits |
| Street lamps | Paint or publish a lamp | Publish in 2 steps |

- A step is one click or one key press on a named control. Tests count them through the real page.
- The next useful action is the one highlighted button. A disabled button says why.
- A tab opens within 0.3 s and an edit shows within 0.1 s on this machine. Slower work runs in the background with a visible state.

### From Studio to game

1. **One check, two sides.** The Studio checks before it writes; the game's own loader checks the same file. A test runs every published kind of file through both and compares the verdict: building, kit, material, vehicle, role, lamp.
2. **Safe write.** Files go to a temporary place, are read back and are then moved in one step. A failed publish leaves the old version working.
3. **No waste.** Publishing writes only what changed. The game loads each file once and does not redo work for unchanged ones.
4. **Quick look.** *Test in game* opens the test plot with the published piece. Today a vehicle or material needs a restart; live loading waits for CSP-LIVE.
5. **Measured.** The check reports, for each kind: files written, bytes, publish time, load time and the first reader in the game. A file nobody reads is listed as a fault.

### Design review of this step

- **Player agency.** More distinct vehicles at no balance cost. Trade-off: artists cannot tune speed here, so a request for that goes to the simulation.
- **Room in the world.** True size in metres beside a truck and a parking bay is shown before a role is given, because a vehicle that is too large blocks yards. Trade-off: large vehicles get a warning, not a refusal.
- **Simulation readability.** A player must still tell a loader from a tank at normal zoom, so the role step compares outlines at game size.
- **Play check.** Copy the civilian truck, make it longer, repaint it from a material, give it `cargo_light` and restart. New trucks use it, and old saves load.

### Pieces

| Id | Piece | Needs |
|---|---|---|
| STU-ROLE-GAME | The game reads the role file | — |
| STU-ROLE-EDIT | Role document and role panel | — |
| STU-LAYERS | Shared layer list, first used in Equipment kits | — |
| STU-NAV | Header tabs, unsaved dots, pop-up rules | — |
| STU-VEH-CHECKS | Promotion checks and tags move to the Vehicles page | — |
| STU-VEH-PARTS | Parts tree with implements, pose sliders, role and check panels, copy a vehicle | MACH-ART and the pieces above |
| STU-PAINT | Take a colour from a material; show where a material is used | STU-VEH-PARTS |
| STU-LINKS | Links between related pages, one search, Back everywhere | STU-NAV, STU-VEH-PARTS |
| STU-CATALOG | Old catalogue pages brought in or restyled and linked | STU-LINKS |
| STU-PLAN-LAYERS | The layer list on the building plan | STU-LAYERS, STU-NAV |
| STU-EXPORT | Trace and time every published file into the game; test both checks together | — |
| STU-FLOW | Count steps and times on every tab, then remove the slow ones | STU-NAV |

**Carried from the vehicle refine plan.** Reuse shipped art before new art (`civ_truck_01`, `ural_01`, `bus_01`). Final vehicle art is never AI generated; bakes are seeded. The game reads promoted files only and Studio never writes simulation state.
Still open: sheet inspection (VPART-2D), the checks page (STU-VEH-CHECKS) and FB-8 (Studio preview of one door, bay, worker path and truck; waits for FB-6).
Studio stays the authoring tool; Blender only to re-export keyframes (`utils/Light_keysshotsetup.blend` is recovery input, not a ship mesh). Out of scope: replacing the logistics simulation, skeletal truck animation.
`assets/data/trucks.dat` and `assets/configs/vehicles/civ_truck_template.json` (typed as a bus) were listed as stale; no verdict yet.

## Old tab review

Traced 2026-12-22 by reading each tab's writers and the Rust loaders. Nothing was removed. **Verdicts that retire something wait for the operator.**

| Old tab | Writes | Game reads it | Studio replacement | Verdict |
|---|---|---|---|---|
| Browse material profiles | Profile registry, maps | Albedo maps | Materials page | Retire |
| Browse vehicle families, Inspect vehicle sheets | Nothing | n/a | Vehicles page shows every sheet. The promotion checks and tag list are only here | Move the checks, then retire |
| Browse building kits (Parts) | `*.module.json`, `_module_index.ron` | Index, at start | None for modules | Keep |
| Edit an assembly | `assets/staging/assemblies/` | No. Only the preview program reads its temporary copy | Whole buildings only | Keep for tile baking |
| Edit variants | `assets/staging/variants/`, tile PNGs | No. PNGs count only after the atlas step | Publish as variant, no sprite bake | Keep for tile baking |
| Pack a building atlas | Tile atlas, `_tile_atlas_index.ron` | Index, at start, after **Run tile batch** only | None | Keep. **Run lod0 batch** calls a program that no longer exists: remove the button |
| Edit effects | `assets/scenarios/triggers/*.trigger.ron` | When a scenario names it | None | Keep |
| Edit parameter frames | `tools/mcp/jobs/param_frames/` | No | Plan covers layout | Retire. No saved frames exist on this machine |
| Edit massing | `debug_runs/studio_dash/massing_preview.json` | Debug builds, opt-in | **Test in game** writes its own | Retire after its pilot export is checked for users |
| Build landscapes, Landscape rules, Landscape states | Nothing | The preset files they show, yes | None | Merge into one viewer |
| Pack landscape atlas | `_landscape_atlas_index.ron` | Loaded, but its drawing is switched off (`flat_landscape_stamps`) | None | Keep until the drawing decision |
| Review jobs & handoffs | Reports, Blender handoff marker | No | Review & export has reports, no job list | Keep as a link |

Also fixed: effect marker names with a dot passed the Studio and were refused by the game. Landscape rules claimed to save.

Not checked: whether anything outside this repository reads these files.

## Page and catalogue standard

Added by the design pass of 2026-12-26. Cards point here instead of repeating it. A page or entry that misses a line is fixed or gets a card.

### Every Studio page

| Part | Rule |
|---|---|
| Header | Title, one line of purpose, the tab it belongs to, Back. The same place on every page. |
| Next action | One highlighted button: the next useful step. The accent colour is used for that button and for keyboard focus, nothing else. |
| Other actions | Plain buttons. A disabled one says why, in words, without hovering. |
| State | Unsaved, saved, published and refused are told apart by a word or a shape as well as a colour. A refusal names the item and stays until dismissed. |
| Preview | The piece is shown at game size beside a truck before it is published, and what was changed is shown before it is applied. |
| Undo | Undo and Redo on every page that edits. Leaving a page with a draft names the draft and offers to keep it. |
| Words | Plain names, metric units, no codes or file names in labels. A code may appear in a tooltip. |
| Reach | Every control by keyboard, with a visible focus ring, in the order it is read. |
| Size | Usable at 1280 × 720 with 150 percent text: nothing clipped, nothing that needs sideways scrolling. |
| Look | One dark look (STU-THEME). Body text 4.5 to 1 against its background, large text and outlines 3 to 1. |
| Speed | Opens in 0.3 s, an edit shows in 0.1 s; slower work runs in the background with a visible state. |

### Every catalogue entry

This holds in the Studio and in the game's build library.

| Part | Rule |
|---|---|
| Picture | Drawn from the real piece at the size the player will see it, not a symbol. Two entries must not look alike at that size. |
| Name | What a player would call it. One name per piece across Studio, build library and info card. |
| What it takes | Cost, footprint in tiles and metres, the side its door or road tie is on, power and workers. |
| What it gives | Outputs with units per day, or the service it provides. |
| Why not | A disabled entry says the one thing that is missing: research, material, space or a required neighbour. |
| Where it came from | The revision, and whether it is shipped or made in the Studio. |
| Empty filters | A filter or tab with no data behind it is not shown. |

### Library widgets shared with the game

Added 2026-12-26 with PROD-MODEL. The Studio is where a model and its fit are made, so its Vehicles page uses the same parts the game's run picker shows. Their full table is in the [play UI plan](plan_play_ui_polish_v1.md#4-production-and-library-widgets).

| Widget | In the Studio | Rule |
|---|---|---|
| Library card | Vehicle, kit, material and design lists; search results | The same card as the game's build library: picture at game size, one name, what it takes. |
| Model entry | Vehicles page, publish summary | Shows the model as the run picker will: picture, fit chips, the stream it belongs to. Publishing a model without a stream is refused with that reason. |
| Fit chips | Vehicles page, part editor | One chip per upgrade part. Adding or removing a part updates the chips and the outline preview together. The word is "fit" and "upgrade parts"; "kit" means building process equipment only. |
| Used by | Vehicle and kit pages | A line naming where the piece is used: which roles, and once runs exist, that the game can order it. |

Publishing a vehicle writes the model and its fit to the library in one step, so the game never sees a model without its fit.

## Design review

- **Player agency.** Players get more distinct plants and vehicles to compare. Trade-off: each new kit adds a build choice, so kits that change simulation numbers need a clear reason to exist.
- **Room in the world.** Footprint, clearance and ports stay visible while shaping a kit. Trade-off: strict clearance limits dense layouts, so an override is allowed but must be explicit.
- **Simulation readability.** Looks and simulation fields are separated, so an artist can see when a change affects play.

**Play check:** publish a taller flare stack as a successor and swap one of two on a refinery. Only the chosen one changes, and the other matches its old look after save and load.

## Order

Closed 2026-12-22: STU-KIT-FIX, STU-KIT-DOC, STU-MAT-SAFE, STU-MAT-EDITOR, STU-VEH-CONTRACT. See the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

| Open | Waits for |
|---|---|
| STUDIO-LOOK | One live look; items 11 and 13 cover the kit and vehicle pages |
| STU-OLD-TABS | Operator's call on the retire rows above |
