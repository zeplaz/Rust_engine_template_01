//! D-3 / DEBRIS-FX — dust that lingers and fades: one book, two sources, one render path.
//!
//! * **Blast:** every detonation throws a dust column over its crater (sim record
//!   [`crate::construction::BlastCraterBook`] `recent`).
//! * **Collapse:** a site that starts its visible collapse
//!   ([`crate::construction::CollapsePending`]), every site the demolish funnel announces
//!   destroyed ([`crate::construction::SiteDestroyed`], only for causes that leave wreckage: an
//!   undone placement, a teardown or a cancelled build raise no dust) and every dam column that
//!   fails ([`crate::construction::DamBody`] column integrity at the collapse bar). Collapse
//!   dust is tinted by the structure's material (concrete grey, brick red-brown, timber brown,
//!   earth for the dam) through the smoke tint channel of the particle row
//!   ([`super::pack::encode_smoke_tint`]).
//!
//! Presentation appends smoke-class rows into the shared [`WorldFireParticleFrame`] after the
//! fire build, through the same `smoke_puff` animation the fire's lingering smoke uses. Rows
//! follow the particle convention of `particle_anim`: `xy` = tile position (tile units), height
//! drawn as an oblique lift carried in `ember_class_radius_smoke.w`, so the voxel and tactical
//! views draw it with no new pipeline.

use std::collections::HashSet;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::blast_burst::blast_burst_rows;
use super::pack::encode_smoke_tint;
use super::particle_anim::{smoke_puff, FireAnim};
use crate::combat::{member_heading, Formation, FormationMember, MemberDamage};
use crate::construction::{CollapsePending, SiteDestroyed, SiteMaterial};
use crate::economy::logistics::orders::LogisticsOrderSimRes;
use crate::entities::components::Waypoints;
use crate::gui::ReducedMotionSettings;
use crate::presentation::formation_view::{body_family, living_member_set};
use crate::presentation::vehicle_voxel_mesher::DamageLook;
use crate::presentation::{
    InDepotShed, ParkedHeading, TruckPresentation, TruckVoxelDraw, VehicleMeshState, VehicleRoleTable, VehicleVoxelMesh,
    VehicleVoxelMeshCatalog,
};
use crate::render::pixel_world::{motion_still, vehicle_draw_heading};
use crate::render::WorldFireParticleFrame;
use crate::strategic::{ConstructionSite, SiteFootprint};
use crate::systems::navigation::RoadVehicleKinematics;
use crate::systems::sim_control::SimTimeMicros;
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;

/// How long blast dust lingers (s, wall clock).
pub const BLAST_DUST_S: f32 = 12.0;
/// How long collapse dust lingers (s, wall clock): a few seconds, shorter than a blast column.
pub const COLLAPSE_DUST_S: f32 = 6.0;
/// Puffs per blast (spread over the crater disk).
const PUFFS_PER_BLAST: u32 = 18;
/// Puffs per collapsed site / failed dam column.
const PUFFS_PER_COLLAPSE: u32 = 12;
/// Collapses can come in bursts (a dam span, a chain of burning sites): wider live window.
const MAX_LIVE_DUST: usize = 48;
/// Rows all bursts may add in one frame, beside the budget of ordinary fires: that one is small
/// and would cut a burst off after its sparks.
const BURST_ROWS_MAX: usize = 1500;
/// Dust thickens over this time instead of standing there at once.
const DUST_RISES_S: f32 = 0.5;

#[derive(Clone, Copy, Debug)]
struct DustBlast {
    centre_tiles: Vec2,
    radius_tiles: f32,
    born_s: f32,
    seed: u32,
    life_s: f32,
    puffs: u32,
    /// True blast radius (m) of a detonation; 0 for a collapse, which has no burst.
    burst_m: f32,
    /// Material of the collapsed structure; `None` = plain grey (blast column).
    tint: Option<SiteMaterial>,
}

/// Recent blasts still dusting (render-side memory).
#[derive(Resource, Default, Debug)]
pub struct BlastDustBook {
    live: Vec<DustBlast>,
    cursor: u64,
    /// Run-total dust columns raised by detonations (dump counter).
    pub blast_spawns: u64,
    /// Run-total dust columns raised by collapses: site collapse, destroyed site, failed dam
    /// column (dump counter).
    pub collapse_spawns: u64,
}

