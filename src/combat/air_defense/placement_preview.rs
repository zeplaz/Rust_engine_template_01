//! AD-7 — radar / interceptor coverage rings while placing (preview only; never mutates sim).

use bevy::prelude::*;

use crate::combat::ballistic_present::CoverageRingPresent;
use crate::combat::ballistics::InterceptorKind;
use crate::construction::{ActiveBuildTool, BuildGhostState};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

use super::coverage::RadarEye;
use super::sites::{RadarKind, RadarSite};
use super::tracks::radar_horizon_m;

/// Ghost coverage rings for the map (sole writer: [`publish_ad_placement_preview_system`]).
#[derive(Resource, Debug, Default, Clone)]
pub struct AirDefensePlacementPreview {
    pub rings: Vec<CoverageRingPresent>,
    /// Nominal vs horizon-clamped range (m) for HUD copy.
    pub range_m: f32,
    pub horizon_m: f32,
    pub catalog_id: Option<String>,
    /// The radar as it would be built here, for the shading of what hills hide from it.
    pub radar: Option<RadarEye>,
}

fn catalog_preview(id: &str) -> Option<(RadarKind, Option<InterceptorKind>, f32, f32)> {
    // (kind, interceptor, range_m, mast_m)
    match id {
        "radar_early_warning_v1" => Some((RadarKind::EarlyWarning, None, 120_000.0, 40.0)),
        "shorad_site_v1" => Some((
            RadarKind::FireControl,
            Some(InterceptorKind::SamShort),
            InterceptorKind::SamShort.max_range_m(),
            12.0,
        )),
        "sam_site_medium_v1" => Some((
            RadarKind::FireControl,
            Some(InterceptorKind::SamMedium),
            InterceptorKind::SamMedium.max_range_m(),
            18.0,
        )),
        "abm_site_v1" => Some((
            RadarKind::FireControl,
            Some(InterceptorKind::AbmTerminal),
            InterceptorKind::AbmTerminal.max_range_m(),
            22.0,
        )),
        _ => None,
    }
}

/// Publish coverage ring at the ghost origin for AD catalog buildings.
pub fn publish_ad_placement_preview_system(
    ghost: Option<Res<BuildGhostState>>,
    tool: Option<Res<ActiveBuildTool>>,
    mut preview: ResMut<AirDefensePlacementPreview>,
) {
    let (Some(ghost), Some(tool)) = (ghost, tool) else {
        if !preview.rings.is_empty() {
            *preview = AirDefensePlacementPreview::default();
        }
        return;
    };
    let Some(origin) = ghost.origin else {
        if !preview.rings.is_empty() {
            *preview = AirDefensePlacementPreview::default();
        }
        return;
    };
    let Some(intent) = tool.building_intent.as_ref() else {
        if !preview.rings.is_empty() {
            *preview = AirDefensePlacementPreview::default();
        }
        return;
    };
    let Some(cid) = intent.catalog_id.as_deref() else {
        if !preview.rings.is_empty() {
            *preview = AirDefensePlacementPreview::default();
        }
        return;
    };
    let Some((kind, ix, range_m, mast_m)) = catalog_preview(cid) else {
        if !preview.rings.is_empty() {
            *preview = AirDefensePlacementPreview::default();
        }
        return;
    };

    let tm = TILE_METRES_GAMEPLAY.max(1e-3);
    let center_m = Vec2::new(
        (origin.x as f32 + 0.5) * tm,
        (origin.z as f32 + 0.5) * tm,
    );
    let target_alt = match kind {
        RadarKind::EarlyWarning => 5_000.0,
        RadarKind::FireControl => 500.0,
    };
    let horizon = radar_horizon_m(mast_m, target_alt);
    let envelope = ix.map(|k| k.max_range_m()).unwrap_or(range_m);
    let drawn = range_m.min(horizon).min(envelope);

    preview.rings = vec![CoverageRingPresent {
        center_m,
        radius_m: drawn,
        ew: matches!(kind, RadarKind::EarlyWarning),
    }];
    // Second ring: full envelope (dashed feel via larger translucent ring in renderer).
    if (envelope - drawn).abs() > 500.0 {
        preview.rings.push(CoverageRingPresent {
            center_m,
            radius_m: envelope,
            ew: false,
        });
    }
    preview.range_m = envelope;
    preview.horizon_m = horizon;
    preview.catalog_id = Some(cid.to_string());
    // Range and mast of the site the tracks will use, not the ring's weapon envelope.
    let site = match ix {
        Some(k) => RadarSite::fire_control(0, k),
        None => RadarSite::early_warning(0),
    };
    preview.radar = Some(RadarEye {
        pos_m: center_m,
        mast_m: site.mast_height_m,
        range_m: site.range_m,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_maps_sam_and_ew() {
        assert!(catalog_preview("radar_early_warning_v1").is_some());
        assert!(catalog_preview("sam_site_medium_v1").is_some());
        assert!(catalog_preview("warehouse_v1").is_none());
    }

    #[test]
    fn horizon_shrinks_drawn_range_on_low_mast() {
        let low = radar_horizon_m(5.0, 50.0);
        let high = radar_horizon_m(80.0, 5_000.0);
        assert!(high > low);
    }
}
