//! Game start for every faction (player and AI), defined in data.
//!
//! `assets/configs/scenario/faction_start_v1.ron` lists, per faction slot: an HQ depot (on good ground
//! near a wished tile on generated worlds ([`StartGround`]), on an exact tile on authored maps, or on
//! the faction's best-supplied held cell), its starter stockpile, its truck fleet and its starting formations (spawned through
//! [`spawn_formation`], so their `Zone{Control}` is what gives the faction territory and fronts). Units are metric: cargo in the cargo's own unit
//! (tonnes for bulk goods, m3 for liquids), capacity in tonnes (m3 for tankers), speed in m/s, and
//! positions in tiles (16 m).
//!
//! The HQ is an ordinary [`LogisticsOrderSite`] depot carrying [`DepotStartingStock`] and
//! [`DepotStartingFleet`]; the order adapter takes both the first time it registers the site (stock
//! at once, trucks when the HQ has its truck yard), so
//! there is one code path for stock and vehicles. AI slots in the config become the
//! [`FactionAiRoster`], and the AI reuses its slot's HQ instead of founding an empty depot.

use std::collections::BTreeMap;
use std::path::PathBuf;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::economy::logistics::orders::{
    CargoClassMask, DepotStartingFleet, DepotStartingStock, FactionSlot, HandLaidFirstYard, LogisticsOrderSite, LogisticsSiteRegistry,
    OwnerId, SiteRole,
};
use crate::combat::balance::{FrontBalance, UnitKind};
use crate::combat::formation::{
    restore_saved_formations_system, spawn_formation, Formation, FormationLoad, FormationLoadQueue, FormationRoster,
};
use crate::economy::logistics::orders::LogisticsOrdersSet;
use crate::engine::states::BaseState;
use crate::strategic::ChunkStrategicOverlay;
use crate::systems::water::WorldStaticWaterDepth;
use crate::terrain::generation::world_generator_enhanced::WorldGenParams;
use crate::terrain::generation::WorldGenDenseTerrainCache;

use super::decide::FactionDoctrine;
use super::perception::perceive_faction;
use super::start_ground::StartGround;
use super::{seed_faction_ai_controllers_system, FactionAiRoster};

/// Repo-relative path of the shipped start config.
pub const FACTION_START_PATH: &str = "assets/configs/scenario/faction_start_v1.ron";
pub const FACTION_START_SCHEMA: u32 = 1;
const METRES_PER_TILE: f32 = crate::economy::logistics::orders::snapshot::METRES_PER_TILE;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FleetClass {
    /// Box truck: bulk, munitions, deployables.
    Freight,
    /// Liquids.
    Tanker,
    /// Personnel.
    Troop,
}