impl BlastDustBook {
    fn push(&mut self, d: DustBlast) {
        self.live.push(d);
        if self.live.len() > MAX_LIVE_DUST {
            self.live.remove(0);
        }
    }

    fn push_blast(&mut self, d: DustBlast) {
        self.blast_spawns = self.blast_spawns.saturating_add(1);
        self.push(d);
    }

    fn push_collapse(&mut self, d: DustBlast) {
        self.collapse_spawns = self.collapse_spawns.saturating_add(1);
        self.push(d);
    }

    /// Dust columns currently lingering.
    #[must_use]
    pub fn live_count(&self) -> usize {
        self.live.len()
    }

    /// DX-5: fresh blast / collapse cores for the GPU heat mask (tile centre, radius tiles, strength).
    #[must_use]
    pub fn heat_cores(&self, now_s: f32) -> Vec<(Vec2, f32, f32)> {
        self.live
            .iter()
            .filter_map(|b| {
                let age = ((now_s - b.born_s) / b.life_s).clamp(0.0, 1.0);
                // Fresh cores are hottest; fade with age (blast dust still shimmers early).
                let strength = (1.0 - age).powf(1.25);
                (strength > 0.05).then_some((b.centre_tiles, b.radius_tiles, strength))
            })
            .collect()
    }
}

/// Dust disk (centre in tile units, radius in tiles) over a footprint: the tile-centre centroid
/// and half the larger bounding extent. `None` for an empty footprint.
#[must_use]
pub fn footprint_dust_disk(tiles: &[IVec2]) -> Option<(Vec2, f32)> {
    let first = *tiles.first()?;
    let (mut lo, mut hi) = (first, first);
    for t in tiles {
        lo = lo.min(*t);
        hi = hi.max(*t);
    }
    let centre = (lo.as_vec2() + hi.as_vec2()) * 0.5 + Vec2::splat(0.5);
    let extent = (hi - lo + IVec2::ONE).max_element() as f32;
    Some((centre, (extent * 0.5).max(1.0)))
}

fn collapse_seed(centre: Vec2) -> u32 {
    (centre.x.floor() as i32 as u32).wrapping_mul(73_856_093)
        ^ (centre.y.floor() as i32 as u32).wrapping_mul(19_349_663)
}

/// Collapse dust source: sites that start collapsing, sites the funnel announces destroyed, and
/// dam columns that fail. Reads sim components and the destroyed-site message only; the next
/// [`append_blast_dust_particles`] draws what lands in the book.
pub fn detect_collapse_dust(
    time: Res<Time>,
    starting: Query<(&SiteFootprint, &ConstructionSite), Added<CollapsePending>>,
    mut destroyed: MessageReader<SiteDestroyed>,
    dams: Query<(Entity, &crate::construction::DamBody, &SiteFootprint)>,
    mut book: ResMut<BlastDustBook>,
    mut failed: Local<HashSet<(Entity, usize)>>,
) {
    let now = time.elapsed_secs();
    let mut collapse_dust = |tiles: &[IVec2], material: SiteMaterial, salt: u32| {
        if let Some((centre_tiles, radius_tiles)) = footprint_dust_disk(tiles) {
            book.push_collapse(DustBlast {
                centre_tiles,
                radius_tiles,
                born_s: now,
                seed: collapse_seed(centre_tiles) ^ salt,
                life_s: COLLAPSE_DUST_S,
                puffs: PUFFS_PER_COLLAPSE,
                    burst_m: 0.0,
                tint: Some(material),
            });
        }
    };
    for (fp, site) in &starting {
        collapse_dust(&fp.tiles, SiteMaterial::of_archetype(site.archetype), 0x1111);
    }
    for ev in destroyed.read() {
        if ev.leaves_wreckage() {
            collapse_dust(&ev.tiles, ev.material, 0);
        }
    }
    failed.retain(|(e, _)| dams.contains(*e));
    let bar = crate::construction::DESTRUCTIBLE_COLLAPSE_INTEGRITY;
    for (e, body, fp) in &dams {
        for (i, (tile, integrity)) in fp.tiles.iter().zip(&body.column_integrity).enumerate() {
            if *integrity <= bar && failed.insert((e, i)) {
                let centre_tiles = tile.as_vec2() + Vec2::splat(0.5);
                book.push_collapse(DustBlast {
                    centre_tiles,
                    radius_tiles: 1.5,
                    born_s: now,
                    seed: collapse_seed(centre_tiles) ^ i as u32,
                    life_s: COLLAPSE_DUST_S,
                    puffs: PUFFS_PER_COLLAPSE,
                    burst_m: 0.0,
                    tint: Some(SiteMaterial::Earth),
                });
            }
        }
    }
}

