//! Finite spill fire from accepted contents releases.
//!
//! Fire reads [`AcceptedReleaseInbox`] and never debits plant stock. A positive
//! release becomes a local spill on the next advancing tick. Burning spends that
//! spill. Pause leaves the balance unchanged. Heavy rain suppresses ignition and
//! burn. A neighbour cell is exposed on the following tick only.

use std::collections::BTreeSet;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::cell_spread::rain_mm_h_blocks_neighbor_spread;
use super::entity_exposure::xz_to_world_tile;
use super::types::ChunkFireOverlay;
use crate::economy::resource_flow::{slot_feeds_fire, AcceptedReleaseInbox, IncidentId};
use crate::systems::sim_control::FixedSimSteps;
use crate::systems::weather::ChunkWeather;
use crate::terrain::generation::{tile_to_chunk_coord, Chunk, ChunkCellMatrix};

/// Units of spill consumed by one advancing burn tick.
pub const SPILL_BURN_PER_TICK: f32 = 12.0;
const SPILL_IGNITION_HEAT: f32 = 0.8;
const SPILL_NEIGHBOUR_HEAT: f32 = 0.25;
const SPILL_FUEL: f32 = 1.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContentsSpill {
    pub incident: IncidentId,
    pub site_id: u64,
    pub tile: IVec2,
    pub remaining: f32,
    pub flashed: bool,
    pub consumed: f32,
    /// Neighbour exposure is queued for the next advancing tick, once.
    #[serde(default)]
    pub neighbour_exposed: bool,
    /// Last advancing tick left the spill unburned because rain suppressed it.
    #[serde(default)]
    pub suppressed: bool,
}

/// Fire-owned spill balances and consumed incident IDs.
#[derive(Resource, Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContentsSpillBook {
    pub spills: Vec<ContentsSpill>,
    pub consumed_ids: BTreeSet<(u64, u32, u64)>,
}

impl ContentsSpillBook {
    #[must_use]
    pub fn remaining_for(&self, incident: IncidentId) -> f32 {
        self.spills
            .iter()
            .find(|spill| spill.incident == incident)
            .map(|spill| spill.remaining)
            .unwrap_or(0.0)
    }
}

fn incident_key(id: IncidentId) -> (u64, u32, u64) {
    (id.owner, id.instance_generation, id.sequence)
}

/// Sole writer of [`ContentsSpillBook`]. Applies paved heat after the overlay tick.
pub fn consume_accepted_releases_system(
    steps: FixedSimSteps,
    mut inbox: ResMut<AcceptedReleaseInbox>,
    mut book: ResMut<ContentsSpillBook>,
    mut chunks: Query<(&Chunk, &ChunkCellMatrix, &mut ChunkFireOverlay, Option<&ChunkWeather>)>,
) {
    let Some((_, _)) = steps.whole_steps() else {
        return;
    };
    for event in inbox.pending.drain(..) {
        if event.receipt.accepted <= 0.0 || !slot_feeds_fire(&event.slot) {
            continue;
        }
        let key = incident_key(event.receipt.incident);
        if !book.consumed_ids.insert(key) {
            continue;
        }
        book.spills.push(ContentsSpill {
            incident: event.receipt.incident,
            site_id: event.site_id,
            tile: event.tile,
            remaining: event.receipt.accepted,
            flashed: false,
            consumed: 0.0,
            neighbour_exposed: false,
            suppressed: false,
        });
    }
    for spill in &mut book.spills {
        if spill.remaining <= 0.0 {
            continue;
        }
        let suppressed = tile_suppressed(&chunks, spill.tile);
        spill.suppressed = suppressed;
        if suppressed {
            continue;
        }
        if spill.flashed && !spill.neighbour_exposed {
            ignite_tile(&mut chunks, spill.tile + IVec2::X, SPILL_NEIGHBOUR_HEAT);
            spill.neighbour_exposed = true;
        }
        ignite_tile(&mut chunks, spill.tile, SPILL_IGNITION_HEAT);
        if !spill.flashed {
            spill.flashed = true;
        }
        let burned = spill.remaining.min(SPILL_BURN_PER_TICK);
        spill.remaining -= burned;
        spill.consumed += burned;
    }
    book.spills.retain(|spill| spill.remaining > 1e-4);
}

