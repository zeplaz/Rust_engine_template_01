# RULE-DEEP-REVIEW-v1: lock, map, slice, verify

How to change something that crosses owners. The order is fixed: lock the scope, audit, change in slices, verify outside the worker. Five methods serve the audit and the change; each has a card family on the [board](coder_todos_v1.md#wave-100). A worker needs only its card, this page and the files the card names.

## The order of work

| Step | What happens | Done when |
|---|---|---|
| 1. Lock scope and evidence | The card states the scope lock below before any reading starts | Every line of the lock is filled in on the card |
| 2. Audit first | Methods 1 to 3 produce the map, the hidden assumptions and the findings; AUDIT-RANK turns them into a ranked order | Each finding has a grade, and hypotheses are listed apart from confirmed defects |
| 3. Change in slices | One boundary at a time, behind an adapter, with a parity proof per slice (methods 4 and 5) | Old and new path give the same result on the same input |
| 4. Verify outside the worker | The integrator reruns the commands; a worker's statement that something passes is not evidence | The recorded output matches the claim |

### Scope lock

A card for this kind of work states all five. A worker who cannot fill one in stops and returns the gap.

- **Target.** The folders or files in scope, and what is explicitly out.
- **Engine.** Rust with Bevy 0.20 on `master`. No change that depends on another version.
- **Determinism.** Same scenario, seed and tick count give the same dump. Simulation reads no wall clock, no unseeded random number, no file after startup. Pause and time scaling are respected. Metric units.
- **Tools allowed.** Reading and searching the tree; `tools/validators/*`; `tools/quality/*`; Cargo check and test, and playcheck, only through `tools/heavy.ps1`, one at a time. Nothing is downloaded or installed without the operator's yes.
- **Bound.** Files, rows or hours after which the worker stops and reports what was not covered.

### Hypothesis or defect

Every audit output has two lists and never mixes them.

- **Confirmed defects**: grade Shown. A test or a run reproduces it. These may become fix cards.
- **Hypotheses**: grade Traced or Suspected. Each names the smallest test that would confirm or dismiss it. These wait for that test or for review.

### Slices and parity

- One slice moves one boundary: one writer, one saved section, one ordering edge, one module. If two must move together, that is one slice and the card says why.
- The new path sits beside the old one behind an adapter or a named switch until its parity proof passes. The switch is removed in the same card that removes the old path; no switch outlives its slice.
- A parity proof is one of: a unit test that feeds both paths the same input and compares outputs; a save written by one path and read by the other, byte-identical where the format did not change; or two runs of the same scenario, seed and ticks whose dumps are equal (PARITY-DUMP). The card names which.
- A slice that changes behaviour on purpose is not a refactor slice. It states the intended difference and gets its own card and play check.
- Each slice can be reverted alone. The card states what reverting it restores.

### Verify outside the worker

Run in this order and stop at the first failure. Record the command and the result on the card.

1. `cargo check`, then the focused tests named on the card.
2. `python tools/validators/sole_writer_check.py --fail` and `python tools/validators/determinism_lint.py --fail`.
3. The [quality checks](../../tools/quality/README.md) for the changed files, including the fuzz targets and a review of mutation survivors.
4. The parity proof named on the card.
5. One playcheck for the batch, then the frame-time comparison if the slice touches a per-tick path. Read `PerfScope upd_*` and `gpu_gap_ms`, not stall checkpoints.

A sanitizer or Miri run applies only to the two `unsafe` blocks named on TRUST-TOOLS. Either needs a toolchain the repository does not pin, so it is proposed to the operator, not run.

## What every finding must carry

A finding without these is a note, not a finding. Leave it off the table.

| Field | Content |
|---|---|
| Where | File and line, and the function or system name |
| Claim | One sentence a reader can prove wrong |
| Reach | How a normal game or the Studio gets there: the menu action, file or schedule that leads to it. "Not reached" is a valid answer and closes the finding |
| Grade | **Shown** (a test or run reproduces it), **Traced** (read end to end, not run) or **Suspected** (pattern match only) |
| Smallest test | The one test that would move the grade to Shown |
| Owner | The domain that must change, from the [module map](codebase_index_v1.md) |

Rules for all five:

- Map and state before changing. The audit and invariant cards are read-only; a fix gets its own card.
- Only Shown findings may become fix cards without review. Traced and Suspected findings wait for the operator or the owning A card.
- Count before and after. Every table opens with the command that produced its numbers so the next run can compare.
- Stop at the card's bound (files, rows or hours). Report what was not covered; do not widen the scope.
- Reuse what exists: `tools/validators/sole_writer_check.py`, `tools/validators/determinism_lint.py`, `tools/quality/clones.mjs`, `tools/quality/mutation.mjs`, [cleanup plan](plan_cleanup_v1.md), [crate split](plan_crate_split_v1.md) cards CS-1 to CS-7.

## 1. Coupling audit

Find the boundaries that will resist a change before anyone proposes the change.

- **Order.** List system-to-system `.after` / `.before` edges that cross a domain folder. The rule is to order through named sets; each direct cross-domain edge is a row. Also list writers that sit in no named set.
- **Hidden inputs.** List what a simulation system reads that is not a component, resource or message: process-wide state (`static`, `OnceLock`, `thread_local`), files, wall-clock time, environment variables, unseeded random numbers. Give each a verdict: startup only, per tick, or test only.
- **Mixed layers.** List simulation code that reads UI or render state, and UI code that writes simulation state. The rule is Sim → View → Render → UI.

Output: one table per bullet, sorted by how many other files depend on the row.

## 2. Invariants and edge cases

Write down what must stay true before swapping what keeps it true.

For each invariant: the statement, where it is enforced (or "nowhere"), the test that asserts it (or "none"), and what happens today when it is broken (refused, repaired, silent, panic).

For saved state add: the version field, and the behaviour for a missing section, an older version, a newer version and a damaged file. "Unknown" is an answer; it becomes the smallest test.

## 3. Trust boundary tracing

This engine has no network code and no script sandbox. Its boundaries are files that come from outside the running game: saves, Studio packages, scenarios, edited maps, RON and JSON configs, and the arguments of the Python tools.

Follow each such value from the read to its first use as a size, index, path, loop bound, allocation or command argument. Record `unwrap`, `expect`, unchecked indexing and unbounded growth on that path. The Reach field must name how a player or artist supplies the file. A panic that needs a file no tool can write is graded Suspected.

No finding is fixed from the trace alone. It is reproduced by a test first, then reviewed.

## 4. Recipe-backed change

A wide mechanical change (rename, signature change, API upgrade) is written as a recipe, not done by hand across files.

A recipe states: the pattern, the replacement, the paths, and the expected number of hits. The runner prints the hits without changing anything by default, refuses to apply when the count differs from the expected one, and changes nothing on a second run. `cargo check` and the focused tests gate the result. The recipe file is committed with the change, so the change can be reviewed as one rule and replayed after a merge.

Judgement stays outside the recipe: anything that needs a decision per site is listed for a person, not transformed.

## 5. Commissioned subsystem

Commission a module only when all four hold. Otherwise it is ordinary ticket work.

1. **Narrow surface.** Inputs and outputs are plain data; no world access, no schedule edits.
2. **Written contract.** Units, ranges, invariants and failure behaviour are on the card or a linked plan section.
3. **Harness first.** The tests that define done exist and fail before the work starts, including edge cases and a bounded fuzz target in `tools/quality/targets.json`.
4. **One owner.** The module has one caller-facing entry point and its adoption is a separate card.

The commission card gives the worker the contract, the harness command and the file. Done means the harness passes, mutation survivors are reviewed, and nothing outside the file changed.
