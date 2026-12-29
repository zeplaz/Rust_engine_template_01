# Artist Studio → game building parity | 17 December 2026

P0 alongside Studio Plan and Materials. Start the game reader trace immediately. Companion to [authoring](plan_artist_workflow_v2.md), [PAR](plan_engine_studio_parity_v1.md), [SEI](plan_studio_engine_ingest_v1.md) and [PK](plan_studio_process_kits_v1.md). Read-only trace against a moving master. Construction and render files contain concurrent edits. Recheck after integration. No schema or simulation change approved here.

## Where the layout loses authority

The catalog can already represent holes. The constraint is which path creates the definition and how much spatial detail survives conversion. Preserve the existing site identity and commit path. Treat BuildingSpec as a name for a resolved view of existing package, definition and pinned profile data. A second mutable building model would let the two editors drift again.

| Surface | Current evidence | Required bridge and observable failure |
|---|---|---|
| Draft → package | tools/mcp/python/rust_engine_mcp/studio_promote.py checks artist_bays_v1, yard overlaps, frontage and light masks. | Distinguish editable lot, occupied bays, reserved open areas and playable tile mask. An enlarged empty margin must leave cost, IDs and doors unchanged. Show the exported origin and padding. |
| Definition | src/construction/building_definitions.rs builds solid rectangles with FootprintMatrix::from_size on one path. read_studio_variant accepts a nonempty binary library.json mask, four bays per tile per axis, 4,096 bays in total and no limit per axis, known base catalog ID. It clones the base and scales cost and duration by occupied tile count. | Trace the variant writer and its actual registration before promising end-to-end support. No base_catalog_id match found in tracked Python tools by git grep. Round-trip a concave variant. Reject mismatches with the offending coordinates. Never silently replace holes with the bounding box. |
| Placement | src/construction/build_commit.rs queues CommitConstructionSiteEvent with FootprintTiles, catalog ID and optional CommittedPlacementSnapshot. This helper initializes package_revision to zero. | Trace the downstream revision resolver and all AI/scenario callers. Compare committed cells, access, grid and path reservations against preview, demolition, undo and reload. Keep the single execute funnel. |
| Pose | src/render/pixel_world/studio_package.rs local_point mirrors X, then turns around the padded footprint and scales bays by 0.25. fits compares rounded dimensions. | Orbit is transient. Physical placement uses quarter turns until rasterization is approved. Transform area corners, directions and ports once. Test asymmetric partial tiles separately from exact-size variants. |
| Equipment | EquipmentKitBook resolves RON kit data. StudioPackage::resolve_equipment checks pieces and bounds. PlacedPiece carries material. Outlet prefixes include piece ID and coordinates. | Verify rotated multibay exclusion, mounts, keep-outs, finish IDs and outlets in both tools. Display invalid placements before export. Coordinate keys change on move, so preserve instance identity separately before supporting persistent refits. |
| Damage | src/render/pixel_world/studio_facade.rs draws a piece only on a surviving origin tile with health fraction ≥0.999. Damage class also selects fallback colour. PK-0 specifies origin-based disappearance. | A partly damaged vessel cannot show progressive states through this branch. First preview the actual rule and test incidents. A staged response requires a PK-0 amendment. Never infer production loss from pixels. |
| Roles | studio_power_consumption, studio_workers_required and studio_output_buffer_cap in building_definitions.rs derive values from inputs including tag shares. | Show actual resolved profile values and deltas beside role selection. Verify whether each variant inherits or recomputes each value. Hide duplicate geometry inputs. Keep drafts editable when a role is incompatible and block only publication to that role. |
| Facade and signs | Promotion validates mask dimensions against layout cell count and max floors. That check cannot demonstrate support for a new opening, decal or sign. | Trace every slot through authoring, promotion, package reader and near/far draw. Mark unsupported slots Studio-only with location and preview. Require an explicit fallback before publishing. |

## Ordered integration

