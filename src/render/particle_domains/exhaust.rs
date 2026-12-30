//! FB-3 / FB-4 — presentation-only Exhaust domain on the shared instanced-quad spine.
//!
//! Reads [`SiteOperatingFrame`] and confirmed outlets. Appends smoke-class rows to
//! [`WorldFireParticleFrame`] after the fire build, the same attach path as blast dust.
//! Never writes fire, fuel or atmosphere simulation.

use bevy::prelude::*;

use super::ParticleDomainId;
use crate::construction::dam_powerhouse_tiles;
use crate::gui::{MapCameraDesiredRes, ReducedMotionSettings};
use crate::render::pixel_world::motion_still;
use crate::presentation::{BackupRun, SiteOperatingFrame, SiteOperatingRow, VisualActionPhase};
use crate::render::fire_vfx::pack::encode_smoke_tint;
use crate::render::fire_vfx::{GpuParticleInstance, ParticleClass, WorldFireParticleFrame};
use crate::render::ClimateVisualAggregate;
use crate::render::pixel_world::studio_package::{OutletAnchor, StudioPackageBook};
use crate::systems::fire::ember_physics::{FIRE_TILE_METERS, HEIGHT_TO_SCREEN};
use crate::systems::sim_control::SimControlState;

/// Steam / vapour tint. Material dust keeps ids 1–4.
pub const EXHAUST_STEAM_TINT: u8 = 5;
/// Near-black soot of stacks and diesel exhausts.
pub const EXHAUST_SOOT_TINT: u8 = 6;
/// Body of a fireball: an opaque orange puff, so an explosion hides what is behind it.
pub const FIREBALL_TINT: u8 = 7;
/// Far zoom keeps one static operating puff instead of a moving plume.
pub const EXHAUST_FAR_ZOOM_PX: f32 = 6.0;
/// Class id of a flare flame: glows like an ember, drawn as one large soft lick of fire.
pub const FLARE_FLAME_CLASS: f32 = 0.3;
const MAX_LIVE_TOTAL: usize = 2400;
/// Half the widest view in screen px: plants farther out keep no puffs, so those on show get them all.
const VIEW_REACH_PX: f32 = 1600.0;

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
            Self::StackSmoke => 16.0,
            Self::PipeSteam | Self::VentHeat => 4.0,
            Self::CoolingVapour => 9.0,
            Self::Flare => 0.9,
        }
    }

    #[must_use]
    pub fn rise_mps(self) -> f32 {
        match self {
            Self::StackSmoke => 2.4,
            Self::PipeSteam | Self::VentHeat => 1.6,
            Self::CoolingVapour => 1.1,
            Self::Flare => 13.0,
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

    /// Puffs one outlet keeps in the air at full load.
    #[must_use]
    pub fn live_cap(self) -> usize {
        match self {
            Self::StackSmoke => 48,
            Self::CoolingVapour => 18,
            Self::PipeSteam | Self::VentHeat => 12,
            Self::Flare => 14,
        }
    }

    /// Births per second that keep the plume unbroken: the authored rate, but never so fast that
    /// the outlet hits its cap and pauses until old puffs die.
    #[must_use]
    pub fn steady_rate(self, authored_per_s: f32) -> f32 {
        if self == Self::Flare {
            return self.live_cap() as f32 / self.life_s();
        }
        authored_per_s.min(self.live_cap() as f32 / self.life_s())
    }

    #[must_use]
    pub fn steam_tint(self) -> bool {
        matches!(self, Self::PipeSteam | Self::CoolingVapour | Self::VentHeat)
    }

    #[must_use]
    pub fn size_scale(self) -> f32 {
        match self {
            Self::CoolingVapour => 1.5,
            Self::StackSmoke => 2.0,
            _ => 1.0,
        }
    }

    /// Puffs overlap, so each is thin: a plume must never hide the plant behind it.
    #[must_use]
    pub fn opacity(self) -> f32 {
        match self {
            Self::CoolingVapour => 0.3,
            Self::PipeSteam | Self::VentHeat => 0.5,
            Self::StackSmoke => 0.7,
            Self::Flare => 1.0,
        }
    }

    /// Height gained by `age_s`. A plume leaves fast, cools and levels off, and the wind carries it on.
    #[must_use]
    pub fn climb_m(self, age_s: f32) -> f32 {
        if self == Self::Flare {
            return self.rise_mps() * age_s;
        }
        let levelling_s = self.life_s() * 0.3;
        self.rise_mps() * levelling_s * (1.0 - (-age_s / levelling_s).exp())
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
    /// Blown by a fan the voxel view turns (kit outlet ids `fan_*`).
    pub fan: bool,
    pub drive: OutletDrive,
    /// Load share of whatever drives it now.
    pub load: f32,
}

/// What must run for an outlet to blow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutletDrive {
    #[default]
    Plant,
    DieselBackup,
    GasBackup,
}

impl OutletDrive {
    fn load(self, row: &SiteOperatingRow) -> f32 {
        match self {
            Self::Plant => working_load(row),
            _ if !row.built || row.incident => 0.0,
            Self::DieselBackup => row.backup.diesel,
            Self::GasBackup => row.backup.gas,
        }
    }
}

/// A fan or flare of a standing plant, for the voxel view's moving parts and firelight.
#[derive(Clone, Debug, PartialEq)]
pub struct PlantOutlet {
    pub site: Entity,
    /// Index among the site's outlets.
    pub slot: u16,
    pub kind: EmitterKind,
    pub fan: bool,
    pub xy: Vec2,
    pub height_m: f32,
    pub site_min: IVec2,
    pub site_max: IVec2,
    /// Load share while the plant works, 0 when it stands still.
    pub work: f32,
}

/// Sole writer: [`publish_plant_outlets`].
#[derive(Resource, Default, Debug)]
pub struct PlantOutlets {
    pub rows: Vec<PlantOutlet>,
    /// The player's Reduced motion option: moving parts and firelight hold still.
    pub still: bool,
}

impl ExhaustOutlet {
    fn from_kind(id: impl Into<String>, kind: EmitterKind, xy: Vec2, height_m: f32) -> Self {
        Self {
            id: id.into(),
            kind,
            xy,
            height_m,
            rate_per_s: kind.rate_per_s(),
            fan: false,
            drive: OutletDrive::Plant,
            load: 0.0,
        }
    }
}

fn drive_from_table(kind: &str) -> OutletDrive {
    match kind {
        "diesel_exhaust" => OutletDrive::DieselBackup,
        "gas_exhaust" => OutletDrive::GasBackup,
        _ => OutletDrive::Plant,
    }
}

/// A cooling-cell fan is named `fan_0` … or, on an older bank, `fans`.
fn outlet_is_fan(id: &str) -> bool {
    id.split('_').any(|part| part == "fan" || part == "fans" || part.strip_prefix("fan").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())))
}

