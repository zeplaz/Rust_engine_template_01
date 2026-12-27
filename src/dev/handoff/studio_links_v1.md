# Studio links, search and old catalogue

Tickets STU-LINKS and STU-CATALOG. Traced 2026-12-24. Direction: [Main Studio and old catalogue](../plan_studio_editors_v1.md#main-studio-and-old-catalogue).

Paths are under `tools/mcp/art_pipeline_suite/`. "open+back ok" = opened and returned in a headless run with writes blocked.
"code" = read only; no Blender, cargo or game was run. The Materials page open was not verified headless (the probe blocked its thumbnail cache write).
Tabs: D Designs, K Equipment kits, M Materials, V Vehicles, L Street lamps, + More.

## 1. Every page, dialog and toolbox entry

### Main Studio
| On screen | File, function | For | In / back | Main button | Tab |
|---|---|---|---|---|---|
| Designs (Library) | design_lab `library` | New, open, search, revisions, art requests | header, lane bar / Resume | open+back ok | D |
| Create: Plan | design_lab `rebuild` | Shape, doors, equipment | header / header | open+back ok | D |
| Role & Game Link | role_workspace `build_role_workspace` | Link a role, forecast | step 2 / Return to Plan | code | D |
| Create: Materials step | design_lab `rebuild` | Surface, walls | step / step | code | D |
| Create: Lighting | design_lab `light_panel` | Place lights | step / step | code | D |
| Review & export | design_lab `review`, `publish_command` | Export, test, publish | top button / steps | code | D |
| Texture and Vehicle flows | design_lab `FLOW` | Texture set; side-view sketch | Designs tiles / header | code | M, V |
| Equipment kits list, kit editor | kit_workspace `KitChooser`, `KitEditor` | Edit, publish kit | header / All kits | open+back ok; publish code | K |
| Materials | material_workspace `open_materials` | Edit, use, find uses | header / none | code | M |
| Vehicles | vehicle_editor `open_vehicles` | Shape, sheets, publish | header / none | open ok; publish code | V |
| Street lamps | design_lab `street_lamps` | Preview states | header, 2 Designs buttons / none | Refresh ok; publishes nothing | L |
| Catalogue admin | game_buildings `GameBuildingsPage` | Edit role rows | header, role page / none | open ok; Save role code | + (D) |
| Toolboxes | design_lab `toolboxes` | List of the 15 old pages | header, lane bar / header | open+back ok | + |
| More, Tools menu | `fit_header`, `build_tools_menu` | Folded items, old pages | header, step rail | code | - |

### Dialogs (all close back to their page; code only)
| Dialog | Function | Opened from | Tab |
|---|---|---|---|
| Equipment library / Edit installed equipment | equipment_library `open_library` | Browse equipment, piece click, forecast | K |
| Wall materials | study_material_editor `open_editor` (second window inside at :333) | Pick a wall | M |
| Shape editor | shape_library `ShapeEditor` | Edit shape / save preset | D |
| Blender preview | blender_preview `BlenderPreview` | Blender preview button | D |
| Game captures, one capture | game_capture_review (:21, :64) | Test in game | D |
| Publish mode, variant, withdraw, recall | design_lab `ask_choice` :1323, :1428 | Publish, revision rows | D |
| Promote building (two prompts) | operations_panel `promote_export` :21 | Review & export | D |
| Name, lot crop, generate, access choices, unsaved prompts | design_lab, `confirm_leave` x3 | various | D |
| New role, discard role | game_buildings :142, :155 | Catalogue admin | + |
| Add material profile | material_library_widget :735 | old Materials | M |

### Old pages. Way in: Toolboxes, Tools menu, Ctrl+K "Go to". Way back: strip Back/Cancel, "< Back to ...", Alt+Left
All 15 toolbox entries open+back ok. Function = the panel class in the file. Dashboard, Param frame and Massing have no pipeline step.
| Entry | File | For | Main button | Tab |
|---|---|---|---|---|
| Browse building kits (tab "Parts") | catalog | Module list, metadata | Save metadata, Reindex: code | K |
| Edit an assembly | assembly_panel* | Grammar building | Generate, Save: code | D |
| Edit variants | variants_panel | Tile variants | Bake selected: code, needs Blender | D |
| Pack a building atlas | atlas_panel | Bake and pack tiles | Run/Pack: code. **Run lod0 batch: dead** | D (+) |
| Browse material profiles | materials_panel, material_library_widget | Old library | Generate: code | M |
| Edit effects | effects_panel, effect_library_widget | Scenario effects | Assign to marker: code | + |
| Edit parameter frames | param_frame_panel | Layout hints | Save frame: code | + |
| Edit massing | voxel_massing_panel | 3D grid export | Export: code | + |
| Build landscapes | landscape_presets_panel | View presets | Validate: code | + |
| Landscape rules | landscape_grammar_panel | View rules | Validate: code; saves nothing | + |
| Landscape states | landscape_states_panel, extract_parity | View states | Validate, Check parity: code | + |
| Pack landscape atlas | atlas_panel | Landscape tiles | as building atlas | + |
| Browse vehicle families | vehicle_families_panel | List, engine status | Refresh: ok on open | V |
| Inspect vehicle sheets | vehicle_workspace_panel | Sheets, promotion checks, tags | Reload: code | V |
| Review jobs & handoffs | dashboard_panel | Reports, Blender handoff | Open, Handoff: code | + |

## 2. Doubled or similar features
| Pair | Keep | What the other has / lacks (proof) |
|---|---|---|
| Materials page / old Materials tab | Page | Old only: category tree, tag filters, preview modes, Generate selected / all / pilots, Open registry (widget :101-:209). Page has undo, rename, delete, find uses (:130, :420). Both write one registry (`material_library.py:148-158`), each with its own unsaved copy. |
| Vehicles page / Families + Workspace | Page | Old only: engine status (families :35-:41), promotion checks and tags (workspace :197); move via STU-VEH-CHECKS. Old cannot edit. |
| Vehicles page / Create "Vehicle" sketch | Page | Sketch is read by no game code (plan, Known gaps). Tile: design_lab :2624. |
| Kits page / Browse building kits | Both | Different data: process kits vs `*.module.json`. Same word "kit": rename old entry "Building parts". |
| Equipment library / Kit chooser | Both | Library places; chooser edits. Library links to chooser ("Edit or update this kit"), not back. |
| Publish… / Promote exported building | Publish… | Both install on Review (`design_lab.py:1319`, `operations_panel.py:104`). Promote asks for a typed row ID. |
| Role & Game Link / Catalogue admin | Both | Link vs edit the row. Links exist both ways except "back to the role step". |
| Wall editor / Materials page | Both | Wall editor paints layers per building; give it "Open in Materials". |
| Designs "Street lamps preview" / tab | Tab | Same call (:2747). Remove the button. |
| Atlas "From variant set" / spine "Bake variants" | Both | Same function (`app.on_bake_variants`). |
| Build landscapes / rules / states | One viewer | All save nothing (plan verdict: merge). |
| Three "atlas" meanings (building, landscape, vehicle sheets) | - | Name them: Building tiles, Landscape tiles, Vehicle sheets. |

## 3. Links

### Wrong or dead now
1. `app.py:164-166` binds Ctrl+1..3 without `add`, replacing the step shortcuts from `design_lab.py:356`. After any old page is opened, Ctrl+1..3 switch hidden lanes instead of Create steps (binding replacement confirmed headless).
2. `app.py:239-241` `_show_section`: Designs/Toolboxes on an old page skip `_finish_landing`. The landing stays open and Cancel never restores (confirmed headless).
3. `design_lab.py:3144` `accept_landing`: "Use effect / preset / vehicle / sheet / atlas output" only write a status line. Only `material_ref` and `changes` do anything. The button promises a change that never happens.
4. `app.py:729` passes the state object as the lane to `next_action_for`; clicking the current step logs a buildings tuple.
5. Go to (Ctrl+K) opens a tab without a landing strip (`app.py:390`); the only way back is the lane bar button.
6. Materials, Vehicles and Lamps have no Back to the page that sent you; `materials(pid)` and `vehicles(family)` keep no origin.
7. `design_lab.py:1190-1221`: Plan -> Role and Materials step -> Materials work, but neither returns to the same bay or wall.
8. `catalog.py:215-334` landscape branch: nothing calls `catalog.set_domain` (dead code).

### To add (all go through one `studio_links.open(lab, kind, id)`; Back returns origin page + selected item)
| From | To | Control text | Item kept |
|---|---|---|---|
| Materials "Find uses" rows | design, kit, vehicle, lamp | row as a button "Open" | material |
| Kit editor finish fields | Materials | "Open material" | kit, part |
| Vehicle part colour | Materials | "Open material" (after STU-PAINT) | vehicle, part |
| Materials use menu | Kit / Vehicle | "Use on kit…", "Use on vehicle…" | material |
| Wall editor, inspector finish | Materials | "Open material" | wall / piece |
| Plan placed piece | Kit editor | "Edit this kit" (today two clicks) | bay, piece |
| Kit editor | Plan | "Show on plan" | first placed instance |
| Role & Game Link | Vehicles | "Open vehicle" (only for a vehicle role) | role |
| Vehicles role panel | Catalogue admin / Designs | "Open role" (after STU-VEH-PARTS) | family |
| Catalogue admin | Role & Game Link | "Back to role step" | role |
| Art request row | page of its kind | "Open" | request |
| Old Materials row | Materials page | "Edit in Materials" | profile |
| Old Families / Workspace | Vehicles page | "Open in Vehicles" | family |
| Old building parts | Kits / Designs | "Back to …" via header | module |
| Every old page | its new tab | header "Part of: <tab>" button | - |

## 4. Buttons calling something that no longer exists
- **Run lod0 batch** plus its batch and phase boxes (`atlas_panel.py:182-206`, `on_lod0` :446). `tile_pipeline.lod0_batch_run` (:216) always returns "retired"; `kit_lod0_batch_runner.py` is gone. Shown on both atlas pages. Remove (plan already says so; a button, not a page).
- Stale text only: `module_viewer/pipeline_runner.py:55` names `Light_keysshotsetup.blend`; the code opens `Tile_iso_rig_v1.blend`.
- Present and fine: `utils/tilemapgen` (Pack runs `cargo run` outside `tools/heavy.ps1`), `utils/keyframe_render.py`, `bevy_preview_worker`, `view_glb.py`, `studio_dash/render_report.py`.

## 5. One search
Reuse: `studio_projects.design_records` + `filter_designs` (all words must match); it is the same rule as the kit and material pages.
| Kind | Source | Result row | Key (kind, id) |
|---|---|---|---|
| Design | `design_records()` | Design · name · status · role | ("design", path) |
| Kit | `study_equipment.library()` pieces; `kit_document.list_drafts()` | Kit / Draft · piece label · family | ("kit", piece_id) / ("kit_draft", path) |
| Material | `MaterialLibrary.ids()`, `fields(pid)` | Material · label · category | ("material", pid) |
| Vehicle | `vehicle_document.families()`, `vehicle_editor.names`; roles file later | Vehicle · name · role | ("vehicle", family) |
| Lamp | `street_lamp_preview.TIERS` x `STATES` (no lamp documents exist) | Lamp · tier · state | ("lamp", "tier/state") |
| Role | `catalog_choices()` | Role · name | ("role", row id) |
UI: header field "Search" (Ctrl+F; Ctrl+K stays "Go to"), list under it grouped by kind, 8 rows per kind. Up/Down move, Enter opens, Esc closes and returns focus. Empty result: "Nothing matches".
Rows open through `studio_links.open`. Do not call `material_library.users` here (it scans the whole tree).

## 6. Look, smallest change first
| Size | Change | Pages |
|---|---|---|
| S | Point `aps_theme._DARK_TOKENS` at the Studio colours (BG #111722, CARD #1c2635, INK #edf3fc, MUTED #aab9cc, ACCENT #70e0c3, WARN #f2b866); recolours every ttk field. Keep light theme; run the contrast audit | all old |
| S | Shared page header: title (20 bold), one-line purpose, "Part of <tab>", Back. Replaces lane/authority chrome and `workflow_intro` | all 15 |
| S | Artist titles: "Param frame" -> Layout hints, "Massing" -> 3D grid, "Parts" -> Building parts, "Dashboard" -> Jobs & reports; drop "lod0", "schema", "witness" text | Parts, Atlas, Param, Massing |
| S | Honest strip buttons: no Apply where nothing returns (item 3.3) | effects, presets, vehicles, atlas |
| M | Hard-coded hex to theme tokens (footprint_canvas 13, atlas_preview 3, landscape_grammar 1; also tk widgets built with no colour) | assembly, atlas, rules |
| M | Visible focus and keyboard reach on canvas lists (catalog thumbnails, material list, footprint) - not checked, audit first | Parts, Materials, Assembly |
| L | Undo/redo. Today only the catalog text box has it (`catalog.py:171`). Needed where saved: metadata form, assembly, variants, parameter frame | 4 pages |
Read-only pages (presets, rules, states, vehicle lists, jobs) need no undo.

## 7. Build order (each piece at most about 200 lines; tests in `tools/mcp/python/tests/`)
`design_lab.py` / `studio_shell.py` are being changed for tabs: start L3-L5 after that lands.
| # | Piece | Files | Test (fails without it) |
|---|---|---|---|
| L1 | Fix 3.1 (one Ctrl+digit dispatcher), 3.2, 3.4 | app.py | test_studio_windows: Ctrl+1 changes step after a tool; Designs button clears the landing |
| L2 | Remove lod0 row (section 4) | atlas_panel.py, pipeline_runner.py | new test_old_pages: no lod0 button |
| L3 | `studio_links.py`: open(kind,id), origin stack, Back button helper | new file | test_studio_navigation: each kind opens and returns to the same item |
| L4 | `studio_search.py` (pure index) | new file | test_studio_search: one hit of each kind from a temp root |
| L5 | `studio_search_box.py` + header hook (few lines in design_lab) | new + design_lab | type, Enter, page open, Esc restores focus |
| L6 | Material uses as structured rows with Open; use-on-kit | new material_links.py, material_workspace.py, material_library.py | used-by row opens kit and returns |
| L7 | Kit, wall, piece and role links | kit_workspace, equipment_library, study_material_editor, role_workspace, game_buildings | link round trips |
| L8 | Vehicle links | vehicle_editor.py (owned by STU-VEH-PARTS/PAINT: after them) | part -> material -> same part |
| C1 | Theme tokens (S row 1) | aps_theme.py | contrast audit passes on the one dark look (STU-THEME, 2026-12-26) |
| C2 | `old_page_header.py` + one call in `_add_scrollable_tab`; artist titles | new, app.py, domain_router.py | every tab has title, purpose, Back, "Part of" |
| C3 | Strip: hide Apply where nothing returns; link buttons on old pages | studio_landing.py, the panels' `land` | test_studio_landing |
| C4 | Hex to tokens, focus rings | footprint_canvas, atlas_preview_panel, landscape_grammar_panel, catalog | focus and token test |
| C5 | Undo, one piece per page (metadata, assembly, variants, layout hints) | each panel + shared `aps_history.py` | edit, undo, equal |

### Waits for the operator (removes a page or a path)
R1 old Materials tab (after its generate/filter features move or are dropped). R2 Families + Workspace (after STU-VEH-CHECKS). R3 Layout hints page. R4 3D grid page (check pilot export users first).
R5 merge the three landscape pages into one. R6 Create "Vehicle" sketch and its Designs tile. R7 "Promote exported building" (Publish covers it). R8 landscape atlas keep/drop, with the drawing decision.

**Carry into STU-CATALOG (from the 2026-12-16 window review).** Catalog: show module coverage before sending to Assembly. Materials: a tiled repeat and lit swatch judge relief better than the colour sphere. Variants: pin the base row beside the draft. Atlas: inspect at sprite size for empty or clipped frames; a pack success says nothing about material coverage.
Dashboard: show report time and input paths. Grammar: label node edges. Landscape atlas: run the batch and check outputs; dispatch does not claim registration.
Sign-off across panels, themes and display scales is still outstanding.