1. **P0, evidence first.** Extend PAR-0 with one disposable asymmetric refinery fixture. Include a fully empty interior tile, a mixed courtyard tile, a primary door, a rotated tank crossing a tile boundary, a second identical tank, a finish, an outlet and a blank margin. Capture source, promotion, catalog, placement and draw coordinates in a test assertion table. Locate the first divergent reader before editing. Protect active staging projects.
2. **P0, authoring independent of runtime changes.** Use the companion workflow plan. Preview the effective game mask, orientation and excluded equipment while editing. Resize must preserve all authored coordinates. Shrink lists clipped objects and offers cancel. Role changes produce a diff, never a generator run. Authoring can proceed while game export remains invalid.
3. **P0, package and definition.** Under PAR-SCHEMA / PAR-PKG reuse the shared loader work. Derive a canonical export extent with explicit lot offset, pad once and prove compatibility with existing saves. Show exact game limits. Audit fixed-size arrays, rotations, placement costs, AI searches, pathfinding, utilities, serialization and render culling before raising 6×6. Keep old definitions readable. Reuse PAR-REV / PAR-PIN for revision and profile rules.
4. **P1, placement and presentation.** After contract adoption, verify player, AI and scenario placement use the same resolved geometry and profile. Validate frontage, reserved space, ports and complete equipment bounds before any mutation. Resolve finish and facade IDs through existing readers. Keep visual state downstream of immutable simulation snapshots. Compare Studio and game on the same fixture, including unavailable assets and zoom transitions.
5. **P1, damage.** Test intact, partially damaged, origin destroyed, non-origin destroyed and repaired under current PK-0. For a new tier policy compare origin health with minimum or area-weighted supporting-tile health. Show the affected area and exact reason in the plant card. Test that changing camera, finish or LOD cannot trigger an incident. Independent part health and production effects need separate simulation ownership and save decisions.
6. **P2, modular refit.** Start with whole authored placement. Later route optional wings and equipment swaps through site_upgrade.rs after stable IDs, revision pinning and migration tests. Preview added and removed reservations, displaced connections, cost and downtime. Reject a blocked upgrade atomically. Preserve unaffected inventories, damage, site identity and links. Roll back by retaining the prior pinned revision and reservation set on failure.

## Decisions for review before changing contracts

| Choice | Recommendation | Trade-off and play check |
|---|---|---|
| Open area vs occupied building | Preserve separate structure, exclusive yard, clearance and access layers in the proposal. Reserve any mixed structural tile conservatively for current placement. Show coarse boundaries. | Sacrifices narrow gaps below tile scale. Walk and build around the courtyard. An open path and permission to build there must be independently distinguishable. |
| Plan vs role | Default to plan-first with optional early role guidance. Keep a gameplay family for economics and services. Allow a reusable unlinked draft. | Invalid plans remain possible while iterating. Switch roles twice and compare deficits without moving a single bay. |
| Equipment damage | Prefer derived visual tiers before independent part simulation. Retain the adopted origin rule until reviewed. | Cheap and save-compatible but coarse. Damage the far end of a tank and compare displayed support cells with the predicted result. |
| Modular vs whole placement | Ship complete plans first. Defer changes to live topology until transactional refit exists. | Players can compare alternatives before commitment. Attempt an extension into a road and verify every existing service remains connected. |

## Operating roles after placement

