# Visual test runbook (`--test visual --stay-open`)

Canonical operator command:

```powershell
cargo run -p proc_A_dine01 -- --test visual --stay-open
```

Release profile (closer to ship perf):

```powershell
cargo run -p proc_A_dine01 --release -- --test visual --stay-open
```

Helper script (clears noisy env, enables stall probes):

[`tools/orchestrator/scripts/run_visual_test_clean.ps1`](../../../../tools/orchestrator/scripts/run_visual_test_clean.ps1)

---

## Environment variables — reset for a clean perf run

Unset these in the shell (or use the script). They persist in the terminal session until removed.

| Variable | Effect if left set |
|----------|-------------------|
| `UI_LAYOUT_DEBUG` | Full UI tree dump (~every 60 frames) — very expensive |
| `STAGE5_VERBOSE` | Enables `PERF` verbose path + visual/viewport debug toggles |
| `STAGE5_PER_FRAME_HOOKS` | Per-frame `STAGE5_*` INFO hooks |
| `STAGE5_READINESS_VERBOSE` | Full readiness eval trace every tick |
| `VISUAL_DIAG` | Consolidated visual diagnostics |
| `STREAM_DIAG` | Streaming spine per-frame spam |
| `SIM_VIEW_SYNC_DEBUG` | Map/window hole tracing |
| `VIEWPORT_DEBUG_OVERLAY` | Extra viewport overlay |
| `WORLDGEN_CHROME_DEBUG` | World-gen chrome tracing |
| `STAGE5_FENCE_VERBOSE` | Fence commit verbose |
| `VIEW_RUNTIME_AUDIT` | View runtime audit (use `trace` only when needed) |
| `MINIMAP_GPU_DEBUG` | Minimap compositor debug |
| `TACTICAL_VFX_PROOF` | Locks tactical zoom for VFX proof (not interactive pan/zoom) |
| `PERF_NO_VSYNC` | Disables vsync (changes frame pacing; use only to isolate GPU wait) |

**Debug-only overrides (not ship policy):** see [`plan_visual_perf_production_exec_001_v1.md`](../../../../src/dev/plan_visual_perf_production_exec_001_v1.md). Do **not** set these for normal visual runs:

| Variable | Debug use only |
|----------|----------------|
| `DEV_RASTER_MINIMAP=0` / `RASTER_MINIMAP=0` | Bisect duplicate CPU minimap pass vs GPU compositor (**debug builds only**) |
| `DEV_RASTER_CHUNKS_PER_FRAME` / `RASTER_CHUNKS_PER_FRAME` | Emergency cap while profiling dirty-chunk storm (**debug builds only**; release uses `TileRasterBudget`) |

**Logging:** narrow `RUST_LOG` — avoid `stage5_live_todos=info`, `ui_layout_tree=info`, or global `trace` unless debugging that subsystem.

**CLI flags (same session):** `--test frame` sets `UI_LAYOUT_DEBUG=1` in `main.rs` — do not combine with visual perf runs.

---

## Environment variables — enable only while debugging stalls

| Variable | Use |
|----------|-----|
| `PERF=1` | Frame perf line + attributed buckets (recommended) |
| `STALL=1` | `STALL {label}: Xms` when segment ≥ 5ms |
| `STALL_SPAN_DEBUG=1` | Extra pre-repr checkpoints + 1ms stall lines |
| `RUST_LOG=warn,stall=info,perf=info` | Stall + perf only |

Example:

```powershell
$env:PERF = "1"
$env:STALL = "1"
$env:STALL_SPAN_DEBUG = "1"
$env:RUST_LOG = "warn,stall=info,perf=info"
cargo run -p proc_A_dine01 -- --test visual --stay-open
```

---

## Reading `upd_span` in perf logs

Requires `STALL_SPAN_DEBUG=1` (extra checkpoints) plus `PERF=1`. Legacy `pre_repr=` alone was **misleading**: it measured PreUpdate→map when no mid-Update checkpoints existed.

| `upd_span` field | Segment |
|------------------|---------|
| `preupd` | First → PreUpdate end |
| `pre_map` | Update start → before map camera input |
| `map_cam` | Map camera input → smooth |
| `to_map` | `pre_map` + `map_cam` (legacy total) |
| `map_view` | Map smooth → view authority sync |
| `view_fire` | View sync → fire build profiles |
| `fire_repr` | Fire build → world repr (LOD registry refresh) |
| `repr` | World repr compute |
| `fire_proj` | Fire ProjectGpu |
| `stream_late` | Late Update streaming spine |

If `to_map` is huge but `map_view` / `view_fire` are tiny, cost is in **Update systems before map camera** (UI layout debug, sim, stage5 hooks). If `fire_repr` is huge, inspect LOD registry refresh before `compute_world_representation_frame`.