/// Puffs over one lost engine.
const PUFFS_PER_ENGINE: u32 = 3;

/// The formation vehicles whose lost engines smoke. Read only.
#[derive(SystemParam)]
pub struct EngineSmokeSources<'w, 's> {
    formations: Query<'w, 's, &'static Formation>,
    members: Query<'w, 's, (Entity, &'static FormationMember, Option<&'static MemberDamage>)>,
    catalog: Option<Res<'w, VehicleVoxelMeshCatalog>>,
    roles: Option<Res<'w, VehicleRoleTable>>,
    sim_time: Option<Res<'w, SimTimeMicros>>,
    motion: Option<Res<'w, ReducedMotionSettings>>,
}

/// The puffs over one lost engine, at the body's exhaust socket. `ahead` is the body's nose
/// and `body` its place in tile units. `false` when nothing was added.
fn push_engine_puffs(
    frame: &mut WorldFireParticleFrame,
    mesh: &VehicleVoxelMesh,
    look: DamageLook,
    body: Vec2,
    ahead: Vec2,
    anim: &FireAnim,
    seed: u32,
) -> bool {
    let Some(at) = mesh.engine_smoke(look) else { return false };
    let right = Vec2::new(ahead.y, -ahead.x);
    let xy = body + (ahead * at.x + right * at.z) / TILE_METRES_GAMEPLAY;
    let cap = frame.gpu_capacity.max(frame.instances.len());
    let mut pushed = false;
    for k in 0..PUFFS_PER_ENGINE {
        if frame.instances.len() >= cap {
            break;
        }
        if let Some(row) = smoke_puff(xy, at.y, 0.9, anim, seed, k, 0.8) {
            frame.instances.push(row);
            pushed = true;
        }
    }
    pushed
}

/// Engine smoke runs on sim time, so pause holds it; with reduced motion it stands still.
fn engine_anim(sim_time: Option<&SimTimeMicros>, motion: Option<&ReducedMotionSettings>) -> FireAnim {
    let still = motion.is_some_and(|m| m.enabled);
    // Wrapped hourly to keep f32 precision.
    let micros = if still { 0 } else { sim_time.map_or(0, |t| t.0 % 3_600_000_000) };
    FireAnim { time_s: micros as f32 / 1_000_000.0, wind_mps: Vec2::ZERO, still: false }
}

/// Smoke over the exhaust of every living vehicle with a lost engine. The puffs run on sim time,
/// so pause holds them; with reduced motion they stand still. Repair ends them.
fn append_engine_smoke(src: &EngineSmokeSources, frame: &mut WorldFireParticleFrame) {
    let (Some(catalog), Some(roles)) = (src.catalog.as_deref(), src.roles.as_deref()) else { return };
    if !src.members.iter().any(|(.., d)| d.is_some_and(|d| DamageLook::from(d.lost).engine)) {
        return;
    }
    let anim = engine_anim(src.sim_time.as_deref(), src.motion.as_deref());
    let living = living_member_set(&src.formations, &src.members);
    let mut pushed = false;
    for (e, member, damage) in &src.members {
        let (Some(damage), true) = (damage, living.contains(&e.to_bits())) else { continue };
        let Ok(f) = src.formations.get(member.formation) else { continue };
        let Some(mesh) = body_family(f.kind, roles).and_then(|id| catalog.get(id, VehicleMeshState::Empty)) else {
            continue;
        };
        let ahead = member_heading(f, member, Some(damage)).normalize_or(Vec2::Y);
        let body = member.tile.as_vec2() + Vec2::splat(0.5);
        let look = DamageLook::from(damage.lost);
        pushed |= push_engine_puffs(frame, mesh, look, body, ahead, &anim, e.to_bits() as u32);
    }
    if pushed {
        frame.snapshot_stamp = frame.snapshot_stamp.wrapping_add(1);
    }
}

