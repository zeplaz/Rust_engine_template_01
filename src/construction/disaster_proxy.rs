//! DISASTER-PROXY — cheap hydro/fire → integrity / demolish (construction funnel).

use bevy::prelude::*;

use super::demolish::{
    destructible_stage_from_integrity, execute_demolish_at_tile, DestructibleDamage,
    DestructibleDamageStage, SiteColumnIntegrity, DESTRUCTIBLE_COLLAPSE_INTEGRITY,
};
use super::destruction::DamageCause;
use super::structural_role::{SiteStructuralRoles, StructuralRole};
use crate::economy::activation::BuildingDefinitionRef;
use crate::render::pixel_world::{DestructionMaskBook, MASK_DAMAGED, MASK_DESTROYED};
use crate::strategic::{
    BuildSiteTile, ConstructionSite, PlannedSite, SiteFootprint, TileOccupationBook,
    VoxelOccupationBook, VoxelOccupationConfig,
};
use crate::systems::water::WaterTileProbe;
#[cfg(test)]
use crate::systems::water::SurfaceWaterField;

/// Depth (m) over a Foundation/Column tile that starts flood integrity loss.
pub const FLOOD_FOUNDATION_DEPTH_M: f32 = 1.0;

/// Freshwater density for the VD-4 dynamic-pressure term (kg/m³).
pub const FLOOD_WATER_DENSITY_KG_M3: f32 = 1000.0;

/// Dynamic pressure (Pa = ½ρv²) that counts as **1 m** of extra equivalent depth.
/// ~5 kPa ≈ 3.2 m/s; breach waves (several m/s) therefore hit much harder than still water.
pub const FLOOD_FLOW_REF_PA: f32 = 5_000.0;

/// Queue of site origins to demolish after disaster proxies trip Collapsed.
#[derive(Resource, Debug, Default)]
pub struct StructuralCollapseQueue {
    pub tiles: Vec<BuildSiteTile>,
    pub collapsed: u64,
}

/// Equivalent depth (m) from standing depth + VD-4 flow force ½ρ|v|².
#[must_use]
pub fn flood_effective_depth_m(depth_m: f32, speed_mps: f32) -> f32 {
    let v = speed_mps.max(0.0);
    let q_pa = 0.5 * FLOOD_WATER_DENSITY_KG_M3 * v * v;
    let flow_depth = (q_pa / FLOOD_FLOW_REF_PA).clamp(0.0, 4.0);
    depth_m.max(0.0) + flow_depth
}

/// Integrity remaining for one flooded load-bearing column (1 = dry-safe, 0 = failed).
///
/// VD-4: `speed_mps` raises effective depth via ½ρv² so breach-path flow damages more than
/// still water at the same depth.
#[must_use]
pub fn flood_column_integrity(depth_m: f32, speed_mps: f32) -> f32 {
    let effective = flood_effective_depth_m(depth_m, speed_mps);
    if effective < FLOOD_FOUNDATION_DEPTH_M {
        return 1.0;
    }
    (1.0 - ((effective - FLOOD_FOUNDATION_DEPTH_M) / 2.0).clamp(0.0, 1.0)).clamp(0.0, 1.0)
}

/// Water a footprint tile `t` stands in: the deepest water (m) and fastest current (m/s) on the
/// tile and on its outside neighbours. The water sim treats a standing building as an obstacle
/// (DW-4: it flows round it until it tops the roof), so the building's own tiles read dry while a
/// flood presses on its walls; the load comes from the water against them.
pub fn flood_at_footprint_tile(
    water: &WaterTileProbe,
    t: IVec2,
    footprint: &std::collections::HashSet<IVec2>,
) -> (f32, f32) {
    let mut depth = water.depth_m(t);
    let mut speed = water.flow(t).length();
    for d in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
        let n = t + d;
        if footprint.contains(&n) {
            continue;
        }
        depth = depth.max(water.depth_m(n));
        speed = speed.max(water.flow(n).length());
    }
    (depth, speed)
}

