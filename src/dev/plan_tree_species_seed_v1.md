# FEAT-14 tree species seed review

2026-12-17 · Track A · Open, review only

## Reproduction

Loaded `node tools/validators/ticket_board.mjs FEAT-14`. A standalone Node calculation using `Math.imul` and unsigned shifts for `mix32` in `src/render/vegetation_species.rs` reproduced a systematic cancellation. With the authored salt 20261115, worlds 0 and 6949403057 both return 20261115. For the latter, `0x00000001_9E3779B1`, the low word equals the multiplied high word, so the two identical mixed values cancel under XOR. Controls 77 and 1234 return 371829961 and 530479796. Holding the cell matrix fixed gives identical species codes for the collision pair. A 32-bit salt necessarily admits collisions. This example alone does not establish the reported gameplay failure.

## Ownership and decision

- `src/io/save/pipeline.rs` initializes `WorldSaveSeed`. The only assignment found via `rg -n WorldSaveSeed src -g "*.rs"` follows manifest load in `src/io/save/play_session.rs`. Verify fresh generation populates the same seed before binding. A default seed on fresh maps remains a hypothesis.
- In `src/render/extraction/vegetation_visual_extract.rs`, `bind_species_noise_to_world_seed` alone writes the live table salt before `build_vegetation_extract_frame` in Update, `VegetationExtractFrameSet::BuildProfiles`. Table changes clear the species cache. Mesh and pixel views consume the codes. `src/terrain/fire/fuel.rs` defines material properties without a species mapping.
- Proposed owner for species identity is terrain ecology. Resolve stable species IDs from the canonical world seed, authored table, global cell, biome weights, moisture and temperature. Fire owns ID-to-fuel policy. Extraction consumes the same identities and retains shape selection. Preserve existing stand locations pending evidence that changing the mixer justifies changing saved landscapes.

## Remaining gate

The retained `saves/incremental/manifest.ron` recorded `world_seed:0` on inspection. Its requested generation seed is unknown. Use a new paired observation with a recorded nonzero input before concluding that a seed was lost.

Compare fresh and reloaded seeds, salts, species and fuel for fixed cells with mixed affinities, including the controls above. Verify the same mapping headlessly and in both views. Players should be able to inspect a stand before siting a firebreak. Check that switching views and reloading preserve the visible boundary and predicted fuel without consuming extra buildable space. No play observation yet.

The 2026-12-17 wrapped library batch passed all 15 tests selected by `vegetation_species` and `vegetation_visual_extract::`. Keep implementation gated on reproducing the production mismatch and approving the shared input contract. After OPS-WATCH clearance use `powershell -NoProfile -File tools/heavy.ps1 python tools/sim_review/playcheck.py --scene visual` for the visual comparison.