fn kind_from_table(kind: &str) -> Option<EmitterKind> {
    match kind {
        // Diesel smokes; a gas unit leaves only pale hot exhaust.
        "diesel_exhaust" => Some(EmitterKind::StackSmoke),
        "gas_exhaust" => Some(EmitterKind::VentHeat),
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
            fan: outlet_is_fan(&rec.id),
            drive: drive_from_table(&rec.kind),
            load: 0.0,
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
    /// 0..1, different for each puff, so a plume billows instead of repeating.
    seed: f32,
}

#[derive(Resource, Default)]
pub struct ExhaustParticleBook {
    live: Vec<LivePuff>,
    birth: Vec<(Entity, String, f32)>,
    /// Sites on show last tick. One the camera has just reached gets its whole plume at once.
    on_show: Vec<Entity>,
    born: u32,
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
/// Names such as `*_plant` stay unknown here: a mixer or assembly hall is not a coal station.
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
    } else if id.contains("coal") || id.contains("biomass") || id.contains("thermal") {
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
    if working_load(row) <= 0.0 && row.backup == BackupRun::default() {
        return Vec::new();
    }
    let mut outlets = standing_outlets(row, packages);
    for outlet in &mut outlets {
        outlet.load = outlet.drive.load(row);
    }
    outlets.retain(|o| o.load > 0.0);
    outlets
}

/// Load share of a plant at work; 0 while it is idle, burning or unfinished.
fn working_load(row: &SiteOperatingRow) -> f32 {
    if !row.built || row.incident || row.phase != VisualActionPhase::Work {
        return 0.0;
    }
    row.load.unwrap_or(0.0).max(0.0)
}

/// Every outlet still standing, working or not. A broken tile takes its equipment with it.
fn standing_outlets(row: &SiteOperatingRow, packages: Option<&StudioPackageBook>) -> Vec<ExhaustOutlet> {
    if !row.built {
        return Vec::new();
    }
    let mut outlets = placed_outlets(row, packages);
    outlets.retain(|o| !row.broken.contains(&o.xy.floor().as_ivec2()));
    outlets
}

/// Publish fans and flares when a site or a Studio package changes.
pub fn publish_plant_outlets(
    frame: Res<SiteOperatingFrame>,
    packages: Option<Res<StudioPackageBook>>,
    motion: Option<Res<ReducedMotionSettings>>,
    mut out: ResMut<PlantOutlets>,
    mut seen: Local<Option<u64>>,
) {
    // Ahead of the early return: the option can change while no plant does.
    out.still = motion_still(motion.as_deref());
    if *seen == Some(frame.revision) && !packages.as_ref().is_some_and(|p| p.is_changed()) {
        return;
    }
    *seen = Some(frame.revision);
    out.rows.clear();
    for row in &frame.rows {
        let site_min = row.tiles.iter().copied().reduce(IVec2::min).unwrap_or_default();
        let site_max = row.tiles.iter().copied().reduce(IVec2::max).unwrap_or_default();
        for (slot, o) in standing_outlets(row, packages.as_deref()).into_iter().enumerate() {
            if !o.fan && o.kind != EmitterKind::Flare {
                continue;
            }
            out.rows.push(PlantOutlet {
                site: row.entity,
                slot: slot as u16,
                kind: o.kind,
                fan: o.fan,
                xy: o.xy,
                height_m: o.height_m,
                site_min,
                site_max,
                work: working_load(row),
            });
        }
    }
}

fn placed_outlets(row: &SiteOperatingRow, packages: Option<&StudioPackageBook>) -> Vec<ExhaustOutlet> {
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
    let id = row.catalog_id.as_deref().unwrap_or("");
    match id {
        "industrial_fuel_refinery" => {
            let mut outlets = vec![
                ExhaustOutlet::from_kind("stack", EmitterKind::StackSmoke, row.look_origin, row.roof_m + 8.0),
                ExhaustOutlet::from_kind(
                    "flare",
                    EmitterKind::Flare,
                    row.look_origin + Vec2::new(1.4, -1.1),
                    row.roof_m + 14.0,
                ),
            ];
            outlets.extend(catalog_fans(row, 4));
            outlets
        }
        "industrial_oil_well" => vec![ExhaustOutlet::from_kind(
            "flare",
            EmitterKind::Flare,
            row.look_origin + Vec2::new(0.8, 0.6),
            row.roof_m + 6.0,
        )],
        "concrete_cement_kiln" | "concrete_cement_kiln_geopolymer" | "concrete_basic_production_plant"
        | "concrete_production_plant_copy" => {
            let mut outlets = vec![
                ExhaustOutlet::from_kind("kiln", EmitterKind::Flare, row.look_origin, row.roof_m + 2.0),
                ExhaustOutlet::from_kind(
                    "stack",
                    EmitterKind::StackSmoke,
                    row.look_origin + Vec2::new(0.7, 0.4),
                    row.roof_m + 10.0,
                ),
            ];
            outlets.extend(catalog_fans(row, 2));
            outlets
        }
        "industrial_steel_mill" => vec![
            ExhaustOutlet::from_kind("stack", EmitterKind::StackSmoke, row.look_origin, row.roof_m + 10.0),
            ExhaustOutlet::from_kind(
                "furnace",
                EmitterKind::Flare,
                row.look_origin + Vec2::new(1.0, 0.5),
                row.roof_m + 12.0,
            ),
        ],
        "aluminum_alumina_refinery" => vec![
            ExhaustOutlet::from_kind("calciner", EmitterKind::Flare, row.look_origin, row.roof_m + 4.0),
            ExhaustOutlet::from_kind(
                "stack",
                EmitterKind::StackSmoke,
                row.look_origin + Vec2::new(0.6, 0.3),
                row.roof_m + 8.0,
            ),
        ],
        "aluminum_smelter1" => vec![ExhaustOutlet::from_kind(
            "potroom",
            EmitterKind::VentHeat,
            row.look_origin,
            row.roof_m + 2.0,
        )],
        "gas_turbine_cc" => vec![ExhaustOutlet::from_kind(
            "stack",
            EmitterKind::StackSmoke,
            row.look_origin,
            row.roof_m + 4.2 * FIRE_TILE_METERS,
        )],
        _ => match power_catalog_look(row.catalog_id.as_deref(), row.powerhouse) {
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
                let tiles = dam_powerhouse_tiles(&row.tiles, row.downstream);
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
        },
    }
}

/// Catalog silhouettes that cool with cells, not a natural-draft tower, still show turning fans.
fn catalog_fans(row: &SiteOperatingRow, count: u16) -> Vec<ExhaustOutlet> {
    (0..count)
        .map(|i| {
            let mut outlet = ExhaustOutlet::from_kind(
                format!("fan_{i}"),
                EmitterKind::CoolingVapour,
                row.look_origin + Vec2::new(-0.8 + i as f32 * 0.45, 0.9),
                row.roof_m + 3.0,
            );
            outlet.fan = true;
            outlet
        })
        .collect()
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
    let env = (f / 0.04).clamp(0.0, 1.0) * (1.0 - f).powf(if puff.kind.steam_tint() { 1.2 } else { 1.6 });
    if env < 0.02 {
        return None;
    }
    let age = puff.age_s;
    let rise = if static_mark {
        0.4
    } else {
        puff.kind.climb_m(age)
    };
    let drift = if static_mark {
        Vec2::ZERO
    } else {
        wind * age
    };
    let height_m = puff.height0_m + rise;
    if puff.kind == EmitterKind::Flare {
        return Some(flare_flame(puff, f, height_m, drift));
    }
    // Widens and wanders as it climbs.
    let angle = puff.seed * std::f32::consts::TAU;
    let drift = drift + Vec2::from_angle(angle) * (0.9 * f * puff.kind.size_scale());
    let lift = height_m * HEIGHT_TO_SCREEN / FIRE_TILE_METERS;
    let xy = puff.origin + drift / FIRE_TILE_METERS + Vec2::new(0.0, lift);
    let radius_m = (0.8 + 2.8 * f) * puff.kind.size_scale() * (0.85 + 0.3 * puff.seed);
    let tone = if puff.kind.steam_tint() { 0.85 } else { 0.55 };
    let heat = if puff.kind.steam_tint() {
        encode_smoke_tint(tone, EXHAUST_STEAM_TINT)
    } else {
        encode_smoke_tint(tone, EXHAUST_SOOT_TINT)
    };
    Some(GpuParticleInstance {
        world_xyz_heat: Vec4::new(xy.x, xy.y, 1.04, heat),
        ember_class_radius_smoke: Vec4::new(
            env.sqrt().min(1.0) * puff.kind.opacity(),
            ParticleClass::Smoke.as_f32(),
            radius_m / FIRE_TILE_METERS,
            lift,
        ),
    })
}

/// One lick of the burning gas at a flare tip: wide and yellow-white at the tip, thinning to red.
fn flare_flame(puff: &LivePuff, f: f32, height_m: f32, drift_m: Vec2) -> GpuParticleInstance {
    let lift = height_m * HEIGHT_TO_SCREEN / FIRE_TILE_METERS;
    let sway = Vec2::from_angle(puff.seed * std::f32::consts::TAU) * 0.5 * f;
    let xy = puff.origin + (drift_m + sway) / FIRE_TILE_METERS + Vec2::new(0.0, lift);
    let radius_m = (3.2 - 2.2 * f) * (0.8 + 0.4 * puff.seed);
    GpuParticleInstance {
        world_xyz_heat: Vec4::new(xy.x, xy.y, 1.05, 0.95 - 0.8 * f),
        ember_class_radius_smoke: Vec4::new(
            0.9 * (1.0 - f).powf(0.7),
            FLARE_FLAME_CLASS,
            radius_m / FIRE_TILE_METERS,
            lift,
        ),
    }
}

/// Plume share for a load share: a plant on low fire still smokes plainly, and more load still shows.
fn plume_strength(load: f32) -> f32 {
    load.clamp(0.0, 1.0).sqrt()
}

/// The puffs a steadily running outlet already has in the air, oldest last.
fn fill_plume(book: &mut ExhaustParticleBook, entity: Entity, outlet: &ExhaustOutlet, strength: f32, live_cap: usize) {
    let rate = outlet.kind.steady_rate(outlet.rate_per_s) * strength;
    let in_air = ((rate * outlet.kind.life_s()) as usize).min(live_cap);
    for i in 0..in_air.min(MAX_LIVE_TOTAL.saturating_sub(book.live.len())) {
        book.born = book.born.wrapping_add(1);
        book.live.push(LivePuff {
            seed: (book.born as f32 * 0.618_034).fract(),
            entity,
            outlet_id: outlet.id.clone(),
            kind: outlet.kind,
            origin: outlet.xy,
            height0_m: outlet.height_m,
            age_s: (i as f32 + 0.5) / rate,
        });
    }
}

fn birth_slot(book: &mut ExhaustParticleBook, entity: Entity, outlet_id: &str) -> usize {
    if let Some(i) = book
        .birth
        .iter()
        .position(|(e, id, _)| *e == entity && id == outlet_id)
    {
        return i;
    }
    // The first puff leaves as the plant starts.
    book.birth.push((entity, outlet_id.to_owned(), 1.0));
    book.birth.len() - 1
}

/// Advance live exhaust and spawn from the operating snapshot. Pause freezes the clock.
/// Reduced motion shows the far-zoom static mark at every zoom.
pub fn tick_exhaust_particles(
    time: Res<Time>,
    ctrl: Option<Res<SimControlState>>,
    climate: Option<Res<ClimateVisualAggregate>>,
    frame: Res<SiteOperatingFrame>,
    packages: Option<Res<StudioPackageBook>>,
    camera: Option<Res<MapCameraDesiredRes>>,
    motion: Option<Res<ReducedMotionSettings>>,
    mut book: ResMut<ExhaustParticleBook>,
) {
    let still = motion_still(motion.as_deref());
    // The still mark never moves, so it may follow the option and the plants while paused.
    if paused(ctrl.as_deref()) && !still {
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

    if far || still {
        book.live.clear();
        book.on_show.clear();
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
                    seed: 0.5,
                };
                if let Some(gpu) = pack_puff(&puff, Vec2::ZERO, true) {
                    book.frozen_rows.push(gpu);
                }
            }
        }
        return;
    }
    book.frozen_rows.clear();

    let shown_before = std::mem::take(&mut book.on_show);
    for row in &frame.rows {
        let out_of_view = camera.as_deref().is_some_and(|c| {
            row.look_origin.distance(c.translation.truncate()) > VIEW_REACH_PX / c.scale.x.max(1.0)
        });
        if out_of_view {
            continue;
        }
        book.on_show.push(row.entity);
        let just_reached = camera.is_some() && !shown_before.contains(&row.entity);
        let outlets = outlets_for_row(row, packages.as_deref());
        if outlets.is_empty() {
            continue;
        }
        for outlet in outlets {
            let strength = plume_strength(outlet.load);
            // The live cap follows load too, or every busy plant would look the same.
            let live_cap = (outlet.kind.live_cap() as f32 * strength).ceil() as usize;
            if just_reached {
                book.live.retain(|p| p.entity != row.entity || p.outlet_id != outlet.id);
                fill_plume(&mut book, row.entity, &outlet, strength, live_cap);
            }
            let slot = birth_slot(&mut book, row.entity, &outlet.id);
            book.birth[slot].2 += outlet.kind.steady_rate(outlet.rate_per_s) * strength * dt;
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
                book.born = book.born.wrapping_add(1);
                let seed = (book.born as f32 * 0.618_034).fract();
                book.live.push(LivePuff {
                    seed,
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
            downstream: IVec2::NEG_Y,
            broken: Vec::new(),
            backup: BackupRun::default(),
        }
    }

    #[test]
    fn backup_exhaust_blows_only_while_its_unit_carries_load() {
        let anchor = |kind: &str| OutletAnchor {
            id: kind.into(), kind: kind.into(), local_m: [2.0, 6.0, 2.0], particles_per_s: 4.0,
        };
        let anchors = [anchor("diesel_exhaust"), anchor("gas_exhaust"), anchor("stack_smoke")];
        let outlets = exported_outlets_for_row(Vec2::ZERO, &anchors, |x, y| Some(Vec2::new(x, y)));
        let loads = |r: &SiteOperatingRow| outlets.iter().map(|o| o.drive.load(r)).collect::<Vec<_>>();
        let mut plant = row(Some(0.8), false, 0);
        assert_eq!(loads(&plant), [0.0, 0.0, 0.8], "standby units are silent");
        plant.backup.diesel = 0.5;
        assert_eq!(loads(&plant), [0.5, 0.0, 0.8]);
        assert_eq!((outlets[0].kind, outlets[1].kind), (EmitterKind::StackSmoke, EmitterKind::VentHeat));
        plant.incident = true;
        assert_eq!(loads(&plant), [0.0; 3]);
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
    fn process_catalog_rows_burn_or_smoke_and_mixers_stay_quiet() {
        let mut plant = row(Some(1.0), false, 0);
        plant.catalog_id = Some("industrial_fuel_refinery".into());
        let outlets = outlets_for_row(&plant, None);
        assert!(outlets.iter().any(|o| o.kind == EmitterKind::Flare));
        assert!(outlets.iter().any(|o| o.kind == EmitterKind::StackSmoke));
        assert_eq!(outlets.iter().filter(|o| o.fan).count(), 4);
        plant.catalog_id = Some("industrial_oil_well".into());
        assert!(outlets_for_row(&plant, None).iter().any(|o| o.kind == EmitterKind::Flare));
        plant.catalog_id = Some("concrete_cement_kiln".into());
        let kiln = outlets_for_row(&plant, None);
        assert!(kiln.iter().any(|o| o.kind == EmitterKind::Flare));
        assert_eq!(kiln.iter().filter(|o| o.fan).count(), 2);
        plant.catalog_id = Some("concrete_basic_production_plant".into());
        assert!(outlets_for_row(&plant, None).iter().any(|o| o.kind == EmitterKind::Flare));
        plant.catalog_id = Some("aluminum_alumina_refinery".into());
        assert!(outlets_for_row(&plant, None).iter().any(|o| o.kind == EmitterKind::Flare));
        plant.catalog_id = Some("concrete_mixer_plant".into());
        assert!(outlets_for_row(&plant, None).is_empty());
        plant.catalog_id = Some("aluminum_fabrication_plant".into());
        assert!(outlets_for_row(&plant, None).is_empty());
        plant.catalog_id = Some("gas_turbine_cc".into());
        let gas = outlets_for_row(&plant, None);
        assert_eq!(gas.len(), 1);
        assert_eq!(gas[0].kind, EmitterKind::StackSmoke);
    }

    #[test]
    fn missing_load_or_incident_suppresses_routine_exhaust() {
        assert!(outlets_for_row(&row(None, false, 0), None).is_empty());
        assert!(outlets_for_row(&row(Some(0.0), false, 0), None).is_empty());
        assert!(outlets_for_row(&row(Some(1.0), true, 0), None).is_empty());
    }

    #[test]
    fn steam_packs_white_and_smoke_packs_soot() {
        let steam = LivePuff {
            entity: Entity::from_bits(1),
            outlet_id: "vent".into(),
            kind: EmitterKind::PipeSteam,
            origin: Vec2::new(2.0, 3.0),
            height0_m: 8.0,
            age_s: 0.4,
            seed: 0.0,
        };
        let smoke = LivePuff {
            kind: EmitterKind::StackSmoke,
            ..steam.clone()
        };
        let steam_row = pack_puff(&steam, Vec2::new(4.0, 0.0), false).unwrap();
        let smoke_row = pack_puff(&smoke, Vec2::ZERO, false).unwrap();
        assert_eq!(decode_smoke_tint(steam_row.world_xyz_heat.w).1, EXHAUST_STEAM_TINT);
        assert_eq!(decode_smoke_tint(smoke_row.world_xyz_heat.w).1, EXHAUST_SOOT_TINT);
    }

    #[test]
    fn a_working_flare_burns_and_its_flame_cools_as_it_rises() {
        let at = |age_s| LivePuff {
            entity: Entity::from_bits(1),
            outlet_id: "flare".into(),
            kind: EmitterKind::Flare,
            origin: Vec2::new(2.0, 3.0),
            height0_m: 45.0,
            age_s,
            seed: 0.0,
        };
        let young = pack_puff(&at(0.1), Vec2::ZERO, false).unwrap();
        let old = pack_puff(&at(0.6), Vec2::ZERO, false).unwrap();
        let class = |r: &GpuParticleInstance| ParticleClass::from_class_id(r.ember_class_radius_smoke.y);
        assert_eq!(class(&young), ParticleClass::Ember, "flame, not smoke");
        assert!(young.world_xyz_heat.w > old.world_xyz_heat.w);
        assert!(old.ember_class_radius_smoke.w > young.ember_class_radius_smoke.w);
    }

    #[test]
    fn a_plant_on_low_load_smokes_from_the_start() {
        let mut app = exhaust_app(0.2);
        step(&mut app, 0.1);
        assert_eq!(book(&app).live.len(), 2, "stack and tower each let go a puff at once");
        births(&mut app, 200);
        assert!(book(&app).live.len() >= 10, "{}", book(&app).live.len());
    }

    #[test]
    fn a_plant_far_outside_the_view_makes_no_puffs() {
        let mut app = exhaust_app(1.0);
        set_zoom(&mut app, 64.0);
        app.world_mut().resource_mut::<MapCameraDesiredRes>().translation = Vec3::new(500.0, 500.0, 0.0);
        step(&mut app, 1.0);
        assert!(book(&app).live.is_empty());
    }

    #[test]
    fn a_plume_never_breaks_while_the_plant_runs() {
        let mut app = exhaust_app(1.0);
        births(&mut app, 100);
        for second in 0..30 {
            assert!(births(&mut app, 10) > 0, "no new puff in second {second}");
        }
    }

    #[test]
    fn a_blown_up_stack_stops_smoking() {
        let mut hit = row(Some(1.0), false, 0);
        assert!(outlets_for_row(&hit, None).iter().any(|o| o.kind == EmitterKind::StackSmoke));
        hit.broken = vec![IVec2::new(4, 6)];
        assert!(!outlets_for_row(&hit, None).iter().any(|o| o.kind == EmitterKind::StackSmoke));
    }

    #[test]
    fn a_fan_outlet_is_known_by_its_kit_name() {
        let anchor = |id: &str| OutletAnchor {
            id: id.into(), kind: "cooling_vapour".into(), local_m: [2.0, 12.0, 2.0], particles_per_s: 6.0,
        };
        let placed = exported_outlets_for_row(
            Vec2::ZERO,
            &[
                anchor("cooling_cells_10_01_fan_2"),
                anchor("cooling_cell_bank_112_56_fans"),
                anchor("cooling_tower_hyperbolic_01_01_plume"),
            ],
            |x, y| Some(Vec2::new(x, y)),
        );
        assert_eq!(placed.iter().map(|o| o.fan).collect::<Vec<_>>(), [true, true, false]);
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
            seed: 0.0,
        };
        let still = pack_puff(&puff, Vec2::ZERO, false).unwrap();
        let bent = pack_puff(&puff, Vec2::new(8.0, 0.0), false).unwrap();
        assert!(bent.world_xyz_heat.x > still.world_xyz_heat.x);
        let old = pack_puff(&LivePuff { age_s: 12.0, ..puff }, Vec2::new(4.0, 0.0), false).unwrap();
        let away_m = (old.world_xyz_heat.x - 1.0) * FIRE_TILE_METERS;
        let climbed_m = old.ember_class_radius_smoke.w * FIRE_TILE_METERS / HEIGHT_TO_SCREEN - 12.0;
        assert!(away_m > 3.0 * climbed_m, "an old plume trails downwind: {away_m} m away, {climbed_m} m up");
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
        // One puff each at the start, then stack 3/s and tower 2/s, whole puffs only.
        assert_eq!(book(&full).live.len(), 7);
        assert_eq!(book(&half).live.len(), 5);
    }

    #[test]
    fn a_plant_the_camera_reaches_already_has_its_plume() {
        let mut camera = MapCameraDesiredRes::default();
        camera.scale = Vec3::splat(64.0);
        camera.translation = Vec3::new(4.5, 6.5, 0.0);
        let mut running = exhaust_app(1.0);
        running.insert_resource(camera.clone());
        step(&mut running, 0.01);
        assert!(book(&running).live.iter().any(|p| p.age_s > 6.0), "old smoke is already high up");
        // One that starts while watched builds its plume from the first puff.
        let mut idle = exhaust_app(0.0);
        idle.insert_resource(camera);
        step(&mut idle, 0.01);
        set_load(&mut idle, 1.0);
        step(&mut idle, 0.5);
        assert!(!book(&idle).live.is_empty());
        assert!(book(&idle).live.iter().all(|p| p.age_s < 1.0));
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
        step(&mut app, 13.0);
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
    fn the_outlets_follow_the_reduced_motion_option_at_once() {
        let mut app = exhaust_app(1.0);
        app.init_resource::<PlantOutlets>();
        app.add_systems(Update, publish_plant_outlets);
        step(&mut app, 0.1);
        assert!(!app.world().resource::<PlantOutlets>().still);
        for enabled in [true, false] {
            app.insert_resource(ReducedMotionSettings { enabled });
            step(&mut app, 0.1);
            assert_eq!(app.world().resource::<PlantOutlets>().still, enabled);
        }
    }

    #[test]
    fn reduced_motion_keeps_the_static_mark_at_every_zoom() {
        let mut app = exhaust_app(1.0);
        app.insert_resource(ReducedMotionSettings { enabled: true });
        for zoom in [EXHAUST_FAR_ZOOM_PX * 0.5, EXHAUST_FAR_ZOOM_PX * 2.0, 64.0] {
            set_zoom(&mut app, zoom);
            step(&mut app, 1.0);
            assert!(book(&app).live.is_empty(), "no moving puffs at {zoom} px");
            let mark = book(&app).frozen_rows.clone();
            assert_eq!(mark.len(), 2, "one mark per outlet at {zoom} px");
            step(&mut app, 3.0);
            assert_eq!(book(&app).frozen_rows, mark, "the mark does not move");
        }
        set_load(&mut app, 0.0);
        app.world_mut().resource_mut::<SimControlState>().paused = true;
        step(&mut app, 1.0);
        assert!(book(&app).frozen_rows.is_empty(), "a stopped site shows no mark");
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