impl FleetClass {
    #[must_use]
    pub const fn mask(self) -> CargoClassMask {
        match self {
            Self::Freight => CargoClassMask::FREIGHT,
            Self::Tanker => CargoClassMask::TANKER,
            Self::Troop => CargoClassMask::TROOP,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StockLine {
    pub cargo: String,
    /// In the cargo's own unit (t, or m3 for liquids).
    pub amount: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FleetLine {
    pub class: FleetClass,
    pub count: u32,
    /// Tonnes (m3 for tankers, seats for troop transports).
    pub capacity: u32,
    pub speed_mps: f32,
}

/// One starting formation on a world tile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormationLine {
    pub kind: UnitKind,
    pub tile: (i32, i32),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum HqPlacement {
    /// The faction's best-supplied held cell; `fallback_tile` when it holds none yet.
    Territory { fallback_tile: (i32, i32) },
    /// Exactly this tile: authored maps, whose roads and yards are laid to it.
    Tile { x: i32, z: i32 },
    /// The nearest dry, gentle, connected ground to this tile: generated worlds, where any fixed
    /// tile may be a lake or a cliff. The faction's formations settle onto the same landmass.
    NearestGoodGround { x: i32, z: i32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactionStart {
    pub slot: u8,
    pub name: String,
    /// `Some(doctrine)` makes the slot an AI faction.
    #[serde(default)]
    pub ai: Option<FactionDoctrine>,
    /// Logistics auto-supply for this faction at start (`None` = the logistics default: AI on,
    /// player off in a windowed game). Same switch as the orders-panel toggle.
    #[serde(default)]
    pub auto_supply: Option<bool>,
    /// Whether the HQ lays its first truck yard itself (`None` = AI yes, player no). The starting
    /// trucks wait for that yard, so a scene that nobody plays sets this for the player's slot.
    #[serde(default)]
    pub lays_first_yard: Option<bool>,
    pub hq: HqPlacement,
    pub stockpile: Vec<StockLine>,
    pub fleet: Vec<FleetLine>,
    /// Formations the faction starts the game with.
    #[serde(default)]
    pub formations: Vec<FormationLine>,
    /// Freight yards the faction starts with (RD-7), each with its trains.
    #[serde(default)]
    pub yards: Vec<YardLine>,
}

impl FactionStart {
    /// Whether the first truck yard is laid without anyone painting it.
    #[must_use]
    pub fn first_yard_lays_itself(&self) -> bool {
        self.lays_first_yard.unwrap_or(self.ai.is_some())
    }
}

/// A starting freight yard on a world tile with `trains` freight trains of `wagons` wagons.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct YardLine {
    pub name: String,
    pub tile: (i32, i32),
    #[serde(default)]
    pub trains: u32,
    #[serde(default = "default_wagons")]
    pub wagons: u8,
}

fn default_wagons() -> u8 {
    12
}

#[derive(Resource, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactionStartConfig {
    pub schema_version: u32,
    /// Frames to wait for overlays (or the world's ground) before using the configured tile as is.
    #[serde(default = "default_territory_wait")]
    pub territory_wait_frames: u32,
    pub factions: Vec<FactionStart>,
}

fn default_territory_wait() -> u32 {
    300
}

impl FactionStartConfig {
    pub fn from_ron(text: &str) -> Result<Self, String> {
        let cfg: Self = ron::de::from_str(text).map_err(|e| e.to_string())?;
        if cfg.schema_version != FACTION_START_SCHEMA {
            return Err(format!(
                "faction start schema {} (expected {FACTION_START_SCHEMA})",
                cfg.schema_version
            ));
        }
        Ok(cfg)
    }

    /// The shipped config, or `None` when the file is missing or malformed (logged).
    #[must_use]
    pub fn load_default() -> Option<Self> {
        Self::load_path(FACTION_START_PATH)
    }

    /// A start config at a repo-relative path (scenes may ship their own, same schema).
    #[must_use]
    pub fn load_path(rel: &str) -> Option<Self> {
        let path = std::env::var_os("CARGO_MANIFEST_DIR")
            .map(PathBuf::from)
            .map_or_else(|| PathBuf::from(rel), |root| root.join(rel));
        let text = std::fs::read_to_string(&path).ok()?;
        match Self::from_ron(&text) {
            Ok(cfg) => Some(cfg),
            Err(e) => {
                bevy::log::warn!("faction start config {} unusable: {e}", path.display());
                None
            }
        }
    }
}

/// Apply each faction's start `auto_supply` choice once (the orders-panel toggle, set by config).
pub fn apply_start_auto_supply_policy_system(
    config: Option<Res<FactionStartConfig>>,
    mut policy: Option<ResMut<crate::economy::logistics::orders::AutoSupplyPolicy>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let (Some(config), Some(policy)) = (config, policy.as_mut()) else {
        return;
    };
    *done = true;
    for f in &config.factions {
        if let Some(on) = f.auto_supply {
            policy.set(crate::economy::logistics::orders::OwnerId(f.slot), on);
        }
    }
}

fn insert_default_faction_start_if_absent(
    mut commands: Commands,
    existing: Option<Res<FactionStartConfig>>,
    launch: Option<Res<crate::engine::launch_args::EngineLaunchArgs>>,
) {
    // Isolation test scenes (buildread, city, fire, weather, water) start without armies.
    if launch.as_ref().is_some_and(|l| !l.test_scene.seeds_faction_forces()) {
        return;
    }
    // A test scene runs by itself, with nobody to paint the player's yard.
    let unattended = launch.is_some_and(|l| l.test_scene != crate::engine::launch_args::TestScene::None);
    if existing.is_none() {
        if let Some(mut cfg) = FactionStartConfig::load_default() {
            if unattended {
                for f in &mut cfg.factions {
                    f.lays_first_yard = f.lays_first_yard.or(Some(true));
                }
            }
            commands.insert_resource(cfg);
        }
    }
}

/// A faction's headquarters depot. One per slot; the AI's depot logic reuses it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactionHq {
    pub slot: u8,
}

/// Where this world lets the [`HqPlacement::NearestGoodGround`] factions start.
/// Sole writer: [`survey_start_ground_system`]; cleared when the world is replaced.
#[derive(Resource, Debug, Default)]
pub struct FactionStartGround {
    ground: Option<StartGround>,
    /// Base tile per faction slot; empty until the world has been surveyed.
    bases: BTreeMap<u8, IVec2>,
    waited: u32,
    /// An earlier world was surveyed here, so the next one replaces it.
    replaced: bool,
}

/// Survey each new world once it is being played, and pick the base tiles on it.
pub fn survey_start_ground_system(
    config: Option<Res<FactionStartConfig>>,
    state: Option<Res<State<BaseState>>>,
    dense: Option<Res<WorldGenDenseTerrainCache>>,
    water: Option<Res<WorldStaticWaterDepth>>,
    params: Option<Res<WorldGenParams>>,
    mut start: ResMut<FactionStartGround>,
    roster: Option<Res<FormationRoster>>,
    formations: Option<ResMut<FormationLoadQueue>>,
) {
    if dense.is_none() && start.ground.is_some() {
        *start = FactionStartGround { replaced: true, ..default() };
    }
    if start.ground.is_some() || state.is_some_and(|s| *s.get() != BaseState::Simulation) {
        return;
    }
    let Some(config) = config else { return };
    let (slots, wishes): (Vec<u8>, Vec<IVec2>) = config
        .factions
        .iter()
        .filter_map(|f| match f.hq {
            HqPlacement::NearestGoodGround { x, z } => Some((f.slot, IVec2::new(x, z))),
            _ => None,
        })
        .unzip();
    if slots.is_empty() {
        return;
    }
    let ground = match (dense, water, params) {
        (Some(d), Some(w), Some(p)) => StartGround::survey(&d, &w, p.elevation_range_m),
        _ => None,
    };
    let bases = ground.as_ref().map(|g| g.place_bases(&wishes)).unwrap_or_default();
    if bases.is_empty() {
        // No world data yet, or a world with no land: do not hold the game up for ever.
        if start.waited < config.territory_wait_frames {
            start.waited += 1;
        } else if start.bases.is_empty() {
            warn!(target: "faction::start", "no ground to start on; bases use their configured tiles {wishes:?}");
            start.bases = slots.into_iter().zip(wishes).collect();
        }
        return;
    }
    for ((slot, wish), base) in slots.iter().zip(&wishes).zip(&bases) {
        let reach = ground.as_ref().map_or(0, |g| g.reach_tiles(*base));
        info!(target: "faction::start", "faction {slot} base at {base} (configured {wish}), landmass of {reach} tiles");
    }
    // A loaded save has no generated ground to survey, so this is a new world. Formations of the
    // one before it, played or loaded, go, and the start force is due again.
    if start.replaced || roster.is_some_and(|r| r.from_save()) {
        if let Some(mut queue) = formations.filter(|q| q.0.is_none()) {
            queue.0 = Some(FormationLoad::NewWorld);
        }
    }
    start.ground = ground;
    start.bases = slots.into_iter().zip(bases).collect();
}

fn tile_centre_m(tile: IVec2) -> Vec2 {
    (tile.as_vec2() + Vec2::splat(0.5)) * METRES_PER_TILE
}

/// Where a save being loaded has this HQ, while the save still waits to be matched to it. The save
/// is matched by position, so the HQ must stand exactly there to get its stock and fleet back.
fn saved_hq_m(registry: Option<&LogisticsSiteRegistry>, slot: u8, name: &str) -> Option<Vec2> {
    registry?
        .pending_rebind
        .iter()
        .find(|s| s.owner == OwnerId(slot) && s.role == SiteRole::Depot && s.name == name)
        .map(|s| Vec2::from(s.world_xz))
}

/// Move HQs that already stand: to where a loaded save has them, and off ground that a new world
/// turned into water, cliff or a cut-off island.
pub fn resettle_standing_hqs_system(
    start: Res<FactionStartGround>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    mut hqs: Query<(&FactionHq, &mut LogisticsOrderSite, &mut Transform)>,
) {
    for (hq, mut site, mut transform) in &mut hqs {
        let Some(at) = site.position_m.map(Vec2::from) else { continue };
        let to = saved_hq_m(registry.as_deref(), hq.slot, &site.name).or_else(|| {
            let ground = start.ground.as_ref().filter(|_| start.is_changed())?;
            let base = *start.bases.get(&hq.slot)?;
            (!ground.holds_base((at / METRES_PER_TILE).floor().as_ivec2())).then(|| tile_centre_m(base))
        });
        if let Some(to) = to.filter(|to| *to != at) {
            site.position_m = Some(to.into());
            transform.translation = Vec3::new(to.x, 0.0, to.y);
        }
    }
}

/// Radius (tiles, 96 m) of the ground a base on a generated world starts with free of trees: room
/// for its yard and first buildings. Clearing more, or a way out, is up to whoever runs it.
const BASE_CLEARING_TILES: i32 = 6;

/// Tiles within [`BASE_CLEARING_TILES`] of `base`.
fn base_clearing(base: IVec2) -> Vec<IVec2> {
    let r = BASE_CLEARING_TILES;
    (-r..=r)
        .flat_map(|dy| (-r..=r).map(move |dx| IVec2::new(dx, dy)))
        .filter(|d| d.length_squared() <= r * r)
        .map(|d| base + d)
        .collect()
}

/// Every base on generated ground stands in a small clearing, which goes along when it is moved.
pub fn clear_ground_round_bases_system(
    mut commands: Commands,
    config: Option<Res<FactionStartConfig>>,
    hqs: Query<(Entity, &FactionHq, &LogisticsOrderSite), Changed<LogisticsOrderSite>>,
) {
    let Some(config) = config else { return };
    for (e, hq, site) in &hqs {
        let generated = config
            .factions
            .iter()
            .any(|f| f.slot == hq.slot && matches!(f.hq, HqPlacement::NearestGoodGround { .. }));
        if let Some(at) = site.position_m.map(Vec2::from).filter(|_| generated) {
            commands.entity(e).try_insert(crate::systems::ecology::stand_works::StandClearArea {
                tiles: base_clearing((at / METRES_PER_TILE).floor().as_ivec2()),
            });
        }
    }
}

/// Spawn the HQ depot of every configured faction that has none (idempotent per slot).
pub fn apply_faction_start_system(
    mut commands: Commands,
    config: Option<Res<FactionStartConfig>>,
    hqs: Query<&FactionHq>,
    overlays: Query<&ChunkStrategicOverlay>,
    start: Res<FactionStartGround>,
    registry: Option<Res<LogisticsSiteRegistry>>,
    mut frames: Local<u32>,
) {
    let Some(config) = config else { return };
    *frames += 1;
    for f in &config.factions {
        if hqs.iter().any(|h| h.slot == f.slot) {
            continue;
        }
        let tile = match &f.hq {
            HqPlacement::Tile { x, z } => IVec2::new(*x, *z),
            HqPlacement::NearestGoodGround { .. } => {
                let saved = saved_hq_m(registry.as_deref(), f.slot, &f.name)
                    .map(|m| (m / METRES_PER_TILE).floor().as_ivec2());
                match saved.or_else(|| start.bases.get(&f.slot).copied()) {
                    Some(t) => t,
                    // The world is not ready yet.
                    None => continue,
                }
            }
            HqPlacement::Territory { fallback_tile } => {
                match perceive_faction(f.slot, overlays.iter()).rear_anchor {
                    Some(t) => t,
                    // Overlays may not be materialized yet: give them time before falling back.
                    None if *frames < config.territory_wait_frames => continue,
                    None => IVec2::new(fallback_tile.0, fallback_tile.1),
                }
            }
        };
        let centre = tile_centre_m(tile);
        let mut hq = commands.spawn((
            Name::new(f.name.clone()),
            FactionHq { slot: f.slot },
            FactionSlot(f.slot),
            Transform::from_xyz(centre.x, 0.0, centre.y),
            GlobalTransform::default(),
            LogisticsOrderSite {
                name: f.name.clone(),
                owner: OwnerId(f.slot),
                role: SiteRole::Depot,
                position_m: Some([centre.x, centre.y]),
            },
            DepotStartingStock(f.stockpile.iter().map(|l| (l.cargo.clone(), l.amount)).collect()),
            DepotStartingFleet(
                f.fleet
                    .iter()
                    .map(|l| (l.class.mask(), l.capacity, l.speed_mps, l.count))
                    .collect(),
            ),
        ));
        if !f.first_yard_lays_itself() {
            hq.insert(HandLaidFirstYard { needed: true });
        }
        for y in &f.yards {
            let c = tile_centre_m(y.tile.into());
            commands.spawn((
                Name::new(y.name.clone()),
                FactionSlot(f.slot),
                Transform::from_xyz(c.x, 0.0, c.y),
                GlobalTransform::default(),
                LogisticsOrderSite {
                    name: y.name.clone(),
                    owner: OwnerId(f.slot),
                    role: SiteRole::Yard,
                    position_m: Some([c.x, c.y]),
                },
                crate::economy::logistics::orders::plugin::YardStartingTrains(y.trains, y.wagons),
            ));
        }
    }
}

/// Spawn every configured faction's starting formations once per slot and world, after the strategic overlay
/// exists (formations project control onto it). A slot that already has formations (a loaded game,
/// a test) is left alone; formations lost in play are not respawned, nor any that a loaded save
/// does not have.
pub fn apply_faction_start_formations_system(
    mut commands: Commands,
    config: Option<Res<FactionStartConfig>>,
    balance: Option<Res<FrontBalance>>,
    formations: Query<&Formation>,
    overlays: Query<(), With<ChunkStrategicOverlay>>,
    start: Res<FactionStartGround>,
    roster: Option<Res<FormationRoster>>,
    mut seeded: Local<std::collections::BTreeSet<u8>>,
    mut seeded_world: Local<u32>,
) {
    let (Some(config), Some(balance)) = (config, balance) else { return };
    let world = roster.as_ref().map_or(0, |r| r.world());
    if overlays.is_empty() || roster.is_some_and(|r| r.from_save()) {
        return;
    }
    if *seeded_world != world {
        *seeded_world = world;
        seeded.clear();
    }
    for f in &config.factions {
        if seeded.contains(&f.slot) {
            continue;
        }
        let base = start.bases.get(&f.slot).copied();
        if base.is_none() && matches!(f.hq, HqPlacement::NearestGoodGround { .. }) {
            continue;
        }
        seeded.insert(f.slot);
        if formations.iter().any(|x| x.faction_slot == f.slot) {
            continue;
        }
        let mut taken = Vec::new();
        for line in &f.formations {
            let mut tile = IVec2::from(line.tile);
            if let (Some(ground), Some(base)) = (start.ground.as_ref(), base) {
                tile = ground.unit_near(tile, base, &taken);
            }
            taken.push(tile);
            spawn_formation(&mut commands, Formation::new(f.slot, line.kind, tile), &balance);
        }
    }
}

/// AI slots of the start config join the roster once; existing roster entries win.
pub fn seed_ai_roster_from_start_config_system(
    config: Option<Res<FactionStartConfig>>,
    mut roster: ResMut<FactionAiRoster>,
    mut done: Local<bool>,
) {
    let Some(config) = config else { return };
    if *done {
        return;
    }
    *done = true;
    for f in &config.factions {
        if let Some(doctrine) = f.ai {
            if !roster.slots.iter().any(|(s, _)| *s == f.slot) {
                roster.slots.push((f.slot, doctrine));
            }
        }
    }
}

/// Loads the shipped config (when present) and runs the start systems.
pub struct FactionStartPlugin;

impl Plugin for FactionStartPlugin {
    fn build(&self, app: &mut App) {
        // Default config at Startup, only if a scene didn't insert its own in PreStartup
        // (plugin order independent).
        app.add_systems(Startup, insert_default_faction_start_if_absent);
        // After a loaded save is read and before sites register, so an HQ is matched to its save.
        app.init_resource::<FactionStartGround>().add_systems(
            Update,
            (
                survey_start_ground_system,
                resettle_standing_hqs_system,
                apply_faction_start_system,
                clear_ground_round_bases_system,
            )
                .chain()
                .after(LogisticsOrdersSet::TagSites)
                .before(LogisticsOrdersSet::Step)
                .before(apply_faction_start_formations_system),
        );
        app.init_resource::<FactionAiRoster>().add_systems(
            Update,
            (
                apply_start_auto_supply_policy_system,
                apply_faction_start_formations_system.after(restore_saved_formations_system),
                seed_ai_roster_from_start_config_system,
            )
                .before(seed_faction_ai_controllers_system),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_start_configs_parse_and_the_dam_valley_has_its_yards() {
        assert!(FactionStartConfig::load_default().is_some(), "faction_start_v1.ron");
        let dam = FactionStartConfig::load_path("assets/configs/scenario/faction_start_dam_valley_v1.ron")
            .expect("dam valley start config");
        let player = dam.factions.iter().find(|f| f.slot == 0).expect("player");
        assert_eq!(player.yards.len(), 2, "RD-7: north and south yard");
        assert_eq!(player.yards.iter().map(|y| y.trains).sum::<u32>(), 1, "one train");
        let first_yards = |rel: &str| -> Vec<bool> {
            let cfg = FactionStartConfig::load_path(rel).expect(rel);
            cfg.factions.iter().map(FactionStart::first_yard_lays_itself).collect()
        };
        assert_eq!(first_yards(FACTION_START_PATH), [false, true], "a player paints theirs, the AI does not");
        for scene in ["dam_valley", "dam_valley_full", "road_lab"] {
            let all = first_yards(&format!("assets/configs/scenario/faction_start_{scene}_v1.ron"));
            assert!(all.iter().all(|own| *own), "{scene} runs without a player");
        }
    }

    const SIDE: u32 = 192;

    /// A flat world with a round lake of `radius` tiles over `centre`.
    fn insert_world(app: &mut App, centre: IVec2, radius: i32) {
        let n = (SIDE * SIDE) as usize;
        let depth_m = (0..n as i32)
            .map(|i| IVec2::new(i % SIDE as i32, i / SIDE as i32))
            .map(|t| if t.distance_squared(centre) < radius * radius { 2.5 } else { 0.0 })
            .collect();
        app.insert_resource(WorldStaticWaterDepth { width: SIDE, height: SIDE, depth_m, stamp: 1 });
        app.insert_resource(WorldGenDenseTerrainCache {
            width: SIDE,
            height: SIDE,
            elevation: vec![0.5; n],
            moisture: vec![0.3; n],
            temperature: vec![0.3; n],
            family: vec![crate::terrain::family::DEFAULT_TERRAIN_FAMILY_ID; n],
            region_index: vec![0; n],
        });
    }

    /// The shipped start, as a normal game runs it.
    fn normal_start() -> App {
        let mut app = App::new();
        app.insert_resource(FactionStartConfig::load_default().expect("shipped start"))
            .init_resource::<WorldGenParams>()
            .insert_resource(FrontBalance::default())
            .add_plugins(FactionStartPlugin);
        app.world_mut().spawn(ChunkStrategicOverlay::new(IVec2::ZERO, UVec2::splat(4)));
        app
    }

    fn base_tile(app: &mut App, slot: u8) -> Option<IVec2> {
        let mut q = app.world_mut().query::<(&FactionHq, &LogisticsOrderSite)>();
        q.iter(app.world())
            .find(|(hq, _)| hq.slot == slot)
            .map(|(_, site)| (Vec2::from(site.position_m.unwrap()) / METRES_PER_TILE).floor().as_ivec2())
    }

    /// The base's own clearing is a disc round the tile it stands on now.
    fn assert_stands_in_its_clearing(app: &mut App, slot: u8) {
        let base = base_tile(app, slot).expect("base placed");
        let mut q = app.world_mut().query::<(&FactionHq, &crate::systems::ecology::stand_works::StandClearArea)>();
        let (_, area) = q.iter(app.world()).find(|(hq, _)| hq.slot == slot).expect("cleared ground");
        for d in [IVec2::ZERO, IVec2::new(6, 0), IVec2::new(0, -6), IVec2::new(4, 4)] {
            assert!(area.tiles.contains(&(base + d)), "{base} + {d}");
        }
        assert!(!area.tiles.contains(&(base + IVec2::new(7, 0))), "the forest beyond is left standing");
    }

    fn wet(app: &App, t: IVec2) -> bool {
        app.world().resource::<WorldStaticWaterDepth>().is_wet_world(t.x, t.y) == Some(true)
    }

    #[test]
    fn a_normal_game_waits_for_its_world_and_starts_everyone_on_dry_ground() {
        let mut app = normal_start();
        app.update();
        assert_eq!(base_tile(&mut app, 0), None, "no base before there is ground to put it on");
        // One lake over the player's configured base, the front line and the rear reserves.
        insert_world(&mut app, IVec2::new(45, 45), 34);
        app.update();
        app.update();
        for slot in [0, 1] {
            let base = base_tile(&mut app, slot).expect("base placed");
            assert!(!wet(&app, base), "faction {slot} base at {base} is in water");
            assert_stands_in_its_clearing(&mut app, slot);
        }
        assert_eq!(base_tile(&mut app, 1), Some(IVec2::new(104, 104)), "good ground is kept");
        let mut formations = app.world_mut().query::<&Formation>();
        let tiles: Vec<IVec2> = formations.iter(app.world()).map(|f| f.tile).collect();
        assert_eq!(tiles.len(), 7);
        assert!(tiles.iter().all(|t| !wet(&app, *t)), "{tiles:?}");
    }

    /// Whichever comes first, a loaded save alone decides which formations exist.
    #[test]
    fn the_start_force_and_a_loaded_save_leave_only_the_saved_formations() {
        use crate::combat::{FormationId, FormationLoad, FormationLoadQueue, SavedFormation, SavedFormations};
        use crate::combat::FormationCondition;
        for start_first in [true, false] {
            for saved_units in [1, 0] {
                let mut app = normal_start();
                app.init_resource::<FormationLoadQueue>()
                    .init_resource::<FormationRoster>()
                    .add_systems(Update, restore_saved_formations_system);
                // A save that is loaded brings no generated ground along.
                app.world_mut().resource_mut::<FactionStartConfig>().territory_wait_frames = 0;
                if start_first {
                    insert_world(&mut app, IVec2::new(10, 150), 5);
                    app.update();
                    app.update();
                    let mut q = app.world_mut().query::<&Formation>();
                    assert_eq!(q.iter(app.world()).count(), 7, "the start force stands");
                    app.world_mut().remove_resource::<WorldGenDenseTerrainCache>();
                }
                let f = Formation::new(0, UnitKind::Armor, IVec2::new(50, 50));
                let unit = SavedFormation::of(FormationId(4), &f, &FormationCondition::default(), None, None);
                let saved = SavedFormations { next_id: 9, units: vec![unit; saved_units] };
                app.world_mut().resource_mut::<FormationLoadQueue>().0 = Some(FormationLoad::Saved(saved));
                app.update();
                app.update();
                let mut q = app.world_mut().query::<(&FormationId, &Formation)>();
                let live: Vec<_> = q.iter(app.world()).map(|(id, f)| (id.0, f.tile)).collect();
                assert_eq!(live, vec![(4, IVec2::new(50, 50)); saved_units], "start_first={start_first}");

                // A new world in the same session starts over.
                insert_world(&mut app, IVec2::new(10, 150), 5);
                for _ in 0..3 {
                    app.update();
                }
                let mut q = app.world_mut().query::<(&FormationId, &Formation)>();
                let ids: Vec<u64> = q.iter(app.world()).map(|(id, _)| id.0).collect();
                assert_eq!(ids.len(), 7, "the start force of the new world");
                assert!(ids.iter().all(|id| *id >= 9), "none of the loaded ones: {ids:?}");
            }
        }
    }

    #[test]
    fn test_scene_bases_keep_their_exact_tiles_even_in_water() {
        let mut app = normal_start();
        let cfg = FactionStartConfig::load_path("assets/configs/scenario/faction_start_road_lab_v1.ron")
            .expect("road lab start config");
        let wanted: Vec<(u8, IVec2)> = cfg
            .factions
            .iter()
            .map(|f| match f.hq {
                HqPlacement::Tile { x, z } => (f.slot, IVec2::new(x, z)),
                _ => panic!("{}: a test scene names exact tiles", f.name),
            })
            .collect();
        app.insert_resource(cfg);
        insert_world(&mut app, wanted[0].1, 40);
        assert!(wet(&app, wanted[0].1), "the lake covers the scene's tile");
        app.update();
        app.update();
        for (slot, tile) in wanted {
            assert_eq!(base_tile(&mut app, slot), Some(tile));
        }
    }

    #[test]
    fn a_world_that_never_comes_still_gets_its_bases() {
        let mut app = normal_start();
        app.world_mut().resource_mut::<FactionStartConfig>().territory_wait_frames = 3;
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(base_tile(&mut app, 0), Some(IVec2::new(24, 24)));
    }

    #[test]
    fn a_loaded_base_returns_to_its_saved_tile_and_a_new_world_moves_it_only_off_bad_ground() {
        use crate::economy::logistics::orders::{SavedSite, SiteId};
        let mut app = normal_start();
        let saved = SavedSite {
            id: SiteId(7),
            name: "Player HQ".into(),
            owner: OwnerId(0),
            role: SiteRole::Depot,
            world_xz: tile_centre_m(IVec2::new(90, 30)).into(),
        };
        let registry = || {
            let mut registry = LogisticsSiteRegistry::default();
            registry.pending_rebind.push(saved.clone());
            registry
        };
        // Fresh process: the save is there before the world is.
        app.insert_resource(registry());
        app.update();
        assert_eq!(base_tile(&mut app, 0), Some(IVec2::new(90, 30)));
        app.world_mut().resource_mut::<LogisticsSiteRegistry>().pending_rebind.clear();
        insert_world(&mut app, IVec2::new(24, 24), 10);
        app.update();
        assert_eq!(base_tile(&mut app, 0), Some(IVec2::new(90, 30)), "a dry saved base stays");

        // A new game in the same session whose lake covers that tile.
        app.world_mut().remove_resource::<WorldGenDenseTerrainCache>();
        app.update();
        insert_world(&mut app, IVec2::new(90, 30), 10);
        app.update();
        let moved = base_tile(&mut app, 0).unwrap();
        assert!(!wet(&app, moved), "{moved}");
        assert_stands_in_its_clearing(&mut app, 0);

        // Loading the save again puts the standing base back where its stock is.
        app.insert_resource(registry());
        app.update();
        assert_eq!(base_tile(&mut app, 0), Some(IVec2::new(90, 30)));
    }
}
