# PLAN-COMPILE-WARNINGS-v3 — Clippy + allow debt (Round 2)

**Opened:** 2026-12-07 · **Partial close:** 2026-12-07 · **After:** [`plan_compile_warnings_v2.md`](plan_compile_warnings_v2.md) (rustc 0/0)  
**Owner:** `@coder` · delete class A → `@sim-steward` / cleanup skill

**Baseline scan:** `cargo clippy -p proc_A_dine01 --all-targets -- -W clippy::all`  
**Artifacts:** `debug_runs/warnings/clippy_all.json`, `clippy_list.txt`, `summarize_clippy.py`  
**Count:** **1099 → 920 clippy** (−179). Rustc still **0/0**. Remaining egui-retired allows still in construction/gui (non-empty helpers).

## Disposition

| Bucket | ~Count | Action this round |
|--------|-------:|-------------------|
| **AUTO** mechanical | ~250 | `clippy --fix` / hand-apply safe lints |
| **SKIP** design | ~590 | `too_many_arguments` (302), `type_complexity` (145), `field_reassign_with_default` (145) — need SystemParam / struct redesign later |
| **EGUI-DEAD** | ~30 allows | Classify A/B/C/D; delete obsolete egui port stubs |
| **KEEP** tagged allows | rest | RND-03 / tests / file-format — leave |

## Progress (2026-12-07)

| Step | Result |
|------|--------|
| R2-A safe `--fix` subset | Applied (~107 file fixes); repaired bad `&mut x.fill()` suggestions |
| R2-B empty egui stubs | Deleted `power_map_overlay_draw`, `build_footprint_overlay`, world-preview `minimap` stub, `map_toolbar_preview_zoom` |
| Gate | `validate_cargo_report` → 0/0; clippy 920 left (mostly SKIP bucket) |

## R2-A — mechanical AUTO (do first)

Priority lints (MachineApplicable or one-line):

- `needless_borrow`, `needless_borrows_for_generic_args`
- `manual_slice_fill`, `manual_is_multiple_of`, `manual_div_ceil`, `manual_clamp`, `manual_contains`, `manual_range_contains`
- `unnecessary_cast`, `unnecessary_map_or`, `identity_op`, `redundant_closure`
- `collapsible_if`, `needless_update`, `drain_collect`
- `empty_line_after_doc_comments`, `empty_line_after_outer_attr`
- `default_constructed_unit_structs`, `let_unit_value`

Accept: clippy warning count drops ≥150; rustc stays 0/0.

## R2-B — egui-retired `#[allow(dead_code)]`

Search: `egui-retired` comments under `src/`. For each:

| Class | Action |
|-------|--------|
| **A obsolete** | no Bevy caller, egui gone → delete fn/type + allow |
| **B transitional** | still mentioned in a Bevy port board row → keep + retag |
| **C dormant** | useful helper, unwired → wire or `cfg(test)` |
| **D incomplete** | half Bevy port → completion note, not delete |

Do not mass-delete without dep proof.

## R2-C — defer (not this round)

- `too_many_arguments` / `type_complexity` → narrow-systems / SystemParam programs
- `field_reassign_with_default` → struct Default + `..default()` sweeps (large, noisy diffs)
- `derivable_impls`, `assertions_on_constants` — batch later
- Clippy pedantic / nursery

## Gate

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo check -p proc_A_dine01 --all-targets
powershell -NoProfile -File tools/heavy.ps1 cargo clippy -p proc_A_dine01 --all-targets --message-format=json-diagnostic-short -- -W clippy::all
python debug_runs/warnings/summarize_clippy.py
```

Update [`compile_warnings_registry.md`](compile_warnings_registry.md) with Round-2 before/after clippy counts.
