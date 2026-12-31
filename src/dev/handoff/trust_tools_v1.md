# TRUST-TOOLS: tool arguments to commands, paths and unsafe code

Review only. Method: trust boundary tracing (`rule_deep_review_v1.md`). Nothing was run, built or changed.

## Counts and commands

Run from the repository root.

| What | Command | Result |
|---|---|---|
| MCP tools | `grep -c "@mcp.tool" tools/mcp/python/rust_engine_mcp/server.py` | 43 |
| Unsafe blocks | `grep -rnw unsafe src crates --include=*.rs` | 2: `preview/assembly_worker.rs:434`, `economy/logistics/orders/road_lab/workloads.rs:261` |

Below, `R/` is `tools/mcp/python/rust_engine_mcp/`. `repo` is the repository root.

## Answers to the three questions

1. **Command lines.** No route found by which a tool argument adds a second command or a shell string. Every process call read on these routes passes a list, with no shell. `package` (cargo), `folder` (tilemapgen), `dump` and `label` (charts) each arrive as one argument.
2. **Paths.** Many tools read or write outside staging and assets. Writes outside the repository are reachable (W rows). `promote_staging_module` and `geometry_job_status` are properly checked.
3. **Unsafe.** Both blocks state a condition and hold it on the callers read.

"Allowed folders" means `assets/` including `assets/staging/`. Each tool also writes its own fixed files under `debug_runs/`; those are not listed.

## Confirmed defects (Shown)

None. Nothing was run.

## Hypotheses: writes and moves outside the allowed folders (Traced)

Reach for every row: the MCP client (an agent, or a person through it) supplies the argument, unless the row says CLI. Owner: MCP art toolchain (`coder-mcp`), except W9.

| Id | Where (file:line, symbol) | Claim: argument, check, first use | Reach | Smallest test: value to refuse |
|---|---|---|---|---|
| W1 | `R/server.py:339` `variant_set_patch`; `R/variant_set.py:72` `variant_set_patch` | `variant_set_path`: no root check. The patched document is validated, then written back to the same resolved path | Any file that already parses as a variant set, anywhere | `variant_set_path` = an absolute path outside `repo` |
| W2 | `R/server.py:348` `variant_bake`; `R/variant_set.py:251` `variant_bake`, `tile_pipeline._variant_key` | `variant_set_path`: no root check, written back twice. The row's `variant_key` inside that file (schema asks only for non-empty text) is used as is in the PNG path and in `paths.jobs_root()/f"{job_id}.json"`, written before any name check. `assembly_id` is unchecked too, but `_ensure_assembly_blend` first needs a snapshot with that id | A variant set file the client chose, with an ordinary `assembly_id` that already has a snapshot | file and argument with `variant_key` = `x/../../../outside` |
| W3 | `R/server.py:321`; `R/tile_pipeline.py:227` `assembly_build_run` | `snapshot_path`: no root check. `assembly_id` from the file (no pattern) builds the `.blend` path and `jobs_root()/asm_{id}.json`; `material_authority.write_bake_job` makes parents and writes before `write_status` checks the name | CLI `assembly-build-run` (the MCP tool does not get that far, see B1) | snapshot with `assembly_id` = `x/../../../outside` |
| W4 | `R/server.py:275`; `R/tile_pipeline.py:172` `tile_atlas_pack`; `utils/tilemapgen/src/main.rs` `rename_parser`, `create_tile_map` | `folder`: only checked to be a directory. An atlas PNG is written into it. With `keyframe_rename` (`-pk`), PNG files with certain number prefixes are renamed, and a rename can replace a file | Direct | `folder` = any directory outside `assets/` |
| W5 | `R/tile_pipeline.py:124` `_write_atlas_meta`, `:780` in `tile_batch_run`, `:565` in `tile_keyframe_export` | From the batch file: `atlas.meta_json` is written and `atlas.output_png` is the target of a move that replaces; absolute paths accepted, no root check | CLI `tile-batch-run`; MCP `tile_keyframe_export_tool` (only with `RUST_ENGINE_TILE_KEYFRAME_HEADLESS=1`) | batch with `atlas.output_png` = `../outside.png` |
| W6 | `R/tile_pipeline.py:445` `tile_keyframe_export` | `batch_id` from the file, not validated on this route, names the staging folder that is then created and filled. `tile_batch_run` validates it (pattern), this route does not | MCP `tile_keyframe_export_tool`, same switch as W5 | batch with `batch_id` = `../../outside` |
| W7 | `R/server.py:508`; `R/sim_charts.py:50` `render_charts`; `tools/sim_review/charts_all.py:185` `domain_dir` | `dump`: only checked to be a file. `label`: unchecked, passed as `--label` and used as a folder name under `charts/<domain>/`. `domains` is checked against a fixed set | Direct | `label` = `../../../outside` |
| W8 | `R/server.py:66` `spec_write` and `:96` `geometry_run_job`; `R/blender_runner.py:82` `run_geometry_job`; `tools/mcp/blender/scripts/run_job.py:79` | `spec_write` is safe (`asset_id` pattern). `job_path`: any file. `output.glb`: a path pattern exists only for `module_vehicle`, and it is a prefix, so `..` passes; other operations accept absolute paths. Blender makes parents and writes there | A job file the client chose | job with `output.glb` = `assets/staging/../../outside.glb` |
| W9 | `src/preview/job.rs` `PreviewAssemblyJob::png_path`; `src/preview/assembly_worker.rs:264` `request_screenshot_when_ready` | `output.png` joined to `repo` with no check (absolute wins). Parents are made, the file there is **deleted** (`remove_file`, `:297`), then a screenshot is saved | CLI `preview-assembly --out` (`R/cli.py:1008`, `assembly_preview.write_preview_job`), or a hand-written job file for `bevy_preview_worker`. Owner: preview | job with `output.png` = `../outside.png` |
| W10 | `R/tile_pipeline.py:189` route into `tools/mcp/blender/scripts/ops/tile_keyframe_bake.py`, `tile_ortho_bake.py` | `output.png`, `assembly_blend`, `light_blend` in a job accept absolute paths. PNG written there; the `.blend` files are opened | Batch or job files as in W5 | batch with `render.light_blend` = a path outside `repo` |

