# Parallel board packets — 2026-11-27

Six OPEN tracks run **in parallel**. Explore fills: [Ref-books PARTIAL gaps](6cdfae78-ada6-4652-bd5b-c1d27d456a11) · [Roads residual scope](0935c5e0-a097-4fa3-805f-6a489f5a487d) · [OCC + dam-flood](3b8ce087-5806-4f11-a25c-060021a81d95).

| # | Track | Owner | Status |
|:---|:---|:---|:---|
| 1 | Fire mission F7/F8 playcheck | operator | checklist ready |
| 2 | Roads residual | coder / operator | scoped (B-4/R-6 mostly done in code) |
| 3 | Dam-flood DF-3 / DF-10 | operator | capture + unblock path ready |
| 4 | Ref-books RND-02 / RND-12 | coder | gap packets ready → next code slices |
| 5 | Small open | coder / designer-mcp | RPC-3-003 **DONE**; rest open |
| 6 | Voxel OCC default-on | operator | **recommend Phased** |

---

## 1. Fire mission F7/F8 playcheck

**Already green (headless):** storm hold/override + RON resume.

```powershell
cargo run -p proc_A_dine01 -- --test sandbox --stay-open
```

| Step | Expect |
|:---|:---|
| F8 Fire Control | domains + New Package |
| F7 targeting | pins; amber hold / orange override |
| Weather hold + Override wx | cost strip; launches with CEP↑ |
| Volley / CONT / save | intents + RON flags |

**Operator notes:** _(empty)_

---

## 2. Roads residual (scoped)

| Item | Owner | Smallest next | Start now? |
|:---|:---|:---|:---|
| Operator line-tool (R-3) | operator | RMB/Esc/G/T/ghosts/materials checklist | **Yes** |
| B-3 + D-7 labour gate | coder | Bill before `apply_bridge_repairs_system` drains queue | Partial (queue free today) |
| B-4 material charge | coder | Add **Labour** to `materials_per_m` (materials already charged) | **Yes** |
| B-5 flood calib | operator | Accept “survive most floods, not full burst” | **Yes** (decision) |
| R-6 cut/fill measure | coder | Dump cut/fill m³ on `GroundDeformOp::Grade` | **Yes** |
| Congestion dump | coder | Dam capture `road_flow.peak_vc` | **Yes** |

**Line-tool checklist:** (1) RMB click=undo / drag=pan (2) Esc×2 (3) G then T (4) stretch Ok/Works/Blocked + Ctrl+Z (5) 2D bridge marks + materials row.

**Parallelism:** operator ∥ B-5 ∥ congestion; coder Labour ≠ D-7 gate same files without one owner.

---

## 3. Dam-flood DF-3 Accept + DF-10

```powershell
python tools/sim_review/playcheck.py --scene dam --view voxel --frame 900 --ticks 1200 --min-secs 90
python tools/sim_review/score_dump.py
cargo run -p proc_A_dine01 -- --test dam --stay-open   # eye stages
```

**DF-3 Accept** = eye + stills vs plan §1 (S0/S2/S4/S6/S7/S8) + matrix water wiring — not code-alone.  
**DF-10 blocked** until S0 gauge + S3–S9 matrix green; then commit `tools/sim_review/expected/baseline_dam_v1.json`. Short ~60s smoke ≠ lock. `--variants all` not in CLI yet.

```text
DF-3 capture Accept: [ ] PASS [ ] FAIL date: ________
DF-10: [ ] BLOCKED [ ] lock baseline_dam_v1.json
```

---

## 4. Ref-books PARTIAL

### RND-02 — next slice: GPU-C.2 veg instance upload + draw
- Keep `frustum_filter_veg_instances`; stop Fine/Med full mesh rebuild; GPU instance buffer + instanced quads.
- Touch: `world_map_vegetation_mesh.rs`, `vegetation_species.rs`, veg shaders.
- **DEFER:** PVS / portals.

### RND-12 — expand indirect (**slice landed 2026-11-28**)
- Cull finalize writes `DispatchIndirectArgs`; expand uses `dispatch_workgroups_indirect` via `FIRE_PARTICLE_INDIRECT_DISPATCH_BUFFER`.
- **Still open:** CPU-compacted particle source + CPU `instance_count` uniform; full GPU emit without pre-compact.
- **DEFER:** meshlets.

---

## 5. Small open

| Item | Status |
|:---|:---|
| RPC-3-003 `RttDiagCameraMode::Standard` | **DONE** |
| RPC-3-001 split `tile_world_fallback.rs` | open (large) |
| APS-GRAM-P3-002 `placement_rule_id` | designer-mcp |
| Warehouse burn 5–8 + PT-6 | art / playtest |

---

## 6. Voxel OCC — decision packet

**Recommend: Phased** (Default stays off until P4 steward + env-wired opt-in play + then Default-on).

| Flag | Default |
|:---|:---|
| `derived_mirror_enabled` / `commit_authority_enabled` | **false** |
| Env `RUST_ENGINE_VOXEL_OCCUPATION_*` | **wired at boot** (`VoxelOccupationConfig::from_env` in strategic plugin) |

```text
Decision: [ ] Yes now [ ] No stay off [x] Phased (recorded 2026-11-30)
OCC-P4 steward: Auto/coder (save proven CQ-07/20/30; Default stays off; env opt-in live) date: 2026-11-30
Next flip to Default-on: after one play session with RUST_ENGINE_VOXEL_OCCUPATION_COMMIT=1 green (no dual-writer / save break).
```
