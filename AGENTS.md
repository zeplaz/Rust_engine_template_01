# Agent / authoring notes

This file governs engine work across Codex, Cursor, Claude and OpenCode. Start here, then load only the board ticket and relevant index rows. To locate any subject, grep the [keyword index](src/dev/keyword_index_v1.md) first and open only the anchor it names; do not read whole plans to find something. Older boot, queue, witness and egui instructions are superseded. MCP art validation remains separate.

## Single canonical worktree

**Only:** `<repo>` on branch **`master`**. All work merges into master.
Policy: [`src/dev/single_worktree_policy_v1.md`](src/dev/single_worktree_policy_v1.md).
Scope commits to the intended paths. Leave pushing to the user unless explicitly requested.

## Project

Rust + Bevy **0.20** on master (PLAN-BEVY-020-MIG-v1 **PROGRAM CLOSE**; CI green). UI is Bevy UI (egui is gone). Guide: https://bevy.org/learn/migration-guides/0-19-to-0-20/
Keep the 0.19 migration closed. Use the [handoff](src/dev/handoff/README.md) for context and the [wave directory](src/dev/coder_todos_v1.md#wave-directory) for pickup order. Grid recovery PG-20 comes first. The [program index](src/dev/development_plan_index.md) summarizes plans. Archive stale documents in `docs/archive/<date>-<bundle>/` with a `MOVED_LOG.json`.

### Ticket workflow

1. Run `node tools/validators/ticket_board.mjs --next` for a shortlist. Give each fresh worker `node tools/validators/ticket_board.mjs <ID> --brief` and only relevant [module map](src/dev/codebase_index_v1.md) rows. Check dependencies, holds and competing edits first.
2. Use lower-cost models for research, implementation within B/C edit scopes and verification, including verification of A work. A marks contract ownership. A worker may trace an A card read-only and return up to 120 words covering exact owner and readers, evidence, recommendation, risk and the smallest test. Never delegate an unresolved shared resource, schedule, cross-domain physics or schema decision.
   - On an A card, replace `- **Worker prep:**` with `- **Decision needed:**` only for a concrete unresolved choice with a recommended answer and source references. Missing evidence goes to `- **Resume when:**`. Reuse adopted contracts without another review.
   - Only `--astra` decisions need GPT-6.3 Astra. Give it the brief and relevant declarations. Record the decision, invariant, failure behavior and verification once. Stop there. The integrator removes the decision line, issues scoped B/C cards under the adopted contract and records what the parent awaits. Check wave conflicts before expanding scope. Approval and planning gates still apply. Reopen the decision only on new conflicting evidence.
3. Record measurements, commands and remaining gaps. Only mark `[DONE]` with the required evidence. The integrator serializes updates to shared files, moves completed cards to the [done log](docs/archive/2026-12-01-board-done/coder_todos_done_2026-12.md), and adds or corrects public structs, resources, sets and ownership in the module map. Run `node tools/validators/ticket_board.mjs` before closing. Leave incomplete work on the board.

## Player-facing design decisions

For changes that affect play, compare alternatives against three questions in the plan and review.

- **Player agency.** What can players decide, shape or leave alone? Give them time to inspect, compare and revise before commitment. Keep automation understandable and preserve meaningful choices.
- **Room in the world.** What space does this create, occupy or close off? Consider street and square enclosure, frontage, entrances, sightlines, circulation, open land and future expansion. Keep usable gaps and deliberate edges at each scale.
- **Simulation readability.** How can players see the cause, the available tools and the outcome? Show the immediate response and longer consequences. Keep the work area visible and offer detail on demand.

Record the trade-off and one observable play check in the ticket. See [design review](src/dev/plan_program_sequence_v1.md#design-review) and [urban rooms](src/dev/plan_town_growth_v1.md#urban-rooms).

## Review path (how to check a run)

Before writing Rust, run `node tools/quality/clones.mjs find "related_name|concept"` and inspect reuse candidates. For each production batch run [quality checks](tools/quality/README.md) before capture. Playcheck runs them automatically once per invocation. For code-only batches use the standalone commands. Review missing target coverage, add domain-specific cases, and reproduce survivors or failures before changing production logic.

**Full command catalog:** [`docs/TESTING.md`](docs/TESTING.md) (DamFlood, PlayQuad, unit tests, env vars).

There are no witness gates, live-proof JSONs, readiness profiles, queues or `cargo orchestrate`.
One debug-only dump, one scored matrix, one dashboard — see [`tools/sim_review/README.md`](tools/sim_review/README.md):

```powershell
$env:RUST_ENGINE_SIM_DUMP="1"; powershell -NoProfile -File tools/heavy.ps1 cargo run -p proc_A_dine01    # debug only -> sim_run_dump.json (counts, no verdicts)
python tools/sim_review/score_dump.py                        # -> debug_runs/sim_review/matrix.json + dashboard.html
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py                         # build + game + capture + score in one go
powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene dam             # DamFlood benchmark
python tools/sim_review/charts_all.py                        # matplotlib charts -> charts/<domain>/<label>/ (opt-in: playcheck --charts; MCP sim_review_charts; plan src/dev/plan_review_charts_v1.md)
```

**Round loop (bounded):** 1–5 code changes → one playcheck → score + only needed charts → fill the board batch table → DONE / FIX / CHART GAP / PARK. No code change, no playtest; 3 rounds max per row. Rules: [`src/dev/plan_close_partials_v1.md`](src/dev/plan_close_partials_v1.md).

Check and test from the repository root. Append a module filter such as `construction::` or `dam_flood` for focused tests.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo check -p proc_A_dine01
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib
```

Use `powershell -NoProfile -File tools/heavy.ps1 <command>` for every Cargo build, check, test, game run and playcheck. The 16 GB machine can run one heavy job at a time. Run it in the background and wait for completion. Never poll or kill `proc_A_dine01.exe`.

Prefer a current structured validation report when available. Report the commands run, failures and missing evidence. Inspect only the relevant log excerpt if the report is insufficient. Keep dumps, saves and charts out of routine context. Open a specific artifact only when the task needs it.

**Buildings and kits need a detail and light pass.** Before sign-off, every kit or building draft gets its own creative detail and lighting, tailored to what the plant does. Checklist: [process kits README](assets/configs/buildings/process_kits/README.md#detail-and-light-pass).

## Engine rules and forbidden patterns

- **Sim → View → Render → UI.** Sim never reads UI. One ViewManager writer projects simulation state. Downstream systems read immutable frame snapshots. UI never commits camera authority.
- **Scheduling.** Identify the writer and named `SystemSet` before editing. Order systems through sets. Respect simulation pause and time scaling. Use `par_iter_mut` only on disjoint data and never write shared resources in parallel bodies.
- **Simulation.** Use metric units. Preserve transport topology and material flows. Keep scenario-specific fixes out of gameplay. Use Bevy 0.20 `MessageReader<T>` and `MessageWriter<T>` for buffered messages and Bevy UI for player controls.
- **One writer per domain.** Simulation truth is authoritative; rendering and UI read snapshots and never write back.
- **Preview never mutates gameplay.** Construction logic lives in `src/construction/` ([`src/dev/construction_invariants.md`](src/dev/construction_invariants.md)): single execute funnel, no logic outside it.
- **No parallel extraction or duplicate LOD** in rendering; attach to the existing contracts (`RepresentationResult`, `FireVisualFrame`, `SharedOverlayFieldBuffers`, projection graph). Transitional scaffolds need a `ScaffoldContract` (`src/gui/representation_governance.rs`).
- **Play UI only.** Panels shipped in `src/gui/` are the ones a player uses: build picker and rail, logistics orders, plant info card, AI explain panel (`Insert`), front controls, world-gen panel, main/pause menu, options/keybindings, minimap, HUD tray. No dev/debug panels or toggles.
- **No test-shaped production code.** No `*_green` predicates, `*_LIVE_JSON` constants or witness resources; assert in tests, score in `tools/sim_review/`.
- **Narrow systems, never param bundles to dodge the limit.** A system touches **one domain** and takes **≤ 8 params**; hitting Bevy's 16-param cap is a design bug, not a packaging problem. Fix by inverting: each domain publishes its own data (own small system, own resource/section), consumers read that one surface; extra writes go out as a request queue drained by the owner (e.g. `MissileSortieLaunchQueue`). `#[derive(SystemParam)]` is allowed only to group params of a **single** domain, never to fit a cross-domain god-system under 16. Debug dumps follow the same rule: one `dump_<domain>` system per domain writes its section, the JSON writer reads only the collected dump. Patterns per case: [`src/dev/rule_narrow_systems_v1.md`](src/dev/rule_narrow_systems_v1.md).
- **No protocol clone farms.** N systems with the same control flow and only type/tag/sink swapped → one shared kernel + typed adapters (not a god-system that mashes domains). Standing rule: [`src/dev/plan_anti_clone_kernel_v1.md`](src/dev/plan_anti_clone_kernel_v1.md). Combat TOE restock: [`plan_combat_sustainment_v1.md`](src/dev/plan_combat_sustainment_v1.md).

## Serialization

Engine-owned serde assets (terrain registries, transport R8, world-gen tuning, snapshots) prefer **RON**; loaders dispatch on extension. JSON stays where external tooling or interchange needs it (Python asset editor, HTTP APIs, some fixtures).

## Agents

Default: work directly (`@coder`, `@planner`, `@designer` in chat), then use the wrapped checks above. Role definitions: [`.cursor/agents/`](.cursor/agents/). Skills: `.cursor/skills/` (authoring tree `.claude/skills/`). Escalate to orchestrator agents only for multi-phase work across owners.

| Role | Owns |
|------|------|
| `coder` | Implement bounded changes in `src/`. Trace the writer, schedule and consumers first. Verify the production caller and focused tests. Route unclear ownership to the planner. |
| `planner` | Read-only. Map writers, readers, sets and dependencies. Deliver ordered phases with exact paths, risks, validation and rollback. |
| `designer` | HUD, overlays and multiview UX. Check focus, disabled states, keyboard access, contrast and input isolation across views. |
| `coder-mcp` / `designer-mcp` | `tools/mcp/` toolchain / MCP art pipeline |
| `debug-intelligence` | Read-only. Trace drift from simulation through extraction to presentation. Report first divergence, evidence and responsible owner. |
| `cleanup-intelligence` | Read-only. Classify obsolete, transitional, dormant and incomplete code. Map consumers, persistence and replacement coverage before recommending removal. |
| `sim-steward` | Observe drift, establish ownership, then make a bounded repair or cleanup. Preserve live dependencies and verify the original failure. |
| `orchestrator` / `coparent-orchestrator` | Sequence multi-owner engine phases and review secondary work for conflicts. Both are read-only. |
| `plan-orchestrator` | Reconcile the program index, board, plans and dependencies. Edit planning documents only. |
| `flow-controller` / `main-thread-orchestrator` | Route multi-step dispatch and handle failed handoffs. Retain model requirements, scope and permissions. |
| `operations-intelligence` | Review operational cost and workflow gaps read-only. |

For multi-owner work, identify disjoint paths and sequence shared writes. Use `agent_flow_route` when using the repository's Task dispatcher. The engine orchestrator sequences work read-only. The MCP orchestrator handles art. Keep specialist workflows in the role files. Agent-language boot is optional for ordinary engine work. For explicit protocol work see [agent-lang](.claude/skills/agent-lang/SKILL.md).

## Where to look

- Construction spec: [`src/dev/recovery_construction.md`](src/dev/recovery_construction.md), code in [`src/construction/`](src/construction/).
- Transport R8 snapshots may carry a `construction` slice; load hydrates `CorridorConstructionBook`.
- HUD: simulation session chrome in [`src/gui/hud/simulation_session.rs`](src/gui/hud/simulation_session.rs); UI boundary guide [`prompts/guides/ui_boundary_guide_v1.md`](prompts/guides/ui_boundary_guide_v1.md).
- Keyword → plan anchor, code owner, tickets: [`src/dev/keyword_index_v1.md`](src/dev/keyword_index_v1.md). Add a row whenever you add a plan or ticket group.
- Index of modules/concepts: [`src/dev/codebase_index_v1.md`](src/dev/codebase_index_v1.md).
- Reference books (GEA 4e I/II, AI for Games 3e): [`src/dev/ref_books_index/systems.md`](src/dev/ref_books_index/systems.md) → `python src/dev/ref_books_index/lookup.py <words> | --code <path>` gives book section + PDF pages + matching code.
