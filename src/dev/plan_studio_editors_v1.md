# PLAN-STUDIO-EDITORS-v1 — kit, material and vehicle editors inside the Studio

Operator, 2026-12-22: add a way to update and modify equipment kits, review the old Artist Studio in full, and bring the material and vehicle editors up to the standard of the new Studio.

Evidence: source reads, focused tests and screenshots of the three new pages. No live game run (OPS-WATCH hold).

## Finding

The old tools are a second application. `app.py` hides the Studio and swaps in tabbed notebooks with their own state, theme and navigation. None of the old tab panels has undo.

## State 2026-12-22

| Editor | In the Studio | What reaches the game | Still open |
|---|---|---|---|
| Kits | **Equipment kits**: parts, ports, outlets, lights, fields, drafts, undo, publish as successor, swap one piece | All published fields | Swapped pair seen in the running game |
| Materials | **Materials**: edit, draw, duplicate, rename, delete, use, undo | `albedo.png`, resized to 128 px. Roughness and metallic are preview only | None |
| Vehicles | **Vehicles**: size, parts, colours, attach points, 8 angles, 7 states, all sheets, drafts, undo, publish | `assets/configs/vehicles/grammar/*.ron`, at the next start | Published change seen in the running game |

Defects found and fixed on the way: every vehicle file had its front at -X, so 3D trucks drove cab last. Loaded trucks lost their load at night. The registry refresh dropped custom profiles. Hand-made pictures could be overwritten. A failed publish blocked its own retry.

Known gaps: cargo bed, wreck pivot, headlights and taillights change the picture. Fire and smoke points wait for damage per vehicle (U-4). A new vehicle family needs a game mapping, so the Studio edits the ten that exist. The Create page's **Vehicle** is still a side-view sketch that no game code reads.

## Direction

1. **One shell.** Kits, materials and vehicles become Studio document types that use its commit, undo, save prompt, project store and preview worker. Old tabs stay reachable until their replacement passes.
2. **Published kits stay immutable** (ART-KIT-CONTRACT, adopted). **Update kit** publishes a successor, shows what changed, lists the instances on the open plan and swaps the ones the artist picks. Placed buildings and saves keep the kit they were built with. Drafts are freely editable.
3. **Edit what the game reads.** The material editor marks each field as *in game* or *Studio preview only*. The vehicle editor edits the grammar RON, which already drives 3D shape and sprite size.
4. **No silent loss.** Every editor has undo and redo, an unsaved prompt, drafts that reopen, atomic writes and a prompt before replacing hand-made art.

## Kit workspace

Layout: parts list on the left, plan and 3D preview in the center, inspector on the right, publish bar below.

- **Parts:** add, duplicate, reorder and remove primitives. Move and size them by handle or number, in metres.
- **Ports, outlets, lights:** add, remove, drag to place, set facing.
- **Kit fields:** height, body and trim finish, families, mount, damage type, workers, power, output, install cost and labour. Simulation fields are grouped apart from looks.
- **Checks:** one live list from `process_kits.validate`, each problem linked to its part. A clearance below a recipe rule needs explicit confirmation.
- **Start from:** an existing kit, a draft or a blank piece.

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

## Design review

- **Player agency.** Players get more distinct plants and vehicles to compare. Trade-off: each new kit adds a build choice, so kits that change simulation numbers need a clear reason to exist.
- **Room in the world.** Footprint, clearance and ports stay visible while shaping a kit. Trade-off: strict clearance limits dense layouts, so an override is allowed but must be explicit.
- **Simulation readability.** Looks and simulation fields are separated, so an artist can see when a change affects play.

**Play check:** publish a taller flare stack as a successor and swap one of two on a refinery. Only the chosen one changes, and the other matches its old look after save and load.

## Order

Closed 2026-12-22: STU-KIT-FIX, STU-KIT-DOC, STU-MAT-SAFE, STU-MAT-EDITOR, STU-VEH-CONTRACT. See the [done log](../../docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md).

| Open | Waits for |
|---|---|
| STU-KIT-WORKSPACE, STU-VEH-EDITOR | One live look, after OPS-WATCH |
| STU-OLD-TABS | Operator's call on the retire rows above |