/// Columns only take the VD-4 flow term (breach wave); standing depth still hits Foundations
/// first so the span cascade remains the still-water path.
#[must_use]
fn role_takes_flood_at(role: StructuralRole, speed_mps: f32) -> bool {
    match role {
        StructuralRole::Foundation => true,
        StructuralRole::Column => speed_mps >= 0.5,
        _ => false,
    }
}

/// Cached footprint membership and the tiles a flood sample actually reads.
#[derive(Default)]
pub struct FloodFootprintCache {
    sites: std::collections::HashMap<Entity, FloodSiteGeom>,
    by_tile: std::collections::HashMap<IVec2, Vec<Entity>>,
}

pub(crate) struct FloodSiteGeom {
    tiles: Vec<IVec2>,
    roles: Vec<StructuralRole>,
    set: std::collections::HashSet<IVec2>,
    probes: Vec<IVec2>,
}

fn flood_probe_tiles(tiles: &[IVec2], set: &std::collections::HashSet<IVec2>) -> Vec<IVec2> {
    let mut probes = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for &tile in tiles {
        if seen.insert(tile) {
            probes.push(tile);
        }
        for delta in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
            let neighbour = tile + delta;
            if set.contains(&neighbour) || !seen.insert(neighbour) {
                continue;
            }
            probes.push(neighbour);
        }
    }
    probes
}

fn refresh_flood_cache(
    cache: &mut FloodFootprintCache,
    sites: &Query<
        (
            Entity,
            &SiteFootprint,
            &PlannedSite,
            &SiteStructuralRoles,
            &mut DestructibleDamage,
            Option<&mut SiteColumnIntegrity>,
        ),
        Without<super::dam_barrier::DamBody>,
    >,
) {
    let mut live = std::collections::HashSet::new();
    let mut cacheable = 0usize;
    for (entity, footprint, planned, roles, _, _) in sites.iter() {
        if super::preview_commit_guard::building_may_occupy_water(planned.catalog_id.as_deref()) {
            continue;
        }
        cacheable += 1;
        let _ = (entity, footprint, roles);
    }
    let mut dirty = cache.sites.len() != cacheable;
    for (entity, footprint, planned, roles, _, _) in sites.iter() {
        live.insert(entity);
        if super::preview_commit_guard::building_may_occupy_water(planned.catalog_id.as_deref()) {
            if cache.sites.remove(&entity).is_some() {
                dirty = true;
            }
            continue;
        }
        let stale = cache.sites.get(&entity).is_none_or(|geom| {
            geom.tiles != footprint.tiles || geom.roles != roles.roles
        });
        if stale {
            dirty = true;
            let set: std::collections::HashSet<IVec2> = footprint.tiles.iter().copied().collect();
            let probes = flood_probe_tiles(&footprint.tiles, &set);
            cache.sites.insert(
                entity,
                FloodSiteGeom {
                    tiles: footprint.tiles.clone(),
                    roles: roles.roles.clone(),
                    set,
                    probes,
                },
            );
        }
    }
    cache.sites.retain(|entity, _| live.contains(entity));
    if !dirty && cache.by_tile.is_empty() && !cache.sites.is_empty() {
        dirty = true;
    }
    if !dirty {
        return;
    }
    cache.by_tile.clear();
    for (entity, geom) in &cache.sites {
        for &tile in &geom.probes {
            cache.by_tile.entry(tile).or_default().push(*entity);
        }
    }
}

