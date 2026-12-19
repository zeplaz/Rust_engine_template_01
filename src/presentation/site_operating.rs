//! FB-1 / FB-3 — one presentation snapshot of site phase and operating load.
//!
//! Sole writer of [`VisualActionState`] on construction sites and of [`SiteOperatingFrame`].
//! Reads published manufacturing, power and dam-flow surfaces. Never writes simulation.

use bevy::prelude::*;

use super::visual_asm::{VisualActionPhase, VisualActionState};
use crate::construction::DamBody;
use crate::entities::production::core::{ManufacturingBlueprintRegistry, ManufacturingNode};
use crate::entities::production::power::{PowerFlowBook, PowerPlant};
use crate::strategic::{ConstructionSite, PlannedSite, SiteFootprint, SitePackagePin};
use crate::systems::fire::{SiteFireStage, SiteFireState};
use crate::systems::sim_control::SimControlState;
use crate::systems::water::SurfaceWaterField;

/// FB-1 manufacturing work threshold. Below this the plant is Idle, not Work.
pub const MFG_WORK_THRESHOLD: f32 = 0.05;

/// One site row in the presentation operating snapshot.
#[derive(Clone, Debug)]
pub struct SiteOperatingRow {
    pub entity: Entity,
    pub catalog_id: Option<String>,
    pub package_revision: Option<u32>,
    pub planned_bounds: (IVec2, UVec2),
    pub phase: VisualActionPhase,
    /// `None` = unknown (missing source or rating). `Some(0)` = stopped. `Some(0–1)` = load share.
    pub load: Option<f32>,
    pub incident: bool,
    pub built: bool,
    pub quarter_turns: u8,
    pub mirror_x: bool,
    pub origin: Vec2,
    pub look_origin: Vec2,
    pub tiles: Vec<IVec2>,
    pub roof_m: f32,
    pub powerhouse: bool,
}

/// Presentation snapshot consumed by the exhaust domain. Sole writer: [`publish_site_operating_frame`].
#[derive(Resource, Clone, Debug, Default)]
pub struct SiteOperatingFrame {
    pub rows: Vec<SiteOperatingRow>,
    pub revision: u64,
}

impl SiteOperatingFrame {
    #[must_use]
    pub fn row(&self, entity: Entity) -> Option<&SiteOperatingRow> {
        self.rows.iter().find(|r| r.entity == entity)
    }
}

/// Chosen load source. Powerhouse wins over generator, which wins over manufacturing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatingRole {
    Powerhouse,
    Generator,
    Manufacturing,
    None,
}

/// Finite actual / positive finite rating, clamped to `[0, 1]`. Invalid inputs stay unknown.
#[must_use]
pub fn load_share(actual: f32, rating: f32) -> Option<f32> {
    if !actual.is_finite() || !rating.is_finite() || rating <= 0.0 {
        return None;
    }
    Some((actual / rating).clamp(0.0, 1.0))
}

/// Pick the site role. Overlap never falls back to a quieter source.
#[must_use]
pub fn operating_role(powerhouse: bool, generator: bool, manufacturing: bool) -> OperatingRole {
    if powerhouse {
        OperatingRole::Powerhouse
    } else if generator {
        OperatingRole::Generator
    } else if manufacturing {
        OperatingRole::Manufacturing
    } else {
        OperatingRole::None
    }
}

/// Load for the chosen role. A silent chosen source stays silent.
#[must_use]
pub fn resolve_operating_load(
    role: OperatingRole,
    turbine_m3s: Option<f32>,
    turbine_rating_m3s: Option<f32>,
    dispatched_mw: Option<f32>,
    plant_rating_mw: Option<f32>,
    throughput: Option<f32>,
    throughput_target: Option<f32>,
) -> Option<f32> {
    match role {
        OperatingRole::Powerhouse => load_share(turbine_m3s?, turbine_rating_m3s?),
        OperatingRole::Generator => load_share(dispatched_mw?, plant_rating_mw?),
        OperatingRole::Manufacturing => {
            let actual = throughput?;
            if !actual.is_finite() {
                return None;
            }
            if actual <= MFG_WORK_THRESHOLD {
                return Some(0.0);
            }
            load_share(actual, throughput_target?)
        }
        OperatingRole::None => Some(0.0),
    }
}