## Hypotheses: names that build a path, no escape of a write (Traced)

| Id | Where | Claim | Reach | Smallest test: value to refuse |
|---|---|---|---|---|
| N1 | `R/server.py:153`; `R/library.py:466` `register_module` | `job_id` has no name check (promotion has `_safe_job_id`, this does not). It reads a sidecar outside `modules/`; only fixed index files are written | Direct | `job_id` = `..` |
| N2 | `R/server.py:294`; `R/assembly.py:58` `load_style_pack` | `style_pack` names a `.ron` file read with no name check. `floors` and footprint numbers have no upper limit and size the loops | Direct | `style_pack` = `../x`; `floors` = 1000000000 |
| N3 | `R/server.py:327`; `R/tile_pipeline.py:269` `tile_batch_status` | `batch_id` joined under `assets/staging/tiles`, unchecked; reads `batch_status.json` | No MCP use while B1 stands | `batch_id` = `../../..` |
| N4 | `R/server.py:367`; `R/tile_index.py:211` `register_tile_atlas_from_batch` | `batch_id` unchecked; `meta_json` from the status file and `batch_json` may be anywhere. The later write is guarded by `resolve_under_root` (inside `repo`) | Direct | `batch_id` = `../../..` |
| N5 | `R/server.py:112`, `:268` (GLB); `:185` `validate_report` (`validators/__init__.py` `_resolve`); `:204` preset `path`; `:281` batch; `:333` variant set; `:381` matrix; `:401` effect spec; `:460` arch DNA; `:486` `atlas_meta_brief._resolve_folder` | Read any file or folder the account can read. Parts of the content can appear in the reply or an error | Direct | an absolute path outside `repo` |
| N6 | `R/server.py:523`; `R/sim_charts.py:81` `list_charts` | `domain` unchecked; `..` lists files outside `charts/` | Direct | `domain` = `..` |
| N7 | `R/server.py:204` `preset_id`; `R/arch_build_grammar.py:72` `preset_path` | Name placed in a file name; read only | Direct | `preset_id` = `a/../../x` |

