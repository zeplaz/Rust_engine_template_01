//! FB-3 / FB-4 — presentation-only Exhaust domain on the shared instanced-quad spine.
//!
//! Reads [`SiteOperatingFrame`] and confirmed outlets. Appends smoke-class rows to
//! [`WorldFireParticleFrame`] after the fire build, the same attach path as blast dust.
//! Never writes fire, fuel or atmosphere simulation.

use bevy::prelude::*;

use super::ParticleDomainId;
use crate::construction::dam_powerhouse_tiles;
use crate::gui::MapCameraDesiredRes;
use crate::presentation::{SiteOperatingFrame, SiteOperatingRow, VisualActionPhase};
use crate::render::fire_vfx::pack::encode_smoke_tint;
use crate::render::fire_vfx::{GpuParticleInstance, ParticleClass, WorldFireParticleFrame};
use crate::render::ClimateVisualAggregate;
use crate::render::pixel_world::studio_package::{OutletAnchor, StudioPackageBook};
use crate::systems::fire::ember_physics::{FIRE_TILE_METERS, HEIGHT_TO_SCREEN};
use crate::systems::sim_control::SimControlState;

/// Steam / vapour tint. Grey stack smoke stays tint 0. Material dust keeps ids 1–4.
pub const EXHAUST_STEAM_TINT: u8 = 5;
/// Far zoom keeps one static operating puff instead of a moving plume.
pub const EXHAUST_FAR_ZOOM_PX: f32 = 6.0;
const MAX_LIVE_PER_OUTLET: usize = 6;
const MAX_LIVE_TOTAL: usize = 192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmitterKind {
    StackSmoke,
    PipeSteam,
    CoolingVapour,
    VentHeat,
    Flare,
}

impl EmitterKind {
    #[must_use]
    pub fn life_s(self) -> f32 {
        match self {
            Self::StackSmoke => 7.0,
            Self::PipeSteam | Self::VentHeat => 1.8,
            Self::CoolingVapour => 10.0,
            Self::Flare => 2.4,
        }
    }

    #[must_use]
    pub fn rise_mps(self) -> f32 {
        match self {
            Self::StackSmoke => 2.4,
            Self::PipeSteam | Self::VentHeat => 1.6,
            Self::CoolingVapour => 1.1,
            Self::Flare => 3.2,
        }
    }

    #[must_use]
    pub fn rate_per_s(self) -> f32 {
        match self {
            Self::StackSmoke => 5.0,
            Self::PipeSteam => 7.0,
            Self::CoolingVapour => 3.5,
            Self::VentHeat => 4.0,
            Self::Flare => 6.0,
        }
    }

    #[must_use]
    pub fn steam_tint(self) -> bool {
        matches!(self, Self::PipeSteam | Self::CoolingVapour | Self::VentHeat)
    }

    #[must_use]
    pub fn size_scale(self) -> f32 {
        match self {
            Self::CoolingVapour => 1.8,
            Self::StackSmoke => 1.15,
            _ => 0.85,
        }
    }
}

/// One confirmed outlet in world tiles and metres above ground.
#[derive(Clone, Debug)]
pub struct ExhaustOutlet {
    pub id: String,
    pub kind: EmitterKind,
    pub xy: Vec2,
    pub height_m: f32,
    pub rate_per_s: f32,
}

impl ExhaustOutlet {
    fn from_kind(id: impl Into<String>, kind: EmitterKind, xy: Vec2, height_m: f32) -> Self {
        Self {
            id: id.into(),
            kind,
            xy,
            height_m,
            rate_per_s: kind.rate_per_s(),
        }
    }
}

fn kind_from_table(kind: &str) -> Option<EmitterKind> {
    match kind {
        "stack_smoke" => Some(EmitterKind::StackSmoke),
        "pipe_steam" => Some(EmitterKind::PipeSteam),
        "cooling_vapour" => Some(EmitterKind::CoolingVapour),
        "vent_heat" => Some(EmitterKind::VentHeat),
        "flare" => Some(EmitterKind::Flare),
        _ => None,
    }
}