/// FB-1 phase: fire overrides, otherwise Work only for a positive confirmed load.
#[must_use]
pub fn resolve_site_phase(fire: Option<SiteFireStage>, load: Option<f32>) -> VisualActionPhase {
    match fire {
        Some(SiteFireStage::Collapsing) => VisualActionPhase::Destroyed,
        Some(SiteFireStage::Deteriorating) => VisualActionPhase::Damaged,
        Some(SiteFireStage::Disrupted) => VisualActionPhase::Alert,
        _ => {
            if load.is_some_and(|v| v > 0.0) {
                VisualActionPhase::Work
            } else {
                VisualActionPhase::Idle
            }
        }
    }
}

#[must_use]
pub fn incident_from_fire(fire: Option<&SiteFireState>) -> bool {
    fire.is_some_and(|f| f.stage != SiteFireStage::Clear)
}

fn paused(ctrl: Option<&SimControlState>) -> bool {
    ctrl.is_some_and(|c| !c.should_tick())
}

fn look_origin(tiles: &[IVec2]) -> Vec2 {
    let o = tiles
        .iter()
        .copied()
        .min_by_key(|t| (t.y, t.x))
        .unwrap_or_default();
    Vec2::new(o.x as f32 + 0.5, o.y as f32 + 0.5)
}

fn footprint_origin(tiles: &[IVec2]) -> Vec2 {
    tiles
        .iter()
        .copied()
        .reduce(IVec2::min)
        .unwrap_or_default()
        .as_vec2()
}

/// Sole site phase writer. Reads production and fire together and calls `set_phase` once.
pub fn resolve_site_visual_phase(
    ctrl: Option<Res<SimControlState>>,
    flow: Option<Res<PowerFlowBook>>,
    water: Option<Res<SurfaceWaterField>>,
    blueprints: Option<Res<ManufacturingBlueprintRegistry>>,
    mut q: Query<(
        Entity,
        &mut VisualActionState,
        Option<&ManufacturingNode>,
        Option<&PowerPlant>,
        Option<&SiteFireState>,
        Option<&DamBody>,
    )>,
) {
    if paused(ctrl.as_deref()) {
        return;
    }
    for (entity, mut vis, mfg, plant, fire, dam) in &mut q {
        let load = site_load(
            entity,
            mfg,
            plant,
            dam,
            flow.as_deref(),
            water.as_deref(),
            blueprints.as_deref(),
        );
        vis.set_phase(resolve_site_phase(fire.map(|f| f.stage), load));
    }
}

fn site_load(
    entity: Entity,
    mfg: Option<&ManufacturingNode>,
    plant: Option<&PowerPlant>,
    dam: Option<&DamBody>,
    flow: Option<&PowerFlowBook>,
    water: Option<&SurfaceWaterField>,
    blueprints: Option<&ManufacturingBlueprintRegistry>,
) -> Option<f32> {
    let role = operating_role(
        dam.is_some_and(|d| d.powerhouse),
        plant.is_some(),
        mfg.is_some(),
    );
    let turbine = water.and_then(|w| w.dam_flows_of(entity)).map(|f| f.turbine_m3s);
    let rating = water.map(|w| w.hydraulics.turbine_design_m3s);
    let dispatched = flow.and_then(|b| b.building(entity)).map(|b| b.dispatched_mw);
    let plant_rating = plant.map(|p| p.max_output);
    let throughput = mfg.map(|n| n.current_throughput);
    let target = mfg.and_then(|n| {
        blueprints
            .and_then(|b| b.get(n.blueprint_id.as_str()))
            .map(|bp| bp.throughput_target)
    });
    resolve_operating_load(
        role,
        turbine,
        rating,
        dispatched,
        plant_rating,
        throughput,
        target,
    )
}

