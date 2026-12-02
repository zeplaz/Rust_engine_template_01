# PLAN-WORLD-SCALE-v2 — 400 km² base, 3,000 km² large, 10,000 km² max

| Field | Value |
|:---|:---|
| **Id** | **PLAN-WORLD-SCALE-v2** |
| **Status** | **PROPOSED** 2026-12-01 — targets **revised 12-02** to base 400 / large 3,000 / stretch (max) 10,000 km² (was 500 / 10,000 / 25,000) |
| **Supersedes** | the size table in [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md) §2 (≈ 300 km² baseline) and PH-5; archived `world_map_scale_v1.md` (1024² chunk-authoritative note) |
| **Couples** | [`plan_physics_scale_v1.md`](plan_physics_scale_v1.md) (fields, clock, movers, sleep / attention) · [`plan_air_defense_v1.md`](plan_air_defense_v1.md) (theatre ranges) · [`plan_3d_units_v1.md`](plan_3d_units_v1.md) (instancing) · save I/O (`src/io/save/`) · world gen (`src/terrain/generation/`) |
| **Board** | [`coder_todos_v1.md`](coder_todos_v1.md) §3d — program **#43** (ids **WS-***); lanes / pickup order in board §3.0 · sequence wave **W7** ([`plan_program_sequence_v1.md`](plan_program_sequence_v1.md)) |

## 0. Targets (16 m sim tile; grids aligned to 32-tile chunks and 16×16 water islands)

| Tier | Area | Side | Grid | Tiles | Chunks (32²) |
|:---|:---|:---|:---|:---|:---|
| today | 26–67 km² | 5–8 km | 320²–512² | 0.1–0.26 M | 100–256 |
| **base** | **≈ 400 km²** (398.7) | ≈ 20 km | **1248²** | ≈ 1.6 M | 1,521 |
| **large** | **≈ 3,000 km²** (3,001) | ≈ 55 km | **3424²** | ≈ 11.7 M | 11,449 |
| **stretch (max)** | **≈ 10,000 km²** (9,968) | ≈ 100 km | **6240²** | ≈ 39 M | 38,025 |

10,000 km² is the hard maximum (`MAX_WORLD_GEN_AXIS = 6240`). Stress scenes: `--test bigmap` = base 1248²,
`--test hugemap` = large 3424²; the stretch size is a WS-9 validation run.

Non-square theatres at the same area (e.g. a 100 × 30 km front for the large tier) use the same machinery.

## 1. What breaks at these sizes (from the 2026-12-01 surveys)

A per-tile `f32` array is ≈ 6 MB at base, ≈ 47 MB at large and ≈ 156 MB at the max; the water field alone keeps ≈ 8 of
them (≈ 50 MB / 375 MB / 1.25 GB), plus ground deltas, off-road cost and the dense terrain cache. Base still fits dense;
large and max need paging. So:

| Area | Today | At large / max |
|:---|:---|:---|
| Terrain storage | world gen default `PerTileEntities` (one entity per tile); dense cache | impossible past base (11.7–39 M entities); chunk-authoritative everywhere, paging at large / max |
| Field storage | water, ground deltas, off-road speed, dense terrain cache: whole-map dense `Vec`s | must be sparse / chunked, resident only where active or visited |
| World gen | generates the whole map up front; water seeds after **every** chunk exists | generate chunks lazily on demand from the seed; seed water per chunk |
| Saves | per-domain overlays of whole-map state | chunked save: only touched chunks + deltas from the seed |
| GPU world bake / minimap | one world bake image; GPU water texture coarsens above 1024 tiles; minimap = whole-world raster | virtual texture / clipmap pages near the camera; minimap from a coarse overview pyramid |
| Atmosphere | L0 128² chunks, fixed origin (4,096 tiles max) | **base and large fit** (1248, 3424 ≤ 4,096); only the max (6240) needs world-sized levels |
| Pathfinding / logistics | off-road speed field rebuilt over the whole map; dense Dijkstra floodfill | hierarchical pathfinding (chunk portals / HPA*), per-chunk cost fields built lazily |
| Render precision | world coordinates in tiles / metres from (0,0) | render space is tile units: 6,240 tiles is well inside f32 precision (≈ 0.0005 tile steps), metres ≤ 100 km ≈ 8 mm steps — **floating origin is not needed**; verify there is no camera jitter at the far corner of the max world |
| Sim cost | many systems walk all chunks / all tiles | everything iterates active sets only (physics PH-3 / PH-4 / PH-6) |

The sim tile stays 16 m everywhere it is simulated; far, never-visited land exists only as its seed (and a coarse overview).

## 2. Model

- **Chunk residency** (one authority, `ChunkResidency`): each 32² chunk is `Seed` (never generated — only its seed exists),
  `Overview` (coarse macro data only: height / class / water at 1 sample per 8–16 tiles), `Resident` (full tile data in
  memory), or `Active` (resident + simulated). Promotion by player view, simulated events (fire front, flood wave, convoy
  route, missile impact), and AI activity; demotion with hysteresis and a memory budget; demoted chunks keep deltas only.
