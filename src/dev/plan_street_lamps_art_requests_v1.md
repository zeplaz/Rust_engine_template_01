# PLAN-STREET-LAMPS-ART-REQUESTS-v1

| Field | Value |
|:---|:---|
| **Id** | **PLAN-STREET-LAMPS-ART-REQUESTS-v1** |
| **Status** | **IN CODE** 2026-12-17 |
| **Owners** | render/`power_lights` (engine lamps), Artist Studio (preview + Library queue), MCP CLI (agent/debugger submit) |

Street lamps stay **presentation fixtures**, not construction entities. Agents and debuggers file **art requests** onto the Studio Library. The running game writes dumps and captures only.

## Design review

- **Player agency.** Leave default lamps, strip a run, restyle a road, or relight burnt-out posts after the pavement is rebuilt. Repairing the road and relighting the lamps are separate choices.
- **Room in the world.** Lamps sit on the road edge. A stripped or washed-out run leaves the street open and dark. Frontage and circulation stay as the road left them.
- **Simulation readability.** Intact night row, dark flooded posts, missing washed-out posts, and burnt-out stubs after repair must look different. Shape first (gap, stub, dark bulb), colour second.

**Play check.** After a dam flood at night: the scoured valley road shows missing posts; a dry high road keeps its row; rebuilding the valley road leaves burnt-out posts until that run is relit.

## Contracts

### Street lamps

```text
PixelWorldRoadSurface (tier, tiles, fallen)
  + RoadConditionBook + flood/debris books
        ──▶ StreetLampCorridorBook     publish_street_lamp_corridors
Washout / fallen + relight ops ──▶ StreetLampResidualBook   apply_street_lamp_residuals
StreetLampStrokeQueue ──▶ StreetLampPaintBook + StreetLampResidualOps
Corridors + paint + residual + grid + settings + clock
        ──▶ StreetPowerLights
StreetPowerLights ──▶ batched post/bulb/glow meshes, camera-culled
Road card strokes ──▶ StreetLampStrokeQueue
Save overlay ──▶ paint + residual
```

| Road / paint | Fixture | Light |
|---|---|---|
| Intact, grid live, night / hours | Standing | Powered |
| Flooded or debris-blocked | Standing | Dark |
| Damage ≥ 0.3 and < 0.8 | Standing | Every other lamp Dark |
| Washed out or fallen deck | Gone | — |
| Road rebuilt, residual set | BurntOut | Dark until Relight |
| Paint removed / punched index | Gone | — |
| Outside style hours or below `on_from_night` | Standing | Dark |

Styles follow road tier (gravel / paved / concrete / motorway). Paint on an edge overrides style, spacing, hours and presence. Studio and the engine share `assets/config/infrastructure/street_lamp_styles_v1.json`.

Lamps remain non-entities. There is no lamp cost until D-7 repair exists. Relight clears residual presentation only.

Draw stays four batched meshes. Camera cull uses `GroundCullRect`. GPU mesh instancing is a later slice; the run + mask model is already the instance list.

### Art requests

Filed by agents, debuggers, playcheck notes, Studio game-test gaps, or a human in Studio. Stored under `assets/staging/artist_studio/art_requests/`.

| Status | Meaning |
|---|---|
| `queued` | Waiting on Library |
| `claimed` | A human or agent owns it |
| `in_studio` | Work open in Studio |
| `exported` | Package written |
| `closed` | Done |
| `cancelled` | Withdrawn |

**Handoff at any status.** `handoff` writes a note, `claimed_by`, and an optional `resume` hint. Status stays unless the caller sets one. A later worker claims from the note.

StudioTask remains the Blender/bake bus. Engine board cards remain code work.

## Slices

| Slice | Work | Resume if interrupted |
|---|---|---|
| SL-1 | Road surface carries tier, tiles, fallen | `roads.rs` publisher + `RoadSurfaceSeg` |
| SL-2 | Corridors, fixture state, residual, paint, styles | `street_lamps.rs` + `power_lights.rs` |
| SL-3 | Studio preview of the same states + shared style pack | `street_lamp_preview.py` + Library page |
| ART-1 | Request schema, CLI, Library queue, any-state handoff | `art_request.py` + Library section |
| SL-4 | Road-card strokes and save overlay | `road_info_card.rs` + `street_lamps_overlay.rs` |
| SL-5 | Night playcheck, GPU instancing, lamp cost | handoff note |

**Resume.** `ticket_board.mjs SL-LAMP --brief`; `python -m rust_engine_mcp.cli art-request-list`; focused tests `street_lamps::`, `power_lights::`, `test_art_request.py`, `test_street_lamp_preview.py`.
**Still open (2026-12-17).** Night capture of washed-out against dry road; GPU instancing of lamp prototypes; lamp repair cost (waits on D-7).
Seed art request: `art_street_lamp_styles` (`assets/staging/artist_studio/art_requests/`).

## Out of this program

- Construction entities or demolish for lamps
- Sim writing art requests
- Replacing StudioTask
- Full GPU instancing of lamp meshes
