# PLAN-COMPILE-WARNINGS-v2 — zero lib warnings (honest tidy)

**Opened:** 2026-12-07 · **Closed:** 2026-12-07 · **Board:** coder_todos #24 · **Owner:** `@coder`

**Scan:** `cargo check -p proc_A_dine01 --all-targets --message-format=json-diagnostic-short`  
**Artifacts:** `debug_runs/warnings/warnings_all.json`, `warnings_list.txt`, `summarize.py`  
**Count:** **0 errors / 0 warnings** (was 1 error + 38). P0–P5 executed same day.

Goal: lib `cargo check` / `cargo test --lib` emit **0 warnings** without papering over unfinished work with blanket `allow`. Prefer finish-or-remove; `#[allow(dead_code)]` only with a phase tag + board row.

## Disposition legend

| Tag | Meaning |
|-----|---------|
| **FIX** | Broken / wrong — restore compile or correct call |
| **CLEANUP** | Safe delete / trim unused import / drop noop — no behavior |
| **WIRE** | Symbol is half-finished; finish the production caller |
| **CONTINUE** | Active scaffold; keep + tagged `allow` until lane closes |
| **MIGRATE** | Deprecated API — swap to Bevy 0.20 / glam replacement |
| **VIS** | Visibility mismatch (`private_interfaces`) |

Class A–D (cleanup skill): obsolete → delete · transitional → keep+plan · dormant → document · incomplete → complete.

---

## P0 — unblock compile (do first)

| # | Item | File | Disposition | Action |
|---|------|------|-------------|--------|
| E1 | `cannot find type HookupTuning` | `construction/power_lines/player_hookup.rs:21` | **FIX** | Import is `#[cfg(test)]` only but `player_hookup_action` uses it in lib. Move `use super::hookup::HookupTuning` out of `cfg(test)`. |

Until E1 is fixed, warning inventory under `--all-targets` is incomplete (check stops after lib error).

---

## P1 — mechanical hygiene (same PR, no product risk)

| # | Warning | File | Action |
|---|---------|------|--------|
| H1 | unused imports (×5 groups) | `power_lines/mod.rs`, `grid_e2e_tests.rs` | Trim `pub use` / test imports to what consumers need |
| H2 | unnecessary `mut` | `entities/production/power/trips.rs:172` | Drop `mut` |
| H3 | unused `mode` | `economy/logistics/orders/sim.rs:1081` | `_mode` or use in rail branch |
| H4 | noop `.clone()` on `&RoutePathStore` | `economy/logistics/routes.rs:1336` | Drop `.clone()` |
| H5 | unused test helper `row` | `orders/source_pick.rs:191` | Delete or call from a test |
| H6 | `step_once` never used (`#[cfg(test)]`) | `combat/relax.rs:100` | Delete wrapper or call from a unit test (CONC08 left `step_once_lanes` as the real path) |
| H7 | unused `ABUTMENT_FADE_ROWS` alias | `scenario/dam_flood/author_valley.rs:66` | Delete alias or use it |
| H8 | unused `release_key` | `gui/input_interaction_regression.rs:197` | Delete method or add a regression that uses it |
| H9 | `PauseMenuButtonTier::Stub` never constructed | `gui/pause_menu_bevy.rs:44` | Remove variant + match arms **or** construct for a disabled menu item (prefer remove if no product need) |

Accept: `cargo check -p proc_A_dine01` warning count drops by ~15; no schedule / gameplay change.

---

## P2 — visibility (`private_interfaces`)

| # | Item | File | Action |
|---|------|------|--------|
| V1 | `FireFrustumCullBindGpu` more private than `prepare_fire_frustum_cull_bind_groups` | `render/pipelines/gpu_frustum_cull.rs` | `pub(crate) struct FireFrustumCullBindGpu` **or** keep fn private to the module |
| V2 | `PixelWorldWaterBed` / `Sheet` vs `dump_water_render_section` | `pixel_world/water_gpu.rs` + `sim_run_dump_reporters.rs` | Prefer `pub(crate)` on the dump fn (dump is crate-internal) **or** lift bed/sheet to `pub(crate)` if other crates need them |

No behavior change. Prefer tightening dump visibility over widening GPU types.

---

## P3 — Bevy 0.20 / glam deprecations (**MIGRATE**)