## Arguments that are checked

| Tool | Check | First use after it |
|---|---|---|
| `promote_staging_module` | `R/promote.py:111` `_safe_job_id` refuses empty, `.`, `..`, slashes, colons and absolute names | Target `repo/assets/models/modules/<job_id>` (`promote.py:190`), so it stays inside `assets/`. Sources named in status files are held to `repo` only, by `resolve_under_root`. Links inside staging were not checked (Suspected) |
| `geometry_job_status` | `_status_path` name check and `resolve_under_root` | Reads inside the jobs folder |
| `spec_write` | `asset_id` pattern, enforced by `schemas.validate_asset_spec` | `assets/staging` spec file |
| `effect_promote`, `effect_preview_capture` | `_resolve_spec` uses `resolve_under_root(repo)`; spec validated; `effect_id` has a pattern | Registry and staging folders inside `repo` |
| `variant_agent_request` | Output file name is fixed | `variant_agent_request.json` |
| `validate_cargo_report`, `validate_bevy_report` | None on `package` | One argument after `cargo check -p`; no path or second command |

Tools not listed take no path or name (searches, briefs by table lookup, help, coverage reports). `grammar_eval_sweep_tool` compares `archetype_id` with ids inside the grammar files; it builds no path from it.

## Unsafe blocks

| Id | Where | Condition | Stated | Who guarantees it | Compiled on | Grade and smallest test |
|---|---|---|---|---|---|---|
| U1 | `src/preview/assembly_worker.rs:434` `run_preview_job`, `std::env::set_var` | No other thread reads or writes the environment at the same time (matters off Windows) | Yes, `SAFETY:` comment | The caller. The one caller found, `src/bin/bevy_preview_worker.rs` `main`, calls it before any app or thread of its own. The function is `pub` and safe, so a new caller from a running app or a test would break it | Every platform | Traced, holds today. No argument to refuse; the fix, if wanted, is to set the variable in `main` |
| U2 | `src/economy/logistics/orders/road_lab/workloads.rs:261` `process_peak_bytes`, `GetProcessMemoryInfo` | The buffer matches `PROCESS_MEMORY_COUNTERS` and `size` is its size | Yes, in words, not tagged `SAFETY:` | This function: `#[repr(C)]`, two `u32` and eight `usize`, `size_of` passed; first `usize` is the peak working set; the process handle needs no close | Windows only, and only in test builds (`orders/tests.rs` includes `road_lab`) | Traced, holds. No outside value reaches it |

## Outside the three questions, found on the way

| Id | Where | Claim | Grade | Smallest test |
|---|---|---|---|---|
| B1 | `R/server.py:288` `tile_batch_run`, `:321` `assembly_build_run`, `:327` `tile_batch_status` | Each wrapper has the same name as the function imported from `tile_pipeline` (`server.py:25-29`), so it calls itself and ends in `RecursionError`. The three MCP tools cannot work; the CLI is not affected | Traced | call `tile_batch_status` with any id and expect a JSON reply |

## Proposed order of repair (no change made)

1. One name check (the rule in `_safe_job_id`) for `assembly_id`, `batch_id`, `label`, `domain`, `job_id` in `register_module`, and `style_pack`.
2. One root check (`resolve_under_root`) for every write target: W1, W2, W4, W5, W8, W9, W10. In W9, do it before `remove_file`.
3. Fix B1 only after W3 and W6 are closed, because it opens the MCP route to W3 and W5.

## Not covered

- Nothing run; no row is Shown. Windows and Linux differ in how `name/../` resolves; test on Windows.
- Whether Blender would run scripts stored in an opened `.blend` was not checked (Suspected only; Blender ships with auto-run off).
- CLI arguments that no MCP tool shares, the other Python files that use processes or sockets, and the local preview web server were not traced.
- Reads through links or junctions inside staging were not checked.