/// What the truck layer draws a body from. Trucks in a depot shed are out of sight.
type SmokingTruck = (
    Entity,
    &'static TruckPresentation,
    &'static Transform,
    Option<&'static TruckVoxelDraw>,
    Option<&'static Visibility>,
    Option<&'static Waypoints>,
    Option<&'static RoadVehicleKinematics>,
    Option<&'static ParkedHeading>,
);

/// Smoke over the exhaust of every truck in sight with a lost engine, through the same puffs as
/// formation vehicles. Reads the sim record: [`TruckVoxelDraw`] drops the engine, which changes
/// no geometry.
pub fn append_truck_engine_smoke(
    trucks: Query<SmokingTruck, Without<InDepotShed>>,
    orders: Option<Res<LogisticsOrderSimRes>>,
    catalog: Option<Res<VehicleVoxelMeshCatalog>>,
    sim_time: Option<Res<SimTimeMicros>>,
    motion: Option<Res<ReducedMotionSettings>>,
    mut frame: ResMut<WorldFireParticleFrame>,
) {
    let (Some(orders), Some(catalog)) = (orders, catalog) else { return };
    let truck_damage = &orders.sim.truck_damage;
    if !truck_damage.values().any(|d| d.engine) {
        return;
    }
    let anim = engine_anim(sim_time.as_deref(), motion.as_deref());
    let mut pushed = false;
    for (e, truck, transform, voxel, visibility, route, kin, parked) in &trucks {
        let Some(damage) = truck_damage.get(&truck.vehicle_id) else { continue };
        if visibility == Some(&Visibility::Hidden) {
            continue;
        }
        // Family and heading as the voxel truck layer draws them, so the smoke sits on the body.
        let family = voxel.map_or("civ_truck_01", |v| v.family_id.as_str());
        let Some(mesh) = catalog.get(family, VehicleMeshState::Empty) else { continue };
        let pos = transform.translation.truncate() / TILE_METRES_GAMEPLAY;
        let ahead = parked.map_or_else(
            || {
                let route: Vec<Vec2> = route
                    .map(|w| w.points.iter().map(|p| *p / TILE_METRES_GAMEPLAY).collect())
                    .unwrap_or_default();
                vehicle_draw_heading(kin, &route, pos, truck.wagons > 0)
            },
            |h| h.0,
        );
        let ahead = ahead.normalize_or(Vec2::Y);
        let look = DamageLook::from(damage);
        pushed |= push_engine_puffs(&mut frame, mesh, look, pos, ahead, &anim, e.to_bits() as u32);
    }
    if pushed {
        frame.snapshot_stamp = frame.snapshot_stamp.wrapping_add(1);
    }
}