/// Flood over Foundation tiles → per-column integrity (VD-3) + stage ladder; terminal → queue.
///
/// Only **wet** foundation columns lose integrity. Cascade (span-local) then drops the walls
/// those foundations support — a single flooded corner does not nuke the whole footprint.
/// Footprint membership is cached; a dry site is not rescanned until water reaches one of
/// its sample tiles.
pub fn flood_foundation_integrity_proxy_system(
    water: WaterTileProbe,
    mut mask: Option<ResMut<DestructionMaskBook>>,
    mut queue: ResMut<StructuralCollapseQueue>,
    clock: Res<crate::systems::sim_control::SimStepClock>,
    mut sites: Query<
        (
            Entity,
            &SiteFootprint,
            &PlannedSite,
            &SiteStructuralRoles,
            &mut DestructibleDamage,
            Option<&mut SiteColumnIntegrity>,
        ),
        // DF-8 / §8: a dam's damage is its `DamBody` (voxel integrity, leak, erosion) — never
        // whole-site demolish from a wet foundation.
        Without<super::dam_barrier::DamBody>,
    >,
    mut cache: Local<FloodFootprintCache>,
) {
    if !water.seeded() {
        return;
    }
    refresh_flood_cache(&mut cache, &sites);
    let mut wet_sites = std::collections::HashSet::new();
    water.for_each_seeded_cell(|tile, depth, speed| {
        if flood_effective_depth_m(depth, speed) < FLOOD_FOUNDATION_DEPTH_M {
            return;
        }
        if let Some(entities) = cache.by_tile.get(&tile) {
            wet_sites.extend(entities.iter().copied());
        }
    });
    if wet_sites.is_empty() {
        return;
    }
    let dt_micros = clock.step_micros.saturating_mul(u64::from(clock.due));
    for (entity, fp, planned, roles, mut dmg, columns) in &mut sites {
        if !wet_sites.contains(&entity) {
            continue;
        }
        // Same rule as placement (`preview_commit_guard`): a building allowed to stand in water
        // (port, intake, rig, weir…) has a wet foundation by design, so wetness is not damage.
        if super::preview_commit_guard::building_may_occupy_water(planned.catalog_id.as_deref()) {
            continue;
        }
        let n = fp.tiles.len().min(roles.roles.len());
        if n == 0 {
            continue;
        }

        let mut wet_load_bearing = 0u32;
        let mut max_effective = 0.0f32;
        let owned;
        let set = if let Some(geom) = cache.sites.get(&entity) {
            &geom.set
        } else {
            owned = fp.tiles.iter().copied().collect::<std::collections::HashSet<_>>();
            &owned
        };

        if let Some(mut cols) = columns {
            cols.ensure_len(fp.tiles.len().max(n));
            for i in 0..n {
                let t = fp.tiles[i];
                let (depth, speed) = flood_at_footprint_tile(&water, t, set);
                if !role_takes_flood_at(roles.roles[i], speed) {
                    continue;
                }
                let effective = flood_effective_depth_m(depth, speed);
                max_effective = max_effective.max(effective);
                let integrity = flood_column_integrity(depth, speed);
                // Standing depth gate OR flow-equivalent depth (breach wave on a shallow pad).
                if effective < FLOOD_FOUNDATION_DEPTH_M {
                    continue;
                }
                wet_load_bearing = wet_load_bearing.saturating_add(1);
                let to = cols.columns[i].min(integrity);
                dmg.causes.set(DamageCause::Flood, &mut cols.columns, i, to);
                if let Some(mask) = mask.as_mut() {
                    if cols.columns[i] <= DESTRUCTIBLE_COLLAPSE_INTEGRITY {
                        mask.mark_tile(t.x, t.y, MASK_DESTROYED);
                    } else if cols.columns[i] < 0.98 {
                        mask.mark_tile(t.x, t.y, MASK_DAMAGED);
                    }
                }
            }
            if wet_load_bearing == 0 {
                continue;
            }
            // Stage ladder follows Foundations (Columns fall via cascade unless a flow wave
            // hit them directly).
            let load_mean = {
                let mut sum = 0.0f32;
                let mut count = 0u32;
                for i in 0..n {
                    if roles.roles[i] != StructuralRole::Foundation {
                        continue;
                    }
                    sum += cols.columns[i];
                    count = count.saturating_add(1);
                }
                if count == 0 {
                    1.0
                } else {
                    sum / count as f32
                }
            };
            let target =
                destructible_stage_from_integrity(load_mean, DESTRUCTIBLE_COLLAPSE_INTEGRITY);
            dmg.advance_toward(target, dt_micros);
            // Whole-site demolish only after the staged ladder reaches Collapsed. Partial
            // corner loss (load_mean still high) never reaches terminal — span cascade
            // alone presents the local failure.
            if dmg.stage.is_terminal() {
                queue.tiles.push(planned.origin);
            }
        } else {
            // No column book yet (roles just spawned): staged whole-site path until columns exist.
            let mut wet_tiles: Vec<IVec2> = Vec::new();
            for i in 0..n {
                let t = fp.tiles[i];
                let (d, speed) = flood_at_footprint_tile(&water, t, set);
                if !role_takes_flood_at(roles.roles[i], speed) {
                    continue;
                }
                let effective = flood_effective_depth_m(d, speed);
                if effective >= FLOOD_FOUNDATION_DEPTH_M {
                    max_effective = max_effective.max(effective);
                    wet_tiles.push(t);
                }
            }
            if wet_tiles.is_empty() {
                continue;
            }
            let integrity = flood_column_integrity(max_effective, 0.0);
            let target = destructible_stage_from_integrity(integrity, DESTRUCTIBLE_COLLAPSE_INTEGRITY);
            let mut nominal = [dmg.stage.nominal_integrity()];
            dmg.advance_toward(target, dt_micros);
            let to = dmg.stage.nominal_integrity();
            dmg.causes.set(DamageCause::Flood, &mut nominal, 0, to);
            if dmg.stage.rank() >= DestructibleDamageStage::Compromised.rank() {
                if let Some(mask) = mask.as_mut() {
                    for t in &wet_tiles {
                        mask.mark_tile(t.x, t.y, MASK_DESTROYED);
                    }
                }
            }
            if dmg.stage.is_terminal() {
                queue.tiles.push(planned.origin);
            }
        }
    }
}

