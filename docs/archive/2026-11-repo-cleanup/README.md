# 2026-11-30 repo cleanup bundle

Moved here, not deleted. Every move is in [`MOVED_LOG.json`](MOVED_LOG.json) (from → to → reason). Markdown links in kept
and moved docs were rewritten to the new paths.

| Folder | What | Rule used |
|:---|:---|:---|
| `src-dev/` | 702 docs from `src/dev/` | Not linked from AGENTS.md, README, `docs/TESTING.md`, the work board, the plan index status table or `codebase_index_v1.md`, and not named by any `.rs`, `.claude/`, `.cursor/` or `tools/` file. November docs with an open status were kept for triage instead. |
| `src-dev-archive/` | old second archive that lived in `src/dev/archive/` | one archive location only |
| `src-dev-stages/`, `src-dev-fleet_logs/`, `src-dev-wss_hybrid_assessments/` | unreferenced `src/dev/` subfolders | — |
| `root/` | stray repo-root files (2022 notes, 2026-04 reorg script/notes, a saved Cloudflare error page) | unreferenced |
| `utils/` | one-off scripts nothing calls (road/vehicle config tools, flatbuffer loader, tilemap gen basic, icon dump) | unreferenced. `utils/asset_tools` stays: `src/construction/building_catalog.rs` cites its templates as the label source of truth, even though CI runs the `src/utils/asset_tools` copy |
| `development_plan_history.md` | the history half of `src/dev/development_plan_index.md` | index keeps only the status table |

Plans archived with an open status are listed on the work board ([`src/dev/coder_todos_v1.md`](../../../src/dev/coder_todos_v1.md),
"Archived with open tails") so their unfinished work stays visible.

Still in `src/dev/` on purpose: ~110 old docs that Rust/agent files cite by name. Archiving them needs those comments
updated; do it when the code around them is next touched.