fn tile_suppressed(
    chunks: &Query<(&Chunk, &ChunkCellMatrix, &mut ChunkFireOverlay, Option<&ChunkWeather>)>,
    tile: IVec2,
) -> bool {
    if tile.x < 0 || tile.y < 0 {
        return false;
    }
    let tx = tile.x as u32;
    let tz = tile.y as u32;
    for (chunk, matrix, _, weather) in chunks.iter() {
        let coord = tile_to_chunk_coord(tx, tz, matrix.size);
        if coord != chunk.coord {
            continue;
        }
        return weather.is_some_and(|weather| rain_mm_h_blocks_neighbor_spread(weather.rain_mm_h));
    }
    false
}

fn ignite_tile(
    chunks: &mut Query<(&Chunk, &ChunkCellMatrix, &mut ChunkFireOverlay, Option<&ChunkWeather>)>,
    tile: IVec2,
    heat: f32,
) {
    if tile.x < 0 || tile.y < 0 {
        return;
    }
    let tx = tile.x as u32;
    let tz = tile.y as u32;
    for (chunk, matrix, mut overlay, _) in chunks.iter_mut() {
        let coord = tile_to_chunk_coord(tx, tz, matrix.size);
        if coord != chunk.coord {
            continue;
        }
        let cw = matrix.size.x.max(1);
        let ch = matrix.size.y.max(1);
        let i = ((tz % ch) * cw + (tx % cw)) as usize;
        if i >= overlay.heat.len() || i >= overlay.fuel.len() {
            return;
        }
        overlay.fuel[i] = overlay.fuel[i].max(SPILL_FUEL);
        overlay.heat[i] = overlay.heat[i].max(heat).min(1.0);
        return;
    }
}