- **Lazy world gen**: a chunk is generated deterministically from the world seed + its coordinates when first needed
  (neighbour-consistent: rivers, roads and settlements come from a coarse world plan generated up front at overview res).
- **Deltas, not snapshots**: anything the game changed (terrain deformation, built sites, burnt stands, water different
  from rest state) is stored per chunk as a delta over the generated base; unloading keeps the delta, saves write deltas.
- **Overview layer** for the whole world: coarse height, water, land class, roads, ownership — drives the minimap, far
  terrain rendering, strategic AI and hierarchical pathfinding.
- **No floating origin at these sizes**: render space is tile units and ≤ 6,240 tiles stays precise in f32; WS-6 only
  verifies there is no jitter at the far corner of the max world (add camera-relative rendering only if it shows).

## 3. Slices

| Id | Slice | Size | Deps | Accept |
|:---|:---|:---|:---|:---|
| **WS-0** | **Stress scenes**: `--test bigmap` at **base 1248²** (sizes revised 12-02; was 1408²) (multi-front: dam flood, fire front, 500+ trucks, formations, missile / AD salvos; 2–5k movers) and `--test hugemap` at **large 3424²** (was 6272²) (sparse activity: 3–4 hot spots far apart, camera travel between them); memory + frame + load-time rows in the dump | M | physics PH-0 | **DONE** 12-01 — CLI + extents wired (extents updated 12-02 to 1248² / 3424²); multi-front / paging / memory rows residual |
| **WS-1** | **Chunk-authoritative terrain is the only play mode**: retire `PerTileEntities` in play / world gen; fix every consumer that scans `Tile` entities | M | — | 1248² world gen + play with zero per-tile entities |
| **WS-2** | **Chunk residency + paged field storage**: `ChunkResidency` authority; water, ground deltas, off-road cost, dense terrain cache stored per chunk and allocated only when resident; demote → keep deltas | L | WS-1, physics PH-3 | memory scales with resident chunks, not map area (hugemap 3424² within budget) |
| **WS-3** | **Lazy deterministic world gen** + up-front coarse world plan (rivers, roads, settlements at overview res) | L | WS-2 | a chunk generated late equals the same chunk generated early (hash test); rivers / roads continuous across chunk seams |
| **WS-4** | **Overview layer** (whole-world coarse data) feeding minimap, far terrain, strategic AI | M | WS-3 | minimap and far view of a 3424² world without full-res data |
| **WS-5** | **Chunked saves**: deltas per touched chunk + overview; load pages chunks on demand | M | WS-2 | a hugemap save size proportional to what changed; load time bounded |
| **WS-6** | **Render at scale**: virtual-textured / clipmapped world bake near the camera, GPU water / fire textures paged (the GPU water texture coarsens above 1024 tiles today — all three tiers exceed that); verify no camera jitter at the max world's far corner (floating origin only if it shows) | L | WS-4 | no texture limits on a 6240² world; bake memory bounded; far-corner stills clean |
| **WS-7** | **Hierarchical pathfinding + lazy cost fields**: chunk portal graph over the overview, per-chunk off-road cost built on demand; logistics routes over portals then refined locally | L | WS-2, WS-4 | route queries across a 3424² world (and the 6240² max) in bounded time; no whole-map rebuild |
| **WS-8** | **Atmosphere at the max size only**: base and large fit the existing 4,096-tile L0; for 6240² add world-sized coarse levels + a camera-following fine level | S–M | WS-2 | atmosphere covers the 6240² max world |
| **WS-9** | **Max-size validation**: 6240² (≈ 10,000 km²) world, several fronts, save / load, camera travel end to end | M | WS-2…WS-8 | stretch scene within memory / frame / load targets (set from WS-0 numbers) |

Order: WS-0 → WS-1 → WS-2 → WS-3 → WS-4 → (WS-5, WS-7) → WS-6 → WS-8 → WS-9. Physics PH-0 / PH-1 / PH-2 / PH-3 come first or
alongside (they are prerequisites for active-set iteration); physics PH-5 is replaced by WS-1 / WS-2.

## 4. Rules

One residency authority; every domain reads residency, none invents its own paging. Deterministic generation (same seed +
coordinates ⇒ same chunk). Deltas are the source of truth for what changed. No whole-map dense arrays in play code paths
(a lint / review rule once WS-2 lands).

## 5. Open questions

1. **Simulated vs strategic-only land**: at 3,000–10,000 km², should far regions be simulated at all beyond overview /
   strategic level (abstract fronts and logistics there), with full tile simulation only near activity? (Recommended: yes.)
2. **Tile size**: keep 16 m everywhere (recommended; the overview layer carries the far scale), or allow a coarser
   strategic tile for stretch maps?
3. **Load / travel**: is free camera travel across 100 km expected to stream seamlessly, or are theatres entered region by
   region?
