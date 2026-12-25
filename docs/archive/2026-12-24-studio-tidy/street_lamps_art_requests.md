# Street lamps and Studio art requests

**Plan:** [`plan_street_lamps_art_requests_v1.md`](../../../src/dev/plan_street_lamps_art_requests_v1.md)

Handoff is allowed at any slice. Read the plan contracts, then the slice table. Do not restart finished slices.

## Resume

1. `node tools/validators/ticket_board.mjs SL-LAMP --brief` and `ART-REQ --brief`.
2. Engine: `src/render/pixel_world/street_lamps.rs`, `power_lights.rs`, `roads.rs`, road card strokes, `src/io/save/street_lamps_overlay.rs`.
3. Studio: Library **Art requests** and **Street lamps**.
4. CLI: `python -m rust_engine_mcp.cli art-request-list`.

```powershell
powershell -NoProfile -File tools/heavy.ps1 cargo test -p proc_A_dine01 --lib street_lamps:: power_lights::
python -m pytest tools/mcp/python/tests/test_art_request.py tools/mcp/python/tests/test_street_lamp_preview.py -q
```

## Evidence 2026-12-17

- `cargo test -p proc_A_dine01 --lib street_lamps` → 10 passed (includes save overlay roundtrip)
- `cargo test -p proc_A_dine01 --lib power_lights::` → 17 passed
- `pytest test_art_request.py test_street_lamp_preview.py` → 4 passed
- `art-request-list` returns seed `art_street_lamp_styles`
- `ticket_board.mjs` → 0 errors
- `playcheck.py --scene dam --view voxel` → panics 0, errors 0. Dam matrix still has pre-existing flood-stage fails. Night washed-out vs dry road capture is still open.

## Still open

- Night playcheck of washed-out vs dry roads
- GPU instancing of lamp prototypes
- Lamp repair cost (waits on D-7)
