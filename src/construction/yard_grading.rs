//! A works yard, the smallest road depot, is bare ground: its topsoil comes off and it is levelled
//! before it can be used. A bulldozer does that, or a hand crew where there is none, as an ordinary
//! land order ([`GroundJobRequest::OrderLand`]). The building site waits until then.

use bevy::prelude::*;

use super::site_staging::GroundHeights;
use super::way_in::ground_jobs::{GroundJobBook, GroundJobRequest, LandTile};
use crate::economy::logistics::orders::model::MachineKind;
use crate::economy::logistics::orders::plugin::FactionSlot;
use crate::economy::logistics::orders::road_depot::DepotSize;
use crate::economy::logistics::orders::OwnerId;
use crate::strategic::{ConstructionSite, PlannedSite, SiteConstructionPhase, SiteFootprint};

/// Topsoil taken off (m).
const STRIP_M: f32 = 0.1;
/// Simulation steps an order may take to show up before the site goes on without it (refused: the
/// ground already belongs to another order).
const REFUSED_STEPS: u8 = 5;

/// How far the ground of a works yard is. Not saved: after a load the open order is found again.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum YardGrading {
    Asked { steps: u8 },
    Working,
    Done,
}

/// Earth to move so that the whole plot lies level, `STRIP_M` under its mean height.
fn grading_work(ground: &[(IVec2, f32)]) -> Vec<LandTile> {
    let level = ground.iter().map(|(_, h)| h).sum::<f32>() / ground.len().max(1) as f32 - STRIP_M;
    ground
        .iter()
        .map(|&(t, h)| LandTile { tile: t.to_array(), rubble_m: 0.0, cut_m: (h - level).max(0.0), fill_m: (level - h).max(0.0) })
        .collect()
}

pub fn grade_works_yards_system(
    mut commands: Commands,
    mut sites: Query<(Entity, &ConstructionSite, &PlannedSite, &SiteFootprint, Option<&mut YardGrading>)>,
    slots: Query<&FactionSlot>,
    heights: GroundHeights,
    jobs: Option<Res<GroundJobBook>>,
    mut orders: Option<MessageWriter<GroundJobRequest>>,
) {
    let (Some(jobs), Some(orders)) = (jobs, orders.as_mut()) else { return };
    for (entity, site, planned, footprint, grading) in &mut sites {
        let yard = planned.catalog_id.as_deref().and_then(DepotSize::of_catalog) == Some(DepotSize::Yard);
        // Several phases may pass in one frame at high speed, so the order goes out with the first.
        let before = matches!(
            site.phase,
            SiteConstructionPhase::Planned | SiteConstructionPhase::Surveying | SiteConstructionPhase::Clearing
        );
        if !yard || !before {
            continue;
        }
        let tiles = &footprint.tiles;
        let open = jobs.jobs.iter().any(|j| j.land.is_some() && j.tiles.iter().any(|t| tiles.contains(&IVec2::from(t.tile))));
        let Some(mut grading) = grading else {
            let ground: Vec<(IVec2, f32)> = tiles.iter().filter_map(|t| Some((*t, heights.at(*t)?))).collect();
            let next = if open {
                YardGrading::Working
            } else if ground.is_empty() {
                YardGrading::Done
            } else {
                let owner = slots.get(site.owner).map_or(OwnerId::PLAYER, |s| OwnerId(s.0));
                orders.write(GroundJobRequest::OrderLand { owner, kind: MachineKind::Dozer, tiles: grading_work(&ground) });
                YardGrading::Asked { steps: 0 }
            };
            commands.entity(entity).insert(next);
            continue;
        };
        let next = match *grading {
            _ if open => YardGrading::Working,
            YardGrading::Asked { steps } if steps < REFUSED_STEPS => YardGrading::Asked { steps: steps + 1 },
            _ => YardGrading::Done,
        };
        grading.set_if_neq(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grading_leaves_a_level_plot_without_its_topsoil() {
        let ground = [(IVec2::new(1, 1), 10.0), (IVec2::new(2, 1), 10.4)];
        let work = grading_work(&ground);
        for ((_, h), w) in ground.iter().zip(&work) {
            assert!((h - w.cut_m + w.fill_m - 10.1).abs() < 1e-4, "{w:?}");
        }
        let flat = grading_work(&[(IVec2::ZERO, 5.0)]);
        assert!((flat[0].cut_m - STRIP_M).abs() < 1e-4 && flat[0].fill_m == 0.0, "flat ground needs a machine as well");
    }
}