The [four-layer direction](plan_artist_review_v2.md#building-design-direction) is adopted. Runtime rate equations, health ownership and save migration remain proposals. Keep the site identity stable across role changes. Never store a second editable footprint on the role.

| Boundary | Authoritative input | Failure and recovery |
|---|---|---|
| Plan → placement | One authored shape and transform. Derive structure, occupied cells, clearance, entrances and courtyard access independently. | Highlight the conflicting cells. Reject invalid placement before mutation. A catalog envelope mismatch must identify the affected reader. Never stretch the plan to satisfy it. |
| Role → recipe | The linked family supplies compatible recipes, requirements and allowed alternatives. | Permit incomplete drafts. Show missing requirements and the consequences of changing roles. Changing a live process needs an explicit conversion decision for stock, jobs and reservations. |
| Equipment → capacity | Stable installed part identifiers, port compatibility, support, rated units and required connections. | A disconnected required stage constrains its line. An optional unit affects only dependent recipes. Duplicate machines add capacity only where the recipe permits parallel operation. |
| Operations → player | Existing economy, logistics, power and damage owners publish measured values through immutable views at a common tick. | Show unavailable, idle, limited and offline separately. Pausing freezes measured history. A missing sample never becomes zero. UI actions issue requests to the owning system. |

Compare base role, installed capacity and actual output in matching units and time windows. Never multiply a promoted tag modifier twice. A larger workshop may require additional staff without increasing production. Report the primary constraint and equally limiting stages. Explain when improving one stage will leave another binding. Preserve the last valid site on a rejected refit.

| Player question | Evidence and decision |
|---|---|
| Can this plan support the role? | Show required equipment, ports, access and site constraints before commitment. A draft may stay incomplete. Distinguish an unsupported package from an unfinished plant. |
| What will it cost to operate? | Compare promoted utility load, required workers and per-output buffer against the candidate role. Give each projection its units. Storage increases buffering only. Requiring more workers is a cost unless the recipe explicitly grants throughput. |
| Why is actual output lower? | For each serial stage express supply, staffed machine capacity, usable power and output room in the same recipe batches per tick. The tightest bound limits completion. Reserve shared inputs once through the economy owner. Keep competing lines from claiming the same labour or power. |
| Can I recover without rebuilding? | Let the player inspect an isolated stage, restore a connection, repair or replace a compatible part, then compare expected and observed output. Preserve the site and its inventory. |

First experiment on a disposable refinery: establish an oil-fed, powered baseline. Disconnect the required processing stage, restore it, fill the fuel buffer, then clear it. Compare the displayed limiting stage with delivered fuel at each change. An unavailable optional line may remove its own product only. Retain current PK-0 visual damage semantics until the simulation owner defines equipment health. No throughput inference from painted decoration or camera visibility.

## Multi-sided access and truck service space

**Operator requirement (2026-12-18):** the artist chooses road-facing side(s) and places doors on any exposed face, including recessed courtyard walls. The game must support authentic road-access ties to those doors, either directly or via an authored approach or truck service yard. A door is not itself a road attachment. The artist authors the intended connection geometry, not the world's road topology.

### Current divergence

| Layer | Verified code observation | Required behavior |
|---|---|---|
| Studio model | `study_plan._street_frontage` only accepts face 1 (+Y) at maximum occupied y. `edit_door` accepts other exposed faces but clears their primary flag. | Physical door validity independent of road-facing status; primary road tie and preferred door are separately selectable. |
| Studio span review | `entrance_review` adds free contiguous length on either side; it does not allocate non-overlapping full spans globally. | One deterministic span allocation shared across picking, ghost, preview and export. A blocked span identifies the actual cells. |
| Promotion | `studio_promote.write_frontage` writes cells, one span, dimensions and optional primary; cannot express a service court or edge connection. | Extend the versioned contract only after ART-ACCESS-CONTRACT; old packages keep their legacy interpretation. |
| Game | `DoorLayout::parse` filters face 1 and y+1==depth. `DoorLayout::placed` maps every entrance to one outer edge; `SiteEntrances` uses a shared facing and approximates approach with a span midpoint. | Per-door direction and full approach/connection geometry survive model origin, export padding, rotation and mirror. Resolve usable road ties, never invent doors or silently fall back to another wall. |
| Logistics | `driveway::door_driveway_candidates` and `site_staging::{SiteStagingArea, SiteAccessTrack, DepotYard}` already own access/yard geometry. A depot has bay positions and capacity. | Adapt existing writers (and existing navigation readers), not new roads or decorative trucks. Distinguish site access from a depot-owned storage yard. |

### Example artist layouts

```text
      street / existing or planned connection
      ════════════╤══════════════
                  Tₚ
           ┌──────┴──────┐
           │████ Dₚ ████│
           │████████████│
           │██┌─────┐███│
           │██Dᵥ A  │███│
           │██│ P P │███│
           │██│ ↔ ↔ │███│
           │██└──┬──┘███│
           └─────┼───────┘
                 Tᵥ
         ════════╧════════  service road

  Dₚ pedestrian door       Dᵥ service door
  Tₚ pedestrian road tie   Tᵥ vehicle road tie
  A unloading apron        P parking / waiting bays
  █ structural area        blank = authored open space
```

A single road may connect multiple ties; sides need not all face a road. An artist can mark one tie, several alternatives, or a draft with none. A door can face an internal courtyard with an access route to an entirely different lot edge. An existing road need not touch the facade. Search for valid road contact through the authored or legally buildable approach, subject to the existing corridor owner and traversal constraints. A setback is not an excuse to route through buildings, blocked land or equipment.

| Authoring object | Meaning and validation |
|---|---|
| Door / gate | Exposed wall face, ground span, orientation, style; preferred door optional. Interior/court doors may be perfectly valid without vehicle access. |
| Road tie | Author-selected lot-edge connection, direction and allowed service class. Several alternatives may exist. Actual world connection is resolved by construction/road authority. |
| Approach / apron | Clear, contiguous reserved-open geometry linking door or service endpoint to tie. Validate crossings, width, clearance, slope, obstacles, competing reservations. Distinguish walking access from truck access. |
| Loading / parking zone | Optional shaped service space with usable bays, circulation aisle, manoeuvring clearance and access. A paved material is only appearance. The runtime capacity derives from valid geometry and the adopted service contract. |
| Connectivity verdict | Physically valid but road absent, connected, obstructed, incompatible service, or invalid geometry. Expose cause and alternatives; keep draft editing permissive without misrepresenting installation readiness. |

**Design review:** The artist gains control over frontage, multiple entrances, setbacks and mixed access. Service space takes land that could otherwise hold equipment; do not auto-fill it or force parking into pedestrian courts. The player sees road-tie markers, the reserved route and the reason a tie cannot connect. The game may hold an unconnected but otherwise valid site pending a road; never report service that has not occurred. The access schema and cell-rounding contract were reviewed by Astra and adopted on 2026-12-18 in ART-ACCESS-CONTRACT / ART-CELL-ROUND. Code and combined evidence are pending; actual parking occupancy must use existing logistics ownership.

### Dispatch and integration

Read only the ticket brief, relevant module map rows and named entry points. Use lower-cost workers for the bounded evidence and implementation cards; the A decision is the only new architecture escalation. The integrator serializes parent and child file ownership. Do not treat the broad ART-AUTHOR/ART-PLACE cards as concurrent edit permission.

| Pickup | Ticket | Work / gate |
|---|---|---|
| Now | ART-DOOR-REPRO | Focused Studio regression matrix; no production changes. |
| Now | ART-PARITY-REPORT | Diagnostic fixture and first divergence for actual variant/revision/mask vs report. |
| Now, architecture | ART-ACCESS-CONTRACT | Decide cross-boundary representation and owners once. |
| Bounded | ART-DOOR-UX | Existing physical door interaction, no new road contract; use reproduction results. |
| After contract and UX | ART-ACCESS-STUDIO | Plan tooling, access validation, draft persistence and promotion. |
| After Studio contract writer | ART-ACCESS-READ | Game loader and eight-pose access geometry. |
| Parallel after reader | ART-ACCESS-ROADS / ART-ACCESS-RESERVE | Real corridor/staging connectivity and preview/commit reservations, distinct scopes; coordinate cell-rounding decision. |
| After both | ART-ACCESS-COMPARE | Shared fixture, routes, capacity, blocked alternatives, reload, scored comparison. |

Other existing backlog to dispatch without cloning tickets:

| Priority | Existing ticket | Actionable slice / gate |
|---|---|---|
| P0 independent | PAR-0 | Read-only field-by-field writer/reader inventory; prioritize doors, yard, role, revision, actual capacity and unsupported fields. |
| P0 | ART-AUTHOR / ART-PLACE | Remaining acceptance/verification, preserve Plan, role links, geometry, material and navigation state. Reuse latest evidence; defer child-owned edits. |
| P0 | SEI-1 | Scoped ingest fixes and diagnostics; serialize promotion edits against ART-ACCESS-STUDIO. |
| P0 | ART-CELL-ROUND / ART-WALL-READ | Ready architecture decisions; release implementation slices only after adoption. |
| P1 | PK-5 / PK-2 / PK-9 | Remaining equipment connector/GLB readers, placement/picking and finish parity; trace existing progress first and avoid duplicate LOD/extraction. |
| P1 | SEI-YARD / APS-PROMO-DOOR / BAY-AXES | Existing courtyard/render/legacy entrance evidence; new multi-sided access is not closed by their old test counts. |
| P1 | PK-7 / ART-OPS-LIMIT | Economy and operations owner review, save/reload and runtime service/throughput evidence; don't substitute forecasts for measured output. |
| P1 | PAR-REVDRAW / CAT-9 / PAR-READY | Pinned revisions, transactional refit and final parity gate remain in original waves. |

No new capture until a gameplay change lands and the hold permits it. Reuse one suitable Studio comparison across at most five code changes, then inspect only relevant scores/captures. New tests must compare both intended geometry and observed game connectivity. A valid old package or successful load is not proof of vehicle service.
## Verification record

Read-only commands used here include git status --short, git grep for base_catalog_id and damage, and Select-String on the indexed plans, promotion, variant loader and placement helper. No build or playtest for planning. After code changes run focused tests from the root through powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib studio, then the relevant construction tests and a serialized wrapped Studio scenario per docs/TESTING.md. Record actual test counts, fixture revision, eight orientation comparisons, failed imports, before/after captures and remaining omissions against PAR-READY. No parity claim follows from a successful load alone.

## Fixed-pad modular installation

Deferred until the whole-building queue play check in PLAY-UI-FLOW. Keep revision replacement separate from additive construction. The compact Studio draft is Fuel-refinery-compact-2261d6a5. With the street south, the office sits west of the gate, crude west and products east. Assume wind toward the northeast flare. The clear rectangle [33,57) × [43,59) in local bays is the intended expansion area. Ground paint alone grants no build rights.

1. Publish an explicit expansion mask with the pinned design. Missing mask means no additions. Retain original instance IDs. Persist each addition by site and non-recycled instance ID, immutable kit revision, transform and port bindings. Never derive identity from equipment order.
2. From the plant card compare material cost, estimated haul and build time, and marginal output under current feed and power. A ghost reads a snapshot only. Show occupied bays, clearance, maintenance aisle, flare exclusion, ports and door approaches. Explain the first conflict. Cancel leaves no reservation.
3. Confirm sends one request with site, revision, layout generation and request ID. Construction rechecks the current mask, geometry, reservations, access and port compatibility in its execute path. Serialize against refits. Reject stale, blocked or duplicate work without a second debit, new reservation or changed service. Acquire the reservation and enqueue one works order atomically.
4. Reuse works delivery and cancellation rules. Persist the order, reserved cells, deliveries and progress together. Restore before accepting new requests. Commission once after delivery and construction, then recompute operation capacity. Preserve existing damage, stock, connections and lot bounds. A failed final check leaves the previous plant operating and the order visibly blocked.

Play check. Identify all five landmarks without selection. Preview a hydrocracker at (39,45), then contest the same bays with a second request. Verify one order, truck arrival, save/reload mid-build, unchanged output before commissioning and a single capacity change afterward with adequate inputs. Compare the original footprint and road ties.

## Extent audit

2026-12-19 · ART-TILE-LIMIT · Static review. Remove both axis caps together. Preserve four bays per tile. Check products and shared allocation budgets before expanding masks or meshes. Reject with size and failed budget. Never crop. Profile dense and sparse variants before setting budgets.

| Surface | Evidence and remaining check |
|---|---|
| Authoring | design_lab, shape_library and study_shapes enforce 24 bays. study_plan:971 clips imports. Preserve full dimensions or fail explicitly. |
| Validation | study_export_extent duplicates both caps. building_definitions.rs:974 rejects seven tiles and studio_package.rs:554 rejects 28 bays. Switch together through PAR-PKG. |
| Storage and rotation | building_catalog::FootprintMatrix uses u32 dimensions and Vec cells. No fixed 36-cell mask found in reviewed paths. Verify all four padded rotations in studio_package with a sparse asymmetric mask and door. |
| Placement and cost | building_definitions scales by occupied area. Check overflow and verify holes remain usable and uncharged. |
| AI | ai/faction/mod.rs:490 iterates candidate footprints plus margin. Measure failed searches on crowded land and verify rotated fit. |
| Navigation | road_vehicles_motion reads footprint and staging. Route to the far entrance without crossing occupied cells. |
| Utilities | utility/building_attach.rs:93 emits one rectangle per occupied tile. Check far edge attachment and courtyard exclusion. |
| Saves | save/construction_sites_overlay stores u32 dimensions and swaps axes on odd turns. Round-trip old and enlarged definitions including mask identity. |
| Rendering | pixel_world/layers.rs:344 uses camera GroundCullRect. Pan across chunk edges with origin offscreen and verify visible extremities persist. |