/// Pick up new detonations and append their dust rows (after the fire particle build), then
/// the smoke of lost engines.
pub fn append_blast_dust_particles(
    time: Res<Time>,
    craters: Option<Res<crate::construction::BlastCraterBook>>,
    mut book: ResMut<BlastDustBook>,
    mut frame: ResMut<WorldFireParticleFrame>,
    engines: EngineSmokeSources,
) {
    append_engine_smoke(&engines, &mut frame);
    let now = time.elapsed_secs();
    if let Some(c) = craters.as_deref() {
        let from = book.cursor;
        for &(seq, centre_m, radius_m, _) in c.recent.iter().filter(|(s, ..)| *s > from) {
            book.cursor = book.cursor.max(seq);
            let m = crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
            book.push_blast(DustBlast {
                centre_tiles: centre_m / m,
                radius_tiles: (radius_m / m).max(1.0),
                born_s: now,
                seed: (seq as u32).wrapping_mul(2_654_435_761),
                life_s: BLAST_DUST_S,
                puffs: PUFFS_PER_BLAST,
                burst_m: radius_m,
                tint: None,
            });
        }
    }
    book.live.retain(|b| now - b.born_s < b.life_s);
    if book.live.is_empty() {
        return;
    }
    let anim = FireAnim { time_s: now, wind_mps: Vec2::ZERO, still: false };
    let cap = frame.gpu_capacity.max(frame.instances.len());
    let burst_anim = FireAnim { time_s: now, wind_mps: Vec2::ZERO, still: motion_still(engines.motion.as_deref()) };
    let mut bursts = Vec::new();
    // Newest first: they matter most when many shells land together.
    for b in book.live.iter().rev() {
        blast_burst_rows(b.centre_tiles, b.burst_m, now - b.born_s, b.seed, &burst_anim, &mut bursts);
        if bursts.len() >= BURST_ROWS_MAX {
            break;
        }
    }
    bursts.truncate(BURST_ROWS_MAX);
    let mut pushed = !bursts.is_empty();
    frame.instances.append(&mut bursts);
    for b in &book.live {
        let age = (now - b.born_s) / b.life_s;
        // Thick at once, thinning out; the column climbs as it ages.
        let density = (1.0 - age).powf(1.5) * 1.4 * ((now - b.born_s) / DUST_RISES_S).min(1.0);
        for k in 0..b.puffs {
            if frame.instances.len() >= cap {
                break;
            }
            let a = (k as f32 * 2.399_963) + (b.seed % 360) as f32;
            let r = b.radius_tiles * ((k as f32 + 0.5) / b.puffs as f32).sqrt();
            let xy = b.centre_tiles + Vec2::new(a.cos(), a.sin()) * r;
            let lift = 2.0 + 30.0 * age;
            if let Some(mut row) = smoke_puff(xy, lift, density, &anim, b.seed ^ k, k, 1.0 + 1.5 * age) {
                if let Some(m) = b.tint {
                    row.world_xyz_heat.w = encode_smoke_tint(row.world_xyz_heat.w, m.tint_id());
                }
                frame.instances.push(row);
                pushed = true;
            }
        }
    }
    if pushed {
        frame.snapshot_stamp = frame.snapshot_stamp.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::fire_vfx::particle_anim::particle_ground_and_height_m;
    use crate::construction::DestroyCause;
    use crate::render::fire_vfx::pack::decode_smoke_tint;
    use crate::strategic::{BuildSiteTile, LayerType, SiteArchetype, SiteConstructionPhase};
    use std::time::Duration;

    fn app() -> App {
        let mut app = App::new();
        app.add_message::<SiteDestroyed>()
            .init_resource::<Time>()
            .init_resource::<BlastDustBook>()
            .init_resource::<VehicleRoleTable>()
            .init_resource::<WorldFireParticleFrame>()
            .add_systems(
                Update,
                (detect_collapse_dust, append_blast_dust_particles, append_truck_engine_smoke).chain(),
            );
        app
    }

    fn at(app: &mut App, secs: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_to(Duration::from_secs_f32(secs));
        app.world_mut()
            .resource_mut::<WorldFireParticleFrame>()
            .instances
            .clear();
        app.update();
    }

    fn footprint() -> SiteFootprint {
        SiteFootprint {
            tiles: vec![IVec2::new(40, 60), IVec2::new(41, 60), IVec2::new(40, 61), IVec2::new(41, 61)],
            layer: LayerType::Surface,
        }
    }

    #[test]
    fn a_lost_engine_smokes_until_repaired_and_holds_still_when_paused() {
        use crate::combat::{LostParts, OverwatchRole, UnitKind, VehiclePart};
        use crate::presentation::vehicle_grammar::load_vehicle_grammar_registry;
        use crate::presentation::vehicle_voxel_mesher::bake_vehicle_voxel_meshes;

        let mut app = app();
        app.insert_resource(bake_vehicle_voxel_meshes(&load_vehicle_grammar_registry()))
            .insert_resource(SimTimeMicros(5_000_000));
        let formation = app.world_mut().spawn(Formation::new(0, UnitKind::Armor, IVec2::new(10, 10))).id();
        let member = app
            .world_mut()
            .spawn(FormationMember {
                formation,
                slot_id: 0,
                slot_offset: IVec2::ZERO,
                tile: IVec2::new(10, 10),
                overwatch: OverwatchRole::Cover,
            })
            .id();
        let rows = |app: &mut App, secs: f32| {
            at(app, secs);
            let frame = app.world().resource::<WorldFireParticleFrame>();
            frame.instances.iter().map(|r| (r.world_xyz_heat, r.ember_class_radius_smoke)).collect::<Vec<_>>()
        };
        assert!(rows(&mut app, 1.0).is_empty(), "whole");
        let mut lost = LostParts::default();
        lost.lose(VehiclePart::Engine);
        app.world_mut().entity_mut(member).insert(MemberDamage { lost, ..default() });
        let smoking = rows(&mut app, 2.0);
        assert!(!smoking.is_empty());
        assert_eq!(rows(&mut app, 3.0), smoking, "paused");

        app.insert_resource(ReducedMotionSettings { enabled: true });
        let still = rows(&mut app, 4.0);
        app.insert_resource(SimTimeMicros(8_000_000));
        assert_eq!(rows(&mut app, 5.0), still, "reduced motion");

        app.world_mut().entity_mut(member).remove::<MemberDamage>();
        assert!(rows(&mut app, 6.0).is_empty(), "repaired");
    }

    #[test]
    fn a_truck_with_a_lost_engine_smokes_only_while_in_sight() {
        use crate::economy::logistics::orders::{TruckDamage, VehicleId};
        use crate::presentation::vehicle_grammar::load_vehicle_grammar_registry;
        use crate::presentation::vehicle_voxel_mesher::bake_vehicle_voxel_meshes;

        let mut app = app();
        app.insert_resource(bake_vehicle_voxel_meshes(&load_vehicle_grammar_registry()))
            .init_resource::<LogisticsOrderSimRes>();
        let vehicle_id = VehicleId(1);
        // No `TruckVoxelDraw`: drawn as the default truck.
        let truck = app
            .world_mut()
            .spawn((TruckPresentation { vehicle_id, wagons: 0 }, Transform::default()))
            .id();
        let rows = |app: &mut App, secs: f32| {
            at(app, secs);
            app.world().resource::<WorldFireParticleFrame>().instances.len()
        };
        assert_eq!(rows(&mut app, 1.0), 0, "whole");
        app.world_mut().resource_mut::<LogisticsOrderSimRes>().sim.truck_damage
            .insert(vehicle_id, TruckDamage { engine: true, ..default() });
        assert!(rows(&mut app, 2.0) > 0);
        app.world_mut().entity_mut(truck).insert(InDepotShed);
        assert_eq!(rows(&mut app, 3.0), 0, "in the shed");
        app.world_mut().entity_mut(truck).remove::<InDepotShed>().insert(Visibility::Hidden);
        assert_eq!(rows(&mut app, 4.0), 0, "hidden");
    }

    #[test]
    fn footprint_disk_is_centroid_and_half_extent() {
        let (c, r) = footprint_dust_disk(&footprint().tiles).unwrap();
        assert_eq!(c, Vec2::new(41.0, 61.0));
        assert_eq!(r, 1.0);
        assert!(footprint_dust_disk(&[]).is_none());
    }

    fn announce(app: &mut App, cause: DestroyCause, phase: SiteConstructionPhase, material: SiteMaterial) {
        app.world_mut().resource_mut::<Messages<SiteDestroyed>>().write(SiteDestroyed {
            entity: Entity::PLACEHOLDER,
            origin: BuildSiteTile { x: 40, z: 60 },
            tiles: footprint().tiles,
            height_m: 6.0,
            material,
            cause,
            phase,
        });
    }

    #[test]
    fn demolished_site_dust_lands_on_its_tiles_and_lingers_seconds() {
        let mut app = app();
        let e = app.world_mut().spawn(footprint()).id();
        at(&mut app, 1.0);
        assert!(app.world().resource::<BlastDustBook>().live.is_empty(), "no dust while standing");
        app.world_mut().entity_mut(e).despawn();
        announce(&mut app, DestroyCause::Fire, SiteConstructionPhase::Operational, SiteMaterial::Brick);
        at(&mut app, 1.1);
        assert_eq!(app.world().resource::<BlastDustBook>().live.len(), 1);
        // Persists across later frames (the frame is rebuilt each frame; the book re-appends).
        for t in [2.0, 4.0] {
            at(&mut app, t);
            let frame = app.world().resource::<WorldFireParticleFrame>();
            assert!(!frame.instances.is_empty(), "dust still drawn at t={t}");
            for row in &frame.instances {
                let (ground, h) = particle_ground_and_height_m(row);
                assert!(h >= 0.0);
                // tile position, not (x, 1.2, -y): within the footprint's neighbourhood.
                assert!((38.0..44.0).contains(&ground.x) && (58.0..64.0).contains(&ground.y), "{ground:?}");
                assert!(row.ember_class_radius_smoke.w > 0.0, "height rides in the lift field");
            }
        }
        at(&mut app, 1.1 + COLLAPSE_DUST_S + 0.5);
        assert!(app.world().resource::<BlastDustBook>().live.is_empty());
        assert!(app.world().resource::<WorldFireParticleFrame>().instances.is_empty());
    }

    /// An undone placement / teardown (plain despawn) and a cancelled build raise no dust.
    #[test]
    fn only_destruction_raises_collapse_dust() {
        let mut app = app();
        let e = app.world_mut().spawn(footprint()).id();
        at(&mut app, 1.0);
        app.world_mut().entity_mut(e).despawn();
        at(&mut app, 1.1);
        assert!(app.world().resource::<BlastDustBook>().live.is_empty(), "plain despawn: no dust");
        announce(&mut app, DestroyCause::PlayerDemolish, SiteConstructionPhase::UnderConstruction, SiteMaterial::Brick);
        at(&mut app, 1.2);
        assert!(app.world().resource::<BlastDustBook>().live.is_empty(), "cancelled build: no dust");
    }

    /// Dust takes the structure's material: a timber house starts a brown column when its collapse
    /// begins, and its rows carry the timber tint.
    #[test]
    fn collapse_dust_is_tinted_by_material() {
        let mut app = app();
        app.world_mut().spawn((
            footprint(),
            ConstructionSite {
                site_id: 1,
                owner: Entity::PLACEHOLDER,
                archetype: SiteArchetype::CivilHousing,
                phase: SiteConstructionPhase::Operational,
                operational_readiness: 1.0,
            },
            CollapsePending::blast(1),
        ));
        at(&mut app, 1.0);
        assert_eq!(app.world().resource::<BlastDustBook>().live.len(), 1);
        assert_eq!(app.world().resource::<BlastDustBook>().live[0].tint, Some(SiteMaterial::Timber));
        let book = app.world().resource::<BlastDustBook>();
        assert_eq!((book.collapse_spawns, book.blast_spawns, book.live_count()), (1, 0, 1));
        at(&mut app, 2.0);
        let frame = app.world().resource::<WorldFireParticleFrame>();
        assert!(!frame.instances.is_empty());
        for row in &frame.instances {
            let (tone, id) = decode_smoke_tint(row.world_xyz_heat.w);
            assert_eq!(id, SiteMaterial::Timber.tint_id());
            assert!((0.0..=1.0).contains(&tone));
        }
    }

    #[test]
    fn smoke_tint_roundtrips_and_plain_smoke_is_untinted() {
        for id in 0..=4u8 {
            for tone in [0.0, 0.3, 1.0] {
                let (t, i) = decode_smoke_tint(encode_smoke_tint(tone, id));
                assert_eq!(i, id);
                assert!((t - tone).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn failed_dam_column_dusts_once() {
        let mut app = app();
        let mut body = crate::construction::DamBody::default();
        body.column_integrity = vec![1.0, 1.0, 1.0, 1.0];
        let e = app.world_mut().spawn((footprint(), body)).id();
        at(&mut app, 1.0);
        assert!(app.world().resource::<BlastDustBook>().live.is_empty());
        app.world_mut()
            .entity_mut(e)
            .get_mut::<crate::construction::DamBody>()
            .unwrap()
            .column_integrity[2] = 0.1;
        at(&mut app, 1.1);
        at(&mut app, 1.2);
        let book = app.world().resource::<BlastDustBook>();
        assert_eq!(book.live.len(), 1, "one column failed, one dust source, not re-fired per frame");
        assert_eq!(book.live[0].centre_tiles, Vec2::new(40.5, 61.5));
    }
}