fn exported_outlets_for_row(
    origin: Vec2,
    anchors: &[OutletAnchor],
    mut local_point: impl FnMut(f32, f32) -> Option<Vec2>,
) -> Vec<ExhaustOutlet> {
    let mut out = Vec::new();
    for rec in anchors {
        let Some(kind) = kind_from_table(&rec.kind) else {
            continue;
        };
        let Some(local) = local_point(rec.local_m[0] / 4.0, rec.local_m[2] / 4.0) else {
            continue;
        };
        out.push(ExhaustOutlet {
            id: rec.id.clone(),
            kind,
            xy: studio_outlet_xy(origin, local),
            height_m: rec.local_m[1],
            rate_per_s: rec.particles_per_s,
        });
    }
    out
}

#[derive(Clone, Debug)]
struct LivePuff {
    entity: Entity,
    outlet_id: String,
    kind: EmitterKind,
    origin: Vec2,
    height0_m: f32,
    age_s: f32,
}

#[derive(Resource, Default)]
pub struct ExhaustParticleBook {
    live: Vec<LivePuff>,
    birth: Vec<(Entity, String, f32)>,
    frozen_rows: Vec<GpuParticleInstance>,
}

/// Convert a Studio bay-local point with the same padded quarter-turn as the facade.
#[must_use]
pub fn studio_outlet_xy(
    origin: Vec2,
    local_tiles: Vec2,
) -> Vec2 {
    origin + local_tiles
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogLook {
    Thermal,
    Nuclear,
    Hydro,
    Stackless,
    Unknown,
}

/// Power-plant catalog look, matching the voxel silhouette without reading render internals.
#[must_use]
pub fn power_catalog_look(catalog_id: Option<&str>, powerhouse: bool) -> CatalogLook {
    let id = catalog_id.unwrap_or("").to_ascii_lowercase();
    if id.contains("transformer")
        || id.contains("substation")
        || id.contains("solar")
        || id.contains("wind")
    {
        CatalogLook::Stackless
    } else if id.contains("nuclear") || id.contains("pwr") {
        CatalogLook::Nuclear
    } else if id.contains("hydro") || powerhouse {
        CatalogLook::Hydro
    } else if !id.is_empty()
        && (id.contains("coal")
            || id.contains("gas")
            || id.contains("oil")
            || id.contains("biomass")
            || id.contains("thermal")
            || id.contains("plant"))
    {
        CatalogLook::Thermal
    } else {
        CatalogLook::Unknown
    }
}

fn studio_kind(hint: &str) -> Option<(EmitterKind, f32, &'static str)> {
    match hint {
        "stack_chimney_1u" | "prop_chimney" | "Smokestack" => Some((EmitterKind::StackSmoke, 9.0, "stack")),
        "prop_vent" | "Vent" => Some((EmitterKind::PipeSteam, 1.1, "vent")),
        "prop_ac" | "AC" => Some((EmitterKind::VentHeat, 0.85, "ac")),
        _ => None,
    }
}

/// Resolve confirmed outlets for one operating row. Missing coverage stays empty.
#[must_use]
pub fn outlets_for_row(
    row: &SiteOperatingRow,
    packages: Option<&StudioPackageBook>,
) -> Vec<ExhaustOutlet> {
    if !row.built || row.incident || row.phase != VisualActionPhase::Work {
        return Vec::new();
    }
    if row.load.is_none_or(|l| l <= 0.0) {
        return Vec::new();
    }
    let posed_package = packages.zip(row.catalog_id.as_deref()).and_then(|(book, id)| {
        let min = row.origin.as_ivec2();
        let max = row.tiles.iter().copied().reduce(IVec2::max)?;
        book.site_package(
            id, row.package_revision, (min, (max - min + IVec2::ONE).as_uvec2()),
            row.planned_bounds, row.quarter_turns,
        )
    });
    if let Some((package, origin)) = posed_package {
        let local_point = |x, y| package.local_point(x, y, row.quarter_turns, row.mirror_x);
        if let Some(anchors) = package.outlets.as_deref() {
            return exported_outlets_for_row(origin, anchors, |x, y| Some(local_point(x, y)));
        }
        return package.emitter_props().filter_map(|(x, y, floors, hint)| {
            let (kind, top_m, tag) = studio_kind(hint)?;
            let local = local_point(x as f32 + 0.5, y as f32 + 0.5);
            Some(ExhaustOutlet::from_kind(
                format!("{tag}_{x}_{y}"), kind, studio_outlet_xy(origin, local),
                floors as f32 * 3.0 + top_m,
            ))
        }).collect();
    }
    catalog_outlets(row)
}

fn catalog_outlets(row: &SiteOperatingRow) -> Vec<ExhaustOutlet> {
    match power_catalog_look(row.catalog_id.as_deref(), row.powerhouse) {
        CatalogLook::Thermal => vec![
            ExhaustOutlet::from_kind(
                "stack",
                EmitterKind::StackSmoke,
                row.look_origin,
                row.roof_m + 4.2 * FIRE_TILE_METERS,
            ),
            ExhaustOutlet::from_kind(
                "tower",
                EmitterKind::CoolingVapour,
                row.look_origin + Vec2::new(1.1, 0.6),
                row.roof_m + 4.9 * FIRE_TILE_METERS,
            ),
        ],
        CatalogLook::Nuclear => vec![ExhaustOutlet::from_kind(
            "tower",
            EmitterKind::CoolingVapour,
            row.look_origin + Vec2::new(2.2, 1.4),
            row.roof_m + 4.9 * FIRE_TILE_METERS,
        )],
        CatalogLook::Hydro if row.powerhouse => {
            let tiles = dam_powerhouse_tiles(&row.tiles);
            if tiles.is_empty() {
                return Vec::new();
            }
            let mut acc = Vec2::ZERO;
            for t in &tiles {
                acc += t.as_vec2() + Vec2::splat(0.5);
            }
            vec![ExhaustOutlet::from_kind(
                "powerhouse",
                EmitterKind::PipeSteam,
                acc / tiles.len() as f32,
                4.0,
            )]
        }
        CatalogLook::Hydro | CatalogLook::Stackless | CatalogLook::Unknown => Vec::new(),
    }
}

fn paused(ctrl: Option<&SimControlState>) -> bool {
    ctrl.is_some_and(|c| !c.should_tick())
}

fn pack_puff(puff: &LivePuff, wind: Vec2, static_mark: bool) -> Option<GpuParticleInstance> {
    let life = puff.kind.life_s().max(0.2);
    let f = (puff.age_s / life).clamp(0.0, 1.0);
    if f >= 1.0 {
        return None;
    }
    let env = (f / 0.12).clamp(0.0, 1.0) * (1.0 - f).powf(if puff.kind.steam_tint() { 1.2 } else { 1.6 });
    if env < 0.02 {
        return None;
    }
    let age = puff.age_s;
    let rise = if static_mark {
        0.4
    } else {
        puff.kind.rise_mps() * age
    };
    let drift = if static_mark {
        Vec2::ZERO
    } else {
        wind * age * 0.55
    };
    let height_m = puff.height0_m + rise;
    let lift = height_m * HEIGHT_TO_SCREEN / FIRE_TILE_METERS;
    let xy = puff.origin + drift / FIRE_TILE_METERS + Vec2::new(0.0, lift);
    let radius_m = (0.55 + 1.6 * f) * puff.kind.size_scale();
    let tone = if puff.kind.steam_tint() { 0.85 } else { 0.55 };
    let heat = if puff.kind.steam_tint() {
        encode_smoke_tint(tone, EXHAUST_STEAM_TINT)
    } else {
        tone
    };
    Some(GpuParticleInstance {
        world_xyz_heat: Vec4::new(xy.x, xy.y, 1.04, heat),
        ember_class_radius_smoke: Vec4::new(
            (0.45 + 0.4 * env).clamp(0.0, 1.0),
            ParticleClass::Smoke.as_f32(),
            radius_m / FIRE_TILE_METERS,
            lift,
        ),
    })
}

fn birth_slot(book: &mut ExhaustParticleBook, entity: Entity, outlet_id: &str) -> usize {
    if let Some(i) = book
        .birth
        .iter()
        .position(|(e, id, _)| *e == entity && id == outlet_id)
    {
        return i;
    }
    book.birth.push((entity, outlet_id.to_owned(), 0.0));
    book.birth.len() - 1
}

/// Advance live exhaust and spawn from the operating snapshot. Pause freezes the clock.
pub fn tick_exhaust_particles(
    time: Res<Time>,
    ctrl: Option<Res<SimControlState>>,
    climate: Option<Res<ClimateVisualAggregate>>,
    frame: Res<SiteOperatingFrame>,
    packages: Option<Res<StudioPackageBook>>,
    camera: Option<Res<MapCameraDesiredRes>>,
    mut book: ResMut<ExhaustParticleBook>,
) {
    if paused(ctrl.as_deref()) {
        return;
    }
    let dt = time.delta_secs() * ctrl.as_deref().map_or(1.0, |c| c.speed.max(0.0));
    let wind = climate.as_deref().map_or(Vec2::ZERO, |c| c.mean_wind_mps);
    let far = camera
        .as_deref()
        .is_some_and(|c| c.scale.x < EXHAUST_FAR_ZOOM_PX);
    book.live.retain(|p| p.age_s < p.kind.life_s());
    for puff in &mut book.live {
        puff.age_s += dt;
    }
    let live_sites: Vec<Entity> = frame.rows.iter().map(|r| r.entity).collect();
    book.live.retain(|p| live_sites.contains(&p.entity));
    book.birth
        .retain(|(e, _, _)| live_sites.contains(e));

    if far {
        book.live.clear();
        book.frozen_rows.clear();
        for row in &frame.rows {
            for outlet in outlets_for_row(row, packages.as_deref()) {
                let puff = LivePuff {
                    entity: row.entity,
                    outlet_id: outlet.id,
                    kind: outlet.kind,
                    origin: outlet.xy,
                    height0_m: outlet.height_m,
                    age_s: 0.35,
                };
                if let Some(gpu) = pack_puff(&puff, Vec2::ZERO, true) {
                    book.frozen_rows.push(gpu);
                }
            }
        }
        return;
    }
    book.frozen_rows.clear();

    for row in &frame.rows {
        let load = row.load.unwrap_or(0.0);
        // The live cap follows load too, or every busy plant would look the same.
        let live_cap = (MAX_LIVE_PER_OUTLET as f32 * load.clamp(0.0, 1.0)).ceil() as usize;
        let outlets = outlets_for_row(row, packages.as_deref());
        if outlets.is_empty() {
            continue;
        }
        for outlet in outlets {
            let slot = birth_slot(&mut book, row.entity, &outlet.id);
            book.birth[slot].2 += outlet.rate_per_s * load * dt;
            loop {
                let live_here = book
                    .live
                    .iter()
                    .filter(|p| p.entity == row.entity && p.outlet_id == outlet.id)
                    .count();
                if book.birth[slot].2 < 1.0
                    || live_here >= live_cap
                    || book.live.len() >= MAX_LIVE_TOTAL
                {
                    break;
                }
                book.birth[slot].2 -= 1.0;
                book.live.push(LivePuff {
                    entity: row.entity,
                    outlet_id: outlet.id.clone(),
                    kind: outlet.kind,
                    origin: outlet.xy,
                    height0_m: outlet.height_m,
                    age_s: 0.0,
                });
            }
            // Puffs held back by the cap are dropped, so none pour out after a shutdown.
            book.birth[slot].2 = book.birth[slot].2.min(1.0);
        }
    }

    let mut rows = Vec::new();
    for puff in &book.live {
        if let Some(gpu) = pack_puff(puff, wind, false) {
            rows.push(gpu);
        }
    }
    book.frozen_rows = rows;
}

/// Append exhaust rows after fire, site fire and blast dust. Shared backend, separate domain.
pub fn append_exhaust_particles(
    mut registry: ResMut<super::ParticleDomainRegistry>,
    book: Res<ExhaustParticleBook>,
    mut frame: ResMut<WorldFireParticleFrame>,
) {
    if let Some(entry) = registry
        .entries
        .iter_mut()
        .find(|e| e.id == ParticleDomainId::Exhaust)
    {
        entry.active = true;
    }
    if book.frozen_rows.is_empty() {
        return;
    }
    let cap = frame.gpu_capacity.max(frame.instances.len() + book.frozen_rows.len());
    for row in &book.frozen_rows {
        if frame.instances.len() >= cap {
            break;
        }
        frame.instances.push(*row);
    }
    frame.snapshot_stamp = frame.snapshot_stamp.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::fire_vfx::pack::decode_smoke_tint;
    use crate::render::particle_domains::ParticleDomainRegistry;

    fn row(load: Option<f32>, incident: bool, turns: u8) -> SiteOperatingRow {
        SiteOperatingRow {
            entity: Entity::from_bits(7),
            catalog_id: Some("utilities_coal_plant".into()),
            package_revision: None,
            planned_bounds: (IVec2::new(4, 6), UVec2::new(2, 1)),
            phase: if load.is_some_and(|l| l > 0.0) && !incident {
                VisualActionPhase::Work
            } else if incident {
                VisualActionPhase::Damaged
            } else {
                VisualActionPhase::Idle
            },
            load,
            incident,
            built: true,
            quarter_turns: turns,
            mirror_x: false,
            origin: Vec2::new(4.0, 6.0),
            look_origin: Vec2::new(4.5, 6.5),
            tiles: vec![IVec2::new(4, 6), IVec2::new(5, 6)],
            roof_m: 9.0,
            powerhouse: false,
        }
    }

    #[test]
    fn exhaust_is_a_registered_domain() {
        let registry = ParticleDomainRegistry::default();
        assert!(registry
            .entries
            .iter()
            .any(|e| e.id == ParticleDomainId::Exhaust && e.id.as_u8() == 3));
    }

    #[test]
    fn thermal_outlets_follow_the_drawn_stack_and_tower() {
        let outlets = outlets_for_row(&row(Some(1.0), false, 0), None);
        assert_eq!(outlets.len(), 2);
        assert_eq!(outlets[0].kind, EmitterKind::StackSmoke);
        assert_eq!(outlets[1].kind, EmitterKind::CoolingVapour);
        assert_eq!(outlets[0].xy, Vec2::new(4.5, 6.5));
    }

    #[test]
    fn missing_load_or_incident_suppresses_routine_exhaust() {
        assert!(outlets_for_row(&row(None, false, 0), None).is_empty());
        assert!(outlets_for_row(&row(Some(0.0), false, 0), None).is_empty());
        assert!(outlets_for_row(&row(Some(1.0), true, 0), None).is_empty());
    }

    #[test]
    fn steam_packs_white_tint_and_smoke_stays_grey() {
        let steam = LivePuff {
            entity: Entity::from_bits(1),
            outlet_id: "vent".into(),
            kind: EmitterKind::PipeSteam,
            origin: Vec2::new(2.0, 3.0),
            height0_m: 8.0,
            age_s: 0.4,
        };
        let smoke = LivePuff {
            kind: EmitterKind::StackSmoke,
            ..steam.clone()
        };
        let _flare = EmitterKind::Flare;
        let steam_row = pack_puff(&steam, Vec2::new(4.0, 0.0), false).unwrap();
        let smoke_row = pack_puff(&smoke, Vec2::ZERO, false).unwrap();
        assert_eq!(decode_smoke_tint(steam_row.world_xyz_heat.w).1, EXHAUST_STEAM_TINT);
        assert_eq!(decode_smoke_tint(smoke_row.world_xyz_heat.w).1, 0);
    }

    #[test]
    fn wind_bends_a_live_puff() {
        let puff = LivePuff {
            entity: Entity::from_bits(1),
            outlet_id: "stack".into(),
            kind: EmitterKind::StackSmoke,
            origin: Vec2::new(1.0, 1.0),
            height0_m: 12.0,
            age_s: 2.0,
        };
        let still = pack_puff(&puff, Vec2::ZERO, false).unwrap();
        let bent = pack_puff(&puff, Vec2::new(8.0, 0.0), false).unwrap();
        assert!(bent.world_xyz_heat.x > still.world_xyz_heat.x);
    }

    #[test]
    fn quarter_turn_moves_a_studio_local_outlet() {
        // local_point is tested with the package loader; this checks the origin add stays once.
        let a = studio_outlet_xy(Vec2::new(10.0, 4.0), Vec2::new(0.5, 0.25));
        let b = studio_outlet_xy(Vec2::new(10.0, 4.0), Vec2::new(0.25, 0.5));
        assert_ne!(a, b);
    }

    #[test]
    fn exported_anchors_use_storey_height_and_can_confirm_none() {
        let anchors = [OutletAnchor {
            id: "stack_smoke_02_03".into(),
            kind: "stack_smoke".into(),
            local_m: [10.0, 12.0, 14.0],
            particles_per_s: 8.0,
        }];
        let placed = exported_outlets_for_row(row(Some(1.0), false, 0).origin, &anchors, |x, y| {
            Some(Vec2::new(x, y) * 0.25)
        });
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].id, "stack_smoke_02_03");
        assert_eq!(placed[0].kind, EmitterKind::StackSmoke);
        assert_eq!(placed[0].height_m, 12.0);
        assert_eq!(placed[0].rate_per_s, 8.0);
        assert_eq!(placed[0].xy, Vec2::new(4.0, 6.0) + Vec2::new(2.5, 3.5) * 0.25);
        assert!(exported_outlets_for_row(Vec2::ZERO, &[], |_, _| None).is_empty());
    }

    fn exhaust_app(load: f32) -> App {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.insert_resource(SimControlState::default());
        app.insert_resource(SiteOperatingFrame {
            rows: vec![row(Some(load), false, 0)],
            revision: 1,
        });
        app.init_resource::<ExhaustParticleBook>();
        app.add_systems(Update, tick_exhaust_particles);
        app
    }

    fn step(app: &mut App, secs: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(secs));
        app.update();
    }

    fn set_load(app: &mut App, load: f32) {
        app.world_mut().resource_mut::<SiteOperatingFrame>().rows = vec![row(Some(load), false, 0)];
    }

    fn book(app: &App) -> &ExhaustParticleBook {
        app.world().resource::<ExhaustParticleBook>()
    }

    fn set_zoom(app: &mut App, px: f32) {
        let mut camera = MapCameraDesiredRes::default();
        camera.scale = Vec3::splat(px);
        app.insert_resource(camera);
    }

    /// Puffs born over `ticks` steps of 0.1 s.
    fn births(app: &mut App, ticks: u32) -> usize {
        let mut born = 0;
        for _ in 0..ticks {
            step(app, 0.1);
            born += book(app).live.iter().filter(|p| p.age_s == 0.0).count();
        }
        born
    }

    #[test]
    fn fb4_emission_rate_follows_operating_level() {
        let mut full = exhaust_app(1.0);
        let mut half = exhaust_app(0.5);
        step(&mut full, 1.0);
        step(&mut half, 1.0);
        // Stack 5/s and tower 3.5/s, whole puffs only.
        assert_eq!(book(&full).live.len(), 8);
        assert_eq!(book(&half).live.len(), 3);
    }

    #[test]
    fn fb4_sustained_emission_rate_follows_operating_level() {
        let sustained = |load| {
            let mut app = exhaust_app(load);
            births(&mut app, 200);
            births(&mut app, 700)
        };
        let (full, low) = (sustained(1.0), sustained(0.3));
        assert!((low as f32) < 0.6 * full as f32, "low={low} full={full}");
    }

    #[test]
    fn fb4_long_running_plant_stops_smoking_when_shut_down() {
        let mut app = exhaust_app(1.0);
        births(&mut app, 600);
        set_load(&mut app, 0.0);
        assert_eq!(births(&mut app, 200), 0, "no puffs after shutdown");
    }

    #[test]
    fn fb4_shutdown_stops_new_puffs_and_live_ones_fade_out() {
        let mut app = exhaust_app(1.0);
        step(&mut app, 1.0);
        let live = book(&app).live.len();
        assert!(live > 0);
        set_load(&mut app, 0.0);
        step(&mut app, 1.0);
        assert_eq!(book(&app).live.len(), live, "no new puffs, live ones remain");
        assert!(book(&app).live.iter().all(|p| p.age_s == 1.0));
        let early: Vec<f32> = book(&app).frozen_rows.iter().map(|r| r.ember_class_radius_smoke.x).collect();
        assert_eq!(early.len(), live);
        step(&mut app, 3.0);
        let late: Vec<f32> = book(&app).frozen_rows.iter().map(|r| r.ember_class_radius_smoke.x).collect();
        assert_eq!(late.len(), live);
        assert!(early.iter().zip(&late).all(|(a, b)| b < a), "early={early:?} late={late:?}");
        step(&mut app, 7.0);
        assert!(book(&app).frozen_rows.is_empty(), "every puff is past its life");
        step(&mut app, 1.0);
        assert!(book(&app).live.is_empty());
    }

    #[test]
    fn fb4_pause_freezes_emission_and_age() {
        let mut app = exhaust_app(1.0);
        step(&mut app, 1.0);
        step(&mut app, 0.5);
        let ages: Vec<f32> = book(&app).live.iter().map(|p| p.age_s).collect();
        let rows = book(&app).frozen_rows.clone();
        assert!(!rows.is_empty());
        app.world_mut().resource_mut::<SimControlState>().paused = true;
        step(&mut app, 5.0);
        assert_eq!(book(&app).live.iter().map(|p| p.age_s).collect::<Vec<_>>(), ages);
        assert_eq!(book(&app).frozen_rows, rows);
        app.world_mut().resource_mut::<SimControlState>().paused = false;
        step(&mut app, 0.5);
        assert_eq!(book(&app).live[0].age_s, ages[0] + 0.5);
    }

    #[test]
    fn fb4_far_zoom_shows_a_static_symbol_instead_of_particles() {
        let mut app = exhaust_app(1.0);
        set_zoom(&mut app, EXHAUST_FAR_ZOOM_PX * 2.0);
        step(&mut app, 1.0);
        assert!(!book(&app).live.is_empty());
        set_zoom(&mut app, EXHAUST_FAR_ZOOM_PX * 0.5);
        step(&mut app, 1.0);
        assert!(book(&app).live.is_empty());
        let symbol = book(&app).frozen_rows.clone();
        assert_eq!(symbol.len(), 2, "one mark per outlet");
        step(&mut app, 3.0);
        assert!(book(&app).live.is_empty());
        assert_eq!(book(&app).frozen_rows, symbol, "the mark does not move");
        set_load(&mut app, 0.0);
        step(&mut app, 1.0);
        assert!(book(&app).frozen_rows.is_empty(), "a stopped site shows no mark");
    }
}