/// Publish one operating row per planned site after the phase resolver.
pub fn publish_site_operating_frame(
    ctrl: Option<Res<SimControlState>>,
    flow: Option<Res<PowerFlowBook>>,
    water: Option<Res<SurfaceWaterField>>,
    blueprints: Option<Res<ManufacturingBlueprintRegistry>>,
    mut frame: ResMut<SiteOperatingFrame>,
    q: Query<(
        Entity,
        &PlannedSite,
        &ConstructionSite,
        &SiteFootprint,
        Option<&VisualActionState>,
        Option<&ManufacturingNode>,
        Option<&PowerPlant>,
        Option<&SiteFireState>,
        Option<&DamBody>,
        Option<&SitePackagePin>,
    )>,
) {
    if paused(ctrl.as_deref()) {
        return;
    }
    let mut rows = Vec::new();
    for (entity, planned, site, fp, vis, mfg, plant, fire, dam, pin) in &q {
        let load = site_load(
            entity,
            mfg,
            plant,
            dam,
            flow.as_deref(),
            water.as_deref(),
            blueprints.as_deref(),
        );
        let phase = vis
            .map(|v| v.phase)
            .unwrap_or_else(|| resolve_site_phase(fire.map(|f| f.stage), load));
        let tiles = fp.tiles.clone();
        rows.push(SiteOperatingRow {
            entity,
            catalog_id: planned.catalog_id.clone(),
            package_revision: pin.map(|pin| pin.package_revision),
            planned_bounds: (
                IVec2::new(planned.origin.x as i32, planned.origin.z as i32),
                UVec2::new(planned.footprint.width, planned.footprint.depth),
            ),
            phase,
            load,
            incident: incident_from_fire(fire),
            built: site.phase.is_built(),
            quarter_turns: planned.rotation_quarter_turns(),
            mirror_x: planned.placement.as_ref().is_some_and(|p| p.mirror_x),
            origin: footprint_origin(&tiles),
            look_origin: look_origin(&tiles),
            roof_m: 9.0,
            tiles,
            powerhouse: dam.is_some_and(|d| d.powerhouse),
        });
    }
    rows.sort_by_key(|r| r.entity);
    if frame.rows.len() != rows.len()
        || frame.rows.iter().zip(rows.iter()).any(|(a, b)| {
            a.entity != b.entity
                || a.phase != b.phase
                || a.load != b.load
                || a.incident != b.incident
                || a.quarter_turns != b.quarter_turns
                || a.catalog_id != b.catalog_id
                || a.package_revision != b.package_revision
                || a.planned_bounds != b.planned_bounds
        })
    {
        frame.revision = frame.revision.wrapping_add(1);
    }
    frame.rows = rows;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fire_overrides_work_and_recovery_returns_to_load() {
        assert_eq!(
            resolve_site_phase(Some(SiteFireStage::Deteriorating), Some(0.8)),
            VisualActionPhase::Damaged
        );
        assert_eq!(
            resolve_site_phase(Some(SiteFireStage::Clear), Some(0.8)),
            VisualActionPhase::Work
        );
        assert_eq!(
            resolve_site_phase(Some(SiteFireStage::Threatened), Some(0.0)),
            VisualActionPhase::Idle
        );
    }

    #[test]
    fn chosen_source_never_falls_back() {
        let load = resolve_operating_load(
            OperatingRole::Powerhouse,
            Some(0.0),
            Some(80.0),
            Some(400.0),
            Some(650.0),
            Some(12.0),
            Some(12.0),
        );
        assert_eq!(load, Some(0.0));
        assert_eq!(
            resolve_operating_load(
                OperatingRole::Generator,
                None,
                None,
                None,
                Some(650.0),
                Some(12.0),
                Some(12.0),
            ),
            None
        );
    }

    #[test]
    fn missing_rating_is_unknown() {
        assert_eq!(load_share(10.0, 0.0), None);
        assert_eq!(load_share(f32::NAN, 10.0), None);
        assert_eq!(load_share(40.0, 80.0), Some(0.5));
    }

    #[test]
    fn two_dams_keep_independent_turbine_shares() {
        let a = resolve_operating_load(
            OperatingRole::Powerhouse,
            Some(40.0),
            Some(80.0),
            None,
            None,
            None,
            None,
        );
        let b = resolve_operating_load(
            OperatingRole::Powerhouse,
            Some(0.0),
            Some(80.0),
            None,
            None,
            None,
            None,
        );
        assert_eq!(a, Some(0.5));
        assert_eq!(b, Some(0.0));
    }
}