| # | Item | File | Action |
|---|------|------|--------|
| D1 | `seed_minimap_m3_fow_ew_witness` deprecated | `render/api.rs:176` | Stop re-exporting; delete call sites; keep deprecated fn body only if tests still need a named tombstone, else delete |
| D2 | `Mat4::orthographic_rh_gl` | `world_map_vegetation_mesh.rs:1952` | Switch to `glam::camera::rh::proj::opengl::orthographic` (Bevy 0.20 note) |
| D3 | `Mat4::perspective_rh` / `orthographic_rh` | `pipelines/heat_shimmer.rs:282,294` | Switch to `glam::camera::rh::proj::directx::{perspective,orthographic}` |

Accept: zero `deprecated` warnings in lib. Visual parity check: vegetation depth pass + heat shimmer still look correct in play / playcheck.

---

## P4 — dead symbols: classify then finish or remove

Do **not** mass-delete. One decision per row.

### Incomplete / unwired (**WIRE** — prefer finish)

| Symbol | Evidence | Decision |
|--------|----------|----------|
| `flood_damage_dam_powerhouse_system` | Defined, documented, **never scheduled** | **WIRE** into dam / water schedule next to `derate_turbines_from_dam_damage_system`, or delete both flood-integrity path if intentionally abandoned |
| `FireControlMapChrome` fields + `FirePin` / `RangeRing` | Resource is **written**, never **read** by a draw system | **WIRE** a thin map overlay consumer **or** stop populating until UI-fire map chrome lane owns it (`CONTINUE` + tagged allow) |
| `FireAction::RequestWxOverride.enabled` | Variant field unread | Wire into weather override apply **or** drop the field |
| `InfraTerrain.dense` / `water` | SystemParam fields unread | Use in placement scoring **or** drop from the param (ai faction infra) |
| Player / AI power `pub use` churn in `power_lines/mod.rs` | Re-exports for WIP PG-* | After PG-12/14 settle, trim re-exports (P1 H1 may already clear most) |

### Likely obsolete (**CLEANUP** — delete after dep proof)

| Symbol | Why |
|--------|-----|
| `build_construction_sites_overlay_refs` | No callers |
| `build_facility_buffers_overlay_refs` | No callers |
| `scalar_to_domain_overlay_rgb` | No callers (GPU path likely inlined elsewhere) |
| `SMOKE_VOLUME_WGSL` | Only mentioned in a stringy test/load helper name; shader handle unused |
| `ATMOSPHERE_PARTIAL_REGION_BUDGET` | Unused const |
| `seed_stage7_behavioral_sim_session` | Doc says lib proofs use `*_m2_lib_proof` instead |
| `env_flag_default_off` / `env_mirror_enabled` / `env_commit_enabled` | Env gates with no callers |
| `site_terrain_gate_is_stub` / `site_network_gate_is_stub` | Re-exported, never called |
| `draw_poles_for_stage` | Always-true / unused gate |

Route each delete through cleanup skill class **A** only; if a migration tag or board row claims the symbol, upgrade to **CONTINUE** / **WIRE**.

### Active scaffold (**CONTINUE**)

None of the current 38 must stay forever. If a lane (fire map chrome, dam flood powerhouse, stage7) still owns a symbol, tag:

```rust
#[allow(dead_code)] // PLAN-… / board #N — remove when wired
```

and link the board row. Prefer that over silent dead code.

---

## P5 — re-scan + gate

1. `powershell -NoProfile -File tools/heavy.ps1 cargo check -p proc_A_dine01 --all-targets --message-format=json-diagnostic-short`
2. Re-run `python debug_runs/warnings/summarize.py list`
3. Target: **0 warnings, 0 errors** on lib + tests
4. Update [`compile_warnings_registry.md`](compile_warnings_registry.md) with this scan date and “0 warnings”
5. Close board #24 when P0–P4 done (or leave PARTIAL with the CONTINUE allowlist listed explicitly)

Optional later: `cargo clippy -p proc_A_dine01 --all-targets` style batch (non-blocking; see registry § Clippy).

---

## Suggested execution order (single owner)

```text
P0 E1 (compile) → P1 hygiene → P2 visibility → P3 glam/FoW → P4 classify/wire/delete → P5 rescan
```

Estimate: P0–P2 ~1 short session · P3 visual check · P4 needs judgment on fire chrome + dam powerhouse flood (largest product risk).

## Out of scope

- New features beyond wiring the listed unfinished symbols
- Blanketing `#![allow(dead_code)]` at module roots
- Clippy pedantic / nursery