/// Place a spill on the first footprint tile of a site, or the world origin tile.
#[must_use]
pub fn spill_tile_for_site(tiles: &[IVec2], fallback_xz: Option<Vec2>) -> IVec2 {
    tiles
        .first()
        .copied()
        .or_else(|| fallback_xz.map(xz_to_world_tile))
        .unwrap_or(IVec2::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::economy::resource_flow::{
        CanonicalSlot, CompartmentId, ReleaseReceipt,
    };
    use crate::entities::types::p_enumz::ResourceType;
    use crate::systems::sim_control::SimStepClock;
    use bevy::ecs::system::RunSystemOnce;

    fn receipt(accepted: f32, sequence: u64) -> ReleaseReceipt {
        ReleaseReceipt {
            incident: IncidentId { owner: 1, instance_generation: 1, sequence },
            compartment: CompartmentId("A".into()),
            requested: accepted,
            accepted,
            physical_after: 70.0,
            compartment_after: 30.0,
        }
    }

    fn app_with_paved_cell() -> (App, Entity) {
        let mut app = App::new();
        app.insert_resource(SimStepClock { due: 1, steps: 1, ..SimStepClock::default() })
            .init_resource::<AcceptedReleaseInbox>()
            .init_resource::<ContentsSpillBook>();
        let size = UVec2::new(4, 4);
        let n = 16;
        let entity = app
            .world_mut()
            .spawn((
                Chunk { coord: IVec2::ZERO },
                ChunkCellMatrix::new(size),
                ChunkFireOverlay {
                    heat: vec![0.0; n],
                    fuel: vec![0.0; n],
                    smoke: vec![0.0; n],
                    toxic: vec![0.0; n],
                    burn_hold: vec![0; n],
                },
            ))
            .id();
        (app, entity)
    }

    fn push(app: &mut App, accepted: f32, sequence: u64) {
        app.world_mut().resource_mut::<AcceptedReleaseInbox>().pending.push(
            crate::economy::resource_flow::AcceptedReleaseEvent {
                receipt: receipt(accepted, sequence),
                site_id: 1,
                slot: CanonicalSlot::Typed(ResourceType::Diesel),
                tile: IVec2::new(1, 1),
            },
        );
    }

    #[test]
    fn empty_release_does_not_ignite() {
        let (mut app, chunk) = app_with_paved_cell();
        push(&mut app, 0.0, 1);
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        assert!(app.world().resource::<ContentsSpillBook>().spills.is_empty());
        assert_eq!(app.world().get::<ChunkFireOverlay>(chunk).unwrap().heat[5], 0.0);
    }

    #[test]
    fn paved_spill_burns_twelve_and_leaves_eighteen() {
        let (mut app, chunk) = app_with_paved_cell();
        push(&mut app, 30.0, 2);
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        let book = app.world().resource::<ContentsSpillBook>();
        assert!((book.remaining_for(IncidentId { owner: 1, instance_generation: 1, sequence: 2 }) - 18.0).abs() < 1e-4);
        assert!(book.spills[0].flashed);
        let overlay = app.world().get::<ChunkFireOverlay>(chunk).unwrap();
        assert!(overlay.heat[5] >= SPILL_IGNITION_HEAT);
        assert!(overlay.fuel[5] >= SPILL_FUEL);
        assert_eq!(overlay.heat[6], 0.0, "neighbour waits for the next tick");
        push(&mut app, 30.0, 2);
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        let book = app.world().resource::<ContentsSpillBook>();
        assert!((book.spills[0].consumed - 24.0).abs() < 1e-4);
        assert!((book.spills[0].remaining - 6.0).abs() < 1e-4);
        assert!(book.spills[0].neighbour_exposed);
        assert!(app.world().get::<ChunkFireOverlay>(chunk).unwrap().heat[6] >= SPILL_NEIGHBOUR_HEAT);
    }

    #[test]
    fn pause_does_not_burn_a_waiting_spill() {
        let (mut app, _) = app_with_paved_cell();
        app.insert_resource(SimStepClock { due: 0, steps: 1, ..SimStepClock::default() });
        app.world_mut().resource_mut::<ContentsSpillBook>().spills.push(ContentsSpill {
            incident: IncidentId { owner: 1, instance_generation: 1, sequence: 3 },
            site_id: 1,
            tile: IVec2::new(1, 1),
            remaining: 18.0,
            flashed: true,
            consumed: 12.0,
            neighbour_exposed: false,
            suppressed: false,
        });
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        assert!((app.world().resource::<ContentsSpillBook>().spills[0].remaining - 18.0).abs() < 1e-4);
    }

    #[test]
    fn rain_suppresses_burn_and_reload_keeps_one_flash() {
        let (mut app, chunk) = app_with_paved_cell();
        app.world_mut().entity_mut(chunk).insert(ChunkWeather {
            rain_intensity: 1.0,
            rain_mm_h: 8.0,
            fog_density: 0.0,
            snow_depth: 0.0,
            wind_speed: 0.0,
            wind_mps: Vec2::ZERO,
            gust_mps: 0.0,
            cloud: 0.0,
            lightning_risk: 0.0,
            visibility_factor: 1.0,
            soil_moisture: 0.0,
        });
        push(&mut app, 30.0, 4);
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        let book = app.world().resource::<ContentsSpillBook>();
        assert!((book.spills[0].remaining - 30.0).abs() < 1e-4);
        assert!(book.spills[0].suppressed);
        assert!(!book.spills[0].flashed);
        assert_eq!(app.world().get::<ChunkFireOverlay>(chunk).unwrap().heat[5], 0.0);

        app.world_mut().entity_mut(chunk).remove::<ChunkWeather>();
        let saved = app.world().resource::<ContentsSpillBook>().clone();
        let text = ron::to_string(&saved).unwrap();
        let restored: ContentsSpillBook = ron::from_str(&text).unwrap();
        app.insert_resource(restored);
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        let book = app.world().resource::<ContentsSpillBook>();
        assert!(book.spills[0].flashed);
        assert!((book.spills[0].remaining - 18.0).abs() < 1e-4);
        let flashed = book.spills[0].flashed;
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        app.world_mut().run_system_once(consume_accepted_releases_system).unwrap();
        let book = app.world().resource::<ContentsSpillBook>();
        assert!(book.spills.is_empty(), "exhausted contents leave no spill");
        assert!(flashed);
        assert!(book.consumed_ids.contains(&(1, 1, 4)));
    }
}