---

## Perf truth sign-off (GPU terrain P0 / P3-D — authoritative)

Single operator recipe for release baseline **before** GPU program §10 gate. Uses disk witnesses only — no terminal `STALL` / `PERF` spam (`P3-C` quiet demo policy).

### Preconditions

- Release build on a machine with a display (same class as VR16 / PERF acceptance).
- Shell must **not** carry debug env from prior sessions (see reset table above).
- Do **not** set: `PERF`, `STALL`, `STALL_SPAN_DEBUG`, `RASTER_*`, `STAGE5_VERBOSE`, `TERRAIN_CPU_FALLBACK`, or other rows in the reset table.

### One-command repro

Helper (clears env, runs release demo):

```powershell
.\tools\orchestrator\scripts\run_demo_perf_truth.ps1
```

Equivalent manual command:

```powershell
cargo run -p proc_A_dine01 --release -- --test demo --stay-open
```

`--test demo` auto-enables `SIM_ANALYTICS` + quiet terminal + disk flush to `debug_runs/sim_spectrum_analytics_live.json`. It does **not** enable terminal STALL lines.

### Procedure

1. Launch with the command above; enter **Simulation** and hold steady (~60s) — minimal camera movement.
2. Wait for at least one disk flush (default every 5s) or exit after ~60s.
3. Read witnesses **on disk** — do not rely on console `STALL` / `PERF` lines for sign-off.

### Witness files and gates

| File | Field(s) | Pass |
|------|----------|------|
| `debug_runs/sim_spectrum_analytics_live.json` | `last_frame.spine.tile_raster_ms` | `== 0` steady sim |
| same | `last_frame.spine.terrain_authority` | `GpuBake` (release default; CPU dirty-bake → texture until RPC-1-004+) |
| same | `last_frame.perf.terrain_gpu_authoritative` | `true` |
| same | `last_frame.render_schedule.render_and_present_ms` | present; rolling p95 ≤ **16 ms** |
| same | `witness_contract.green` | `true` (P3-B contract paths) |
| same | `program_exit_gate.green` | `true` when ≥30 steady samples |
| same | `program_exit_gate.p95_frame_ms` | ≤ **33 ms** |
| same | `program_exit_gate.p95_render_present_ms` | ≤ **16 ms** |
| `debug_runs/minimap_compositor_live.json` | terrain source / witness body | **now** `world_raster` (CPU dirty-gated bake); **flag ON** after RPC-1-005 can be `gpu_bake` (operator prove = RPC-1-006) |
| `debug_runs/stage5_full_app_live.json` | readiness spine | green |
| `debug_runs/gpu_terrain_p0c_prime_001_live.json` | lib refresh optional | green |

**Triage order (P3-B):** when stalls look confusing, read `last_frame.bottleneck_triage.primary_suspects` — `render_thread_draw_and_present` must rank before `substage_*` when both appear. Prefer `render_schedule.*` + `spine.*` over raw stall checkpoint labels when `stall_checkpoint_mismatch` is true.

### Lib regression (before / after code changes)

```powershell
cargo test -p proc_A_dine01 --lib gpu_p3 gpu_terrain sim_spectrum_analytics::tests -q
```

Refresh lib witnesses (when tests green):

```powershell
cargo test -p proc_A_dine01 --lib gpu_p3b_refresh gpu_p3c_refresh gpu_p0c -q
```

### When sign-off fails

| Symptom | Next step |
|---------|-----------|
| `tile_raster_ms > 0` in release sim | Check `terrain_authority` rollback env; see `gpu_todos_v1.md` P0-C′ |
| High `render_and_present_ms`, zero tile raster | Read `render_schedule` block; optional Tracy (`tracy_integration.md`) |
| Terminal noise during demo | Should not happen — if `STALL` lines appear without `STALL=1`, file a P3-C regression |
| Deep timeline needed | [`tracy_integration.md`](tracy_integration.md) — `cargo run … --features tracy` |

### Related (non-baseline) runs

- **Visual / VFX debug** with stall probes: [`run_visual_test_clean.ps1`](../../../../tools/orchestrator/scripts/run_visual_test_clean.ps1) `-StallDebug`
- Historical attribution notes: [`debug_runs/perf_attribution_60s.md`](../../debug_runs/perf_attribution_60s.md)

---

## Related docs

- [`visual_run_blockers.md`](visual_run_blockers.md)
- [`debug_runs/README.md`](../../../../debug_runs/README.md)
- Operational perf: [`prompts/guides/operational_readiness_vs_infrastructure_perf_v1.md`](../../../../prompts/guides/operational_readiness_vs_infrastructure_perf_v1.md)