/// Drain [`StructuralCollapseQueue`] through [`execute_demolish_at_tile`].
pub fn apply_structural_collapse_demolish(
    mut commands: Commands,
    mut queue: ResMut<StructuralCollapseQueue>,
    mut occupation: Option<ResMut<TileOccupationBook>>,
    mut voxel_occupation: Option<ResMut<VoxelOccupationBook>>,
    voxel_cfg: Option<Res<VoxelOccupationConfig>>,
    mut destruction_mask: Option<ResMut<DestructionMaskBook>>,
    sites: Query<(
        Entity,
        &ConstructionSite,
        &PlannedSite,
        &SiteFootprint,
        Option<&BuildingDefinitionRef>,
    )>,
) {
    if queue.tiles.is_empty() {
        return;
    }
    let commit_auth = voxel_cfg
        .as_ref()
        .is_some_and(|c| c.commit_authority_enabled);
    let tiles = std::mem::take(&mut queue.tiles);
    let mut seen = std::collections::HashSet::new();
    for tile in tiles {
        let key = (tile.x, tile.z);
        if !seen.insert(key) {
            continue;
        }
        let (n, _) = execute_demolish_at_tile(
            &mut commands,
            tile,
            &sites,
            occupation.as_deref_mut(),
            voxel_occupation.as_deref_mut(),
            commit_auth,
            destruction_mask.as_deref_mut(),
            super::destruction::DestroyCause::Structural,
        );
        if n > 0 {
            queue.collapsed = queue.collapsed.saturating_add(u64::from(n));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disaster_proxy_fire_path_uses_demolish_funnel() {
        let fire = include_str!("../systems/fire/entity_exposure.rs");
        let prod = fire.split_once("#[cfg(test)]").map_or(fire, |(p, _)| p);
        assert!(prod.contains("execute_demolish_at_tile"));
        assert!(prod.contains("FireCollapseQueue"));
    }

    /// Each `app.update()` is one whole sim second (`due = 1`).
    fn one_second_clock() -> crate::systems::sim_control::SimStepClock {
        let mut c = crate::systems::sim_control::SimStepClock::default();
        c.step_micros = 1_000_000;
        c.due = 1;
        c
    }

    fn flooded_app(catalog: Option<&str>, dam: bool) -> (App, Entity) {
        use crate::strategic::{FootprintTiles, LayerType, SiteArchetype, SiteId};
        let mut app = App::new();
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, 4, 4, vec![0.0; 16], 0.0);
        field.depth_m.fill(3.0); // well over FLOOD_FOUNDATION_DEPTH_M + 2 m gate
        app.insert_resource(field);
        app.init_resource::<StructuralCollapseQueue>();
        app.insert_resource(one_second_clock());
        let tile = IVec2::new(1, 1);
        let origin = BuildSiteTile { x: 1, z: 1 };
        let mut e = app.world_mut().spawn((
            PlannedSite {
                site_id: SiteId(7),
                origin,
                footprint: FootprintTiles { width: 1, depth: 1 },
                archetype: SiteArchetype::Factory,
                layer: LayerType::Surface,
                catalog_id: catalog.map(str::to_string),
                placement: None,
            },
            SiteFootprint { tiles: vec![tile], layer: LayerType::Surface },
            SiteStructuralRoles { roles: vec![StructuralRole::Foundation] },
            DestructibleDamage::default(),
        ));
        if dam {
            e.insert(super::super::dam_barrier::DamBody::default());
        }
        let id = e.id();
        app.add_systems(Update, flood_foundation_integrity_proxy_system);
        (app, id)
    }

    /// The water sim flows round a standing building, so its own tile reads dry: deep water
    /// against its walls still brings it down.
    #[test]
    fn a_flood_against_the_walls_brings_down_a_dry_floored_house() {
        let (mut app, _) = flooded_app(Some("factory_light_v1"), false);
        {
            let mut f = app.world_mut().resource_mut::<SurfaceWaterField>();
            let i = f.idx(1, 1);
            f.depth_m[i] = 0.0; // the obstacle cell itself
        }
        for _ in 0..8 {
            app.update();
        }
        assert!(!app.world().resource::<StructuralCollapseQueue>().tiles.is_empty(), "the flood round it fells it");
    }

    /// CLOSE-D1: ordinary buildings still fail on a deep wet foundation.
    #[test]
    fn close_d1_flood_collapses_ordinary_site() {
        let (mut app, _) = flooded_app(Some("factory_light_v1"), false);
        app.update();
        // D-8: first frame only scars; collapse is staged, not a one-frame vanish.
        assert!(app.world().resource::<StructuralCollapseQueue>().tiles.is_empty());
        for _ in 0..6 {
            app.update();
        }
        assert!(!app.world().resource::<StructuralCollapseQueue>().tiles.is_empty());
    }

    /// D-2 + D-8 end to end: an ordinary building gets default roles, deep water walks it
    /// Scarred -> Compromised -> Collapsed, the cascade marks its walls, and the collapse goes
    /// through `StructuralCollapseQueue` -> `execute_demolish_at_tile` (entity despawned).
    #[test]
    fn d2_d8_ordinary_building_flood_stages_cascade_and_funnel_collapse() {
        use crate::construction::structural_cascade::cascade_mask_from_roles_system;
        use crate::strategic::{
            ConstructionSite, FootprintTiles, LayerType, SiteArchetype, SiteConstructionPhase,
            SiteId,
        };
        let mut app = App::new();
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, 8, 8, vec![0.0; 64], 0.0);
        field.depth_m.fill(3.0);
        app.insert_resource(field);
        app.init_resource::<StructuralCollapseQueue>();
        app.init_resource::<crate::construction::StructuralCascadeDump>();
        app.insert_resource(one_second_clock());
        let mut mask = DestructionMaskBook::default();
        mask.ensure_size(16, 16);
        app.insert_resource(mask);
        // 3x3 house: corners Foundation, edges Column, centre Facade.
        let tiles: Vec<IVec2> = (1..4)
            .flat_map(|y| (1..4).map(move |x| IVec2::new(x, y)))
            .collect();
        let mut roles = SiteStructuralRoles::default();
        roles.ensure_building_default(&tiles);
        assert!(roles.roles.contains(&StructuralRole::Foundation));
        assert!(roles.roles.contains(&StructuralRole::Column));
        let site = app
            .world_mut()
            .spawn((
                ConstructionSite {
                    site_id: 9,
                    owner: Entity::PLACEHOLDER,
                    archetype: SiteArchetype::Factory,
                    phase: SiteConstructionPhase::default(),
                    operational_readiness: 1.0,
                },
                PlannedSite {
                    site_id: SiteId(9),
                    origin: BuildSiteTile { x: 1, z: 1 },
                    footprint: FootprintTiles { width: 3, depth: 3 },
                    archetype: SiteArchetype::Factory,
                    layer: LayerType::Surface,
                    catalog_id: Some("factory_light_v1".to_string()),
                    placement: None,
                },
                SiteFootprint {
                    tiles: tiles.clone(),
                    layer: LayerType::Surface,
                },
                roles,
                DestructibleDamage::default(),
                SiteColumnIntegrity::full(tiles.len()),
            ))
            .id();
        app.add_systems(
            Update,
            (
                flood_foundation_integrity_proxy_system,
                cascade_mask_from_roles_system,
                apply_structural_collapse_demolish,
            )
                .chain(),
        );
        let mut seen = Vec::new();
        for _ in 0..8 {
            app.update();
            if let Some(d) = app.world().get::<DestructibleDamage>(site) {
                seen.push(d.stage);
                if d.stage == DestructibleDamageStage::Compromised {
                    // Span cascade marks an edge column while the house still stands.
                    assert_eq!(
                        app.world().resource::<DestructionMaskBook>().cell(2, 1),
                        MASK_DESTROYED
                    );
                }
            }
            if app.world().get_entity(site).is_err() {
                break;
            }
        }
        assert!(seen.contains(&DestructibleDamageStage::Scarred), "{seen:?}");
        assert!(seen.contains(&DestructibleDamageStage::Compromised), "{seen:?}");
        assert!(app.world().get_entity(site).is_err(), "collapse must despawn via the funnel");
        assert!(app.world().resource::<StructuralCollapseQueue>().collapsed >= 1);
        assert!(app.world().resource::<crate::construction::StructuralCascadeDump>().tiles_marked >= 1);
    }

    /// CLOSE-D1: water-legal buildings (placement rule) and dams (DamBody owns damage) are not
    /// demolished for standing in water.
    #[test]
    fn close_d1_flood_skips_water_structures_and_dams() {
        for (catalog, dam) in [(Some("harbor_v1"), false), (Some("dam_embankment_v1"), true)] {
            let (mut app, _) = flooded_app(catalog, dam);
            app.update();
            assert!(
                app.world().resource::<StructuralCollapseQueue>().tiles.is_empty(),
                "{catalog:?} must not collapse from a wet foundation"
            );
        }
    }

    #[test]
    fn disaster_proxy_flood_gate_constant_positive() {
        assert!(FLOOD_FOUNDATION_DEPTH_M > 0.0);
    }

    #[test]
    fn vd4_flow_force_hurts_more_than_still_water() {
        let still = flood_column_integrity(1.5, 0.0);
        let flowing = flood_column_integrity(1.5, 4.0); // ~8 kPa → +1.6 m equivalent
        assert!(flowing < still, "flowing={flowing} still={still}");
        assert!(flood_column_integrity(0.5, 0.0) >= 0.999, "shallow still water is safe");
        // Shallow but fast breach wave can still damage (effective depth ≥ gate).
        assert!(flood_column_integrity(0.5, 5.0) < 0.95);
        let q = 0.5 * FLOOD_WATER_DENSITY_KG_M3 * 3.2 * 3.2;
        assert!((flood_effective_depth_m(0.0, 3.2) - q / FLOOD_FLOW_REF_PA).abs() < 1e-3);
    }

    /// VD-3: flooding one foundation corner damages that column only; the site is not queued
    /// for whole-pad demolish while other foundations stay dry.
    #[test]
    fn vd3_partial_corner_flood_does_not_queue_whole_site() {
        use crate::strategic::{FootprintTiles, LayerType, SiteArchetype, SiteId};
        let mut app = App::new();
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, 8, 8, vec![0.0; 64], 0.0);
        // Only SW corner tile is deep.
        let i = field.idx(1, 1);
        field.depth_m[i] = 3.0;
        app.insert_resource(field);
        app.init_resource::<StructuralCollapseQueue>();
        app.insert_resource(one_second_clock());
        let tiles: Vec<IVec2> = (1..4)
            .flat_map(|y| (1..4).map(move |x| IVec2::new(x, y)))
            .collect();
        let mut roles = SiteStructuralRoles::default();
        roles.ensure_building_default(&tiles);
        let site = app
            .world_mut()
            .spawn((
                PlannedSite {
                    site_id: SiteId(3),
                    origin: BuildSiteTile { x: 1, z: 1 },
                    footprint: FootprintTiles { width: 3, depth: 3 },
                    archetype: SiteArchetype::Factory,
                    layer: LayerType::Surface,
                    catalog_id: Some("factory_light_v1".into()),
                    placement: None,
                },
                SiteFootprint {
                    tiles: tiles.clone(),
                    layer: LayerType::Surface,
                },
                roles,
                DestructibleDamage::default(),
                SiteColumnIntegrity::full(tiles.len()),
            ))
            .id();
        app.add_systems(Update, flood_foundation_integrity_proxy_system);
        for _ in 0..6 {
            app.update();
        }
        assert!(
            app.world().resource::<StructuralCollapseQueue>().tiles.is_empty(),
            "partial corner flood must not demolish the whole pad"
        );
        // SW foundation column is the wet one.
        let sw = tiles.iter().position(|t| *t == IVec2::new(1, 1)).unwrap();
        let cols = app.world().get::<SiteColumnIntegrity>(site).expect("cols");
        assert!(cols.columns[sw] < 0.5, "wet corner column should be damaged");
        let ne = tiles.iter().position(|t| *t == IVec2::new(3, 3)).unwrap();
        assert!(cols.columns[ne] > 0.9, "dry corner stays intact");
    }

    /// 3x3 house on a dry floor, 0.4 m of water all round it flowing at `speed_mps` along x.
    fn walled_house_after_six_seconds(speed_mps: f32) -> (App, Entity) {
        use crate::strategic::{FootprintTiles, LayerType, SiteArchetype, SiteId};
        let tiles: Vec<IVec2> = (1..4)
            .flat_map(|y| (1..4).map(move |x| IVec2::new(x, y)))
            .collect();
        let mut field = SurfaceWaterField::default();
        field.allocate(0, 0, 8, 8, vec![0.0; 64], 0.0);
        for y in 0..8u32 {
            for x in 0..8u32 {
                if tiles.contains(&IVec2::new(x as i32, y as i32)) {
                    continue;
                }
                let i = field.idx(x, y);
                field.depth_m[i] = 0.4;
                field.qx_m3s[i] = speed_mps * 0.4 * field.dx_m.max(1.0);
            }
        }
        let mut app = App::new();
        app.insert_resource(field);
        app.init_resource::<StructuralCollapseQueue>();
        app.insert_resource(one_second_clock());
        let mut roles = SiteStructuralRoles::default();
        roles.ensure_building_default(&tiles);
        let site = app
            .world_mut()
            .spawn((
                PlannedSite {
                    site_id: SiteId(11),
                    origin: BuildSiteTile { x: 1, z: 1 },
                    footprint: FootprintTiles { width: 3, depth: 3 },
                    archetype: SiteArchetype::Factory,
                    layer: LayerType::Surface,
                    catalog_id: Some("factory_light_v1".into()),
                    placement: None,
                },
                SiteFootprint {
                    tiles: tiles.clone(),
                    layer: LayerType::Surface,
                },
                roles,
                DestructibleDamage::default(),
                SiteColumnIntegrity::full(tiles.len()),
            ))
            .id();
        app.add_systems(Update, flood_foundation_integrity_proxy_system);
        for _ in 0..6 {
            app.update();
        }
        (app, site)
    }

    #[test]
    fn a_flood_against_the_walls_damages_when_shallow_and_fast_but_not_when_still() {
        let (fast, site) = walled_house_after_six_seconds(4.0);
        let cols = fast.world().get::<SiteColumnIntegrity>(site).expect("cols");
        assert!(cols.columns.iter().any(|c| *c < 0.85), "{:?}", cols.columns);
        let stage = fast.world().get::<DestructibleDamage>(site).expect("damage").stage;
        assert_ne!(stage, DestructibleDamageStage::Intact);

        let (still, site) = walled_house_after_six_seconds(0.0);
        let cols = still.world().get::<SiteColumnIntegrity>(site).expect("cols");
        assert!(cols.columns.iter().all(|c| *c >= 1.0), "{:?}", cols.columns);
        let stage = still.world().get::<DestructibleDamage>(site).expect("damage").stage;
        assert_eq!(stage, DestructibleDamageStage::Intact);
        assert!(still.world().resource::<StructuralCollapseQueue>().tiles.is_empty());
    }
}
