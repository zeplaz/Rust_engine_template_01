//! D1 — drone / air mission intent (AO + packages + MissionBook).
//!
//! Player/AI **enqueue** only ([`MissionIntentQueue`]); [`step_drone_missions_system`] is the sole
//! writer of [`MissionBook`] / [`DroneCombatModifiers`]. Sorties are automated under weather
//! envelopes; **DR-1** successful sorties enqueue physical flights via [`DroneSortieLaunchQueue`].
//!
//! Plan: [`plan_drone_subsystem_fit_v1.md`](../dev/plan_drone_subsystem_fit_v1.md) ·
//! [`plan_drone_families_v1.md`](../dev/plan_drone_families_v1.md) DR-1.

use std::collections::{BTreeMap, HashMap, VecDeque};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::ballistics::MissileBallisticWind;
use super::capability_toe::MissileClass;
use super::drone_doctrine::{doctrine_effect_scale, FactionDroneDoctrine};
use crate::research::{ids as research_ids, ResearchCapabilityBook};
use super::formation::{CombatClock, Formation};
use super::missile_supply::{pulse_missile_sorties, MissilePackage, MissileSortieDump};
use crate::terrain::world_scale_contract::TILE_METRES_GAMEPLAY;
use crate::systems::atmosphere::AtmosphereFrame;
use crate::systems::fire::ChunkSmokeField;
use crate::systems::sim_attention::SimAttentionFrame;
use crate::systems::weather::{
    collect_chunk_smoke_density, evaluate_grounding, smoke01_at_chunk_from_frame, smoke01_at_tile,
    sortie_envelopes_ok, AirOpsProfileId, AirOpsTuning, AirPresentationSortieHint, LinkModality,
    SensorKind, WeatherPollingStations, SMOKE_SAMPLE_CELLS_PER_CHUNK,
};
use crate::terrain::generation::Chunk;

/// Drone role in a formation package / AO (RON/data identity).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DroneRole {
    FpvStrike = 0,
    ReconLoiter = 1,
    AttritCruise = 2,
    MedAttack = 3,
    Interceptor = 4,
    SwarmMember = 5,
}

impl DroneRole {
    pub const ALL: [DroneRole; 6] = [
        DroneRole::FpvStrike,
        DroneRole::ReconLoiter,
        DroneRole::AttritCruise,
        DroneRole::MedAttack,
        DroneRole::Interceptor,
        DroneRole::SwarmMember,
    ];

    #[must_use]
    pub fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub fn air_ops_profile(self) -> AirOpsProfileId {
        match self {
            DroneRole::FpvStrike | DroneRole::SwarmMember => AirOpsProfileId::DroneFpv,
            DroneRole::ReconLoiter | DroneRole::MedAttack => AirOpsProfileId::DroneRecon,
            DroneRole::AttritCruise => AirOpsProfileId::DroneCruise,
            DroneRole::Interceptor => AirOpsProfileId::DroneInterceptor,
        }
    }

    /// RON / catalog name (`FpvStrike`, …).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "FpvStrike" => Some(Self::FpvStrike),
            "ReconLoiter" => Some(Self::ReconLoiter),
            "AttritCruise" => Some(Self::AttritCruise),
            "MedAttack" => Some(Self::MedAttack),
            "Interceptor" => Some(Self::Interceptor),
            "SwarmMember" => Some(Self::SwarmMember),
            _ => None,
        }
    }

    #[must_use]
    pub fn is_mass(self) -> bool {
        matches!(self, DroneRole::FpvStrike | DroneRole::SwarmMember)
    }
}

/// Mission class for a [`DroneAo`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DroneMissionKind {
    Hunt,
    Recon,
    Strike,
    CuasScreen,
    SwarmSaturation,
}

/// Formation-local stock of drones by role (not airframe entities).
///
/// DR-3: [`Self::by_catalog`] tracks air-vehicle catalog generations alongside role slots
/// so G1/G2 stock can mix without a second package type.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DronePackage {
    pub counts: [u32; 6],
    pub modality: LinkModality,
    pub sensor: SensorKind,
    /// D2: 0 = remote only, 1–3 autonomy (capped by research).
    pub autonomy_level: u8,
    /// Counts keyed by `air_vehicles_v1` catalog id (e.g. `owa_prop_g1`).
    pub by_catalog: std::collections::BTreeMap<String, u32>,
}

impl Default for DronePackage {
    fn default() -> Self {
        Self {
            counts: [0; 6],
            modality: LinkModality::Radio,
            sensor: SensorKind::Eo,
            autonomy_level: 0,
            by_catalog: std::collections::BTreeMap::new(),
        }
    }
}

impl DronePackage {
    #[must_use]
    pub fn with_count(role: DroneRole, n: u32) -> Self {
        let mut p = Self::default();
        p.counts[role.index()] = n;
        p
    }

    /// DR-3: seed package with a catalog generation (also bumps the role slot).
    #[must_use]
    pub fn with_catalog(catalog_id: impl Into<String>, role: DroneRole, n: u32) -> Self {
        let mut p = Self::with_count(role, n);
        if n > 0 {
            p.by_catalog.insert(catalog_id.into(), n);
        }
        p
    }

    #[must_use]
    pub fn count(&self, role: DroneRole) -> u32 {
        self.counts[role.index()]
    }

    #[must_use]
    pub fn count_catalog(&self, catalog_id: &str) -> u32 {
        self.by_catalog.get(catalog_id).copied().unwrap_or(0)
    }

    #[must_use]
    pub fn total(&self) -> u32 {
        self.counts.iter().sum()
    }

    /// Consume up to `n` of `role`; returns how many were taken.
    pub fn take(&mut self, role: DroneRole, n: u32) -> u32 {
        let i = role.index();
        let got = self.counts[i].min(n);
        self.counts[i] -= got;
        got
    }

    /// DR-3: spend one airframe of `role`'s newest stocked generation from [`Self::by_catalog`].
    /// Returns the catalog id spent; `None` when the package holds no catalog stock for the role
    /// (legacy role-only stock still flies the role's bound id).
    pub fn take_newest_catalog(
        &mut self,
        role: DroneRole,
        catalog: &super::air_vehicle_catalog::AirVehicleCatalog,
    ) -> Option<String> {
        let id = catalog.newest_stocked_for_role(role, &self.by_catalog)?.to_string();
        if let Some(n) = self.by_catalog.get_mut(&id) {
            *n -= 1;
            if *n == 0 {
                self.by_catalog.remove(&id);
            }
        }
        Some(id)
    }

    /// Credit catalog stock without changing role slots (plant → package transfer).
    pub fn credit_catalog(&mut self, catalog_id: impl Into<String>, n: u32) {
        if n == 0 {
            return;
        }
        let id = catalog_id.into();
        let entry = self.by_catalog.entry(id).or_insert(0);
        *entry = entry.saturating_add(n);
    }
}

/// Optional air-ops zone (AABB tiles). Intent surface for manned/pool air later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AirOpZone {
    pub id: u64,
    pub faction_slot: u8,
    pub min: IVec2,
    pub max: IVec2,
    pub priority: f32,
    pub paused: bool,
}

impl AirOpZone {
    #[must_use]
    pub fn centroid_tile(&self) -> IVec2 {
        IVec2::new((self.min.x + self.max.x) / 2, (self.min.y + self.max.y) / 2)
    }
}

/// Drone area of operations + mission type / primary role (D1: one role per AO).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DroneAo {
    pub id: u64,
    pub faction_slot: u8,
    pub min: IVec2,
    pub max: IVec2,
    pub mission: DroneMissionKind,
    pub role: DroneRole,
    pub priority: f32,
    pub weight: f32,
    pub paused: bool,
}

impl DroneAo {
    #[must_use]
    pub fn centroid_tile(&self) -> IVec2 {
        IVec2::new((self.min.x + self.max.x) / 2, (self.min.y + self.max.y) / 2)
    }
}


/// TAC-11: script a cooperative multi-role package as enqueue intents (recon screen + strike).
/// Deterministic ids: `base_id` / `base_id+1`. Does not mutate the queue — caller enqueues.
#[must_use]
pub fn script_group_package_intents(
    faction_slot: u8,
    base_id: u64,
    area_min: IVec2,
    area_max: IVec2,
) -> Vec<MissionIntent> {
    let recon = DroneAo {
        id: base_id,
        faction_slot,
        min: area_min,
        max: area_max,
        mission: DroneMissionKind::Recon,
        role: DroneRole::ReconLoiter,
        priority: 0.6,
        weight: 1.0,
        paused: false,
    };
    let strike = DroneAo {
        id: base_id.saturating_add(1),
        faction_slot,
        min: area_min,
        max: area_max,
        mission: DroneMissionKind::Strike,
        role: DroneRole::FpvStrike,
        priority: 0.8,
        weight: 1.0,
        paused: false,
    };
    vec![
        MissionIntent::UpsertDroneAo(recon),
        MissionIntent::UpsertDroneAo(strike),
    ]
}

/// Enqueue-only intents (player / AI).
#[derive(Clone, Debug, PartialEq)]
pub enum MissionIntent {
    UpsertAirOpZone(AirOpZone),
    UpsertDroneAo(DroneAo),
    RemoveAirOpZone { id: u64 },
    RemoveDroneAo { id: u64 },
    PauseDroneAo { id: u64, paused: bool },
    /// Supply share 0..1 for an AO (distribution lever; D4 consumes later).
    SetSupplyShare { faction_slot: u8, ao_id: u64, share: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionEnqueueError {
    QueueFull,
}

pub type MissionIntentId = u64;

#[derive(Resource, Clone, Debug)]
pub struct MissionIntentQueue {
    pending: VecDeque<(MissionIntentId, MissionIntent)>,
    next_id: MissionIntentId,
    pub capacity: usize,
}

impl Default for MissionIntentQueue {
    fn default() -> Self {
        Self {
            pending: VecDeque::new(),
            next_id: 1,
            capacity: 4096,
        }
    }
}

impl MissionIntentQueue {
    pub fn enqueue(&mut self, intent: MissionIntent) -> Result<MissionIntentId, MissionEnqueueError> {
        if self.pending.len() >= self.capacity {
            return Err(MissionEnqueueError::QueueFull);
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.pending.push_back((id, intent));
        Ok(id)
    }

    pub fn drain(&mut self) -> Vec<(MissionIntentId, MissionIntent)> {
        self.pending.drain(..).collect()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.pending.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

/// Combat modifiers from successful sorties this pulse (sole writer: mission step).
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct DroneCombatModifiers {
    pub recon_detect_mul: f32,
    pub fpv_firepower_mul: f32,
    /// Soft threat 0..1 after C-UAS reduction.
    pub cruise_threat: f32,
    /// D3: successful interceptor / CUAS screen sorties this pulse.
    pub cuas_intercepts: u32,
}

impl Default for DroneCombatModifiers {
    fn default() -> Self {
        Self {
            recon_detect_mul: 1.0,
            fpv_firepower_mul: 1.0,
            cruise_threat: 0.0,
            cuas_intercepts: 0,
        }
    }
}

/// Dump / matrix counters.
#[derive(Resource, Debug, Clone, Default)]
pub struct DroneMissionDump {
    pub missions_active: u32,
    pub sorties_aborted_wx: u64,
    pub sorties_ok: u64,
    pub ao_count: u32,
    pub samples: u64,
}

/// Sim-owned mission state (sole writer: [`step_drone_missions_system`]).
#[derive(Resource, Clone, Debug, Default)]
pub struct MissionBook {
    pub air_op_zones: BTreeMap<u64, AirOpZone>,
    pub drone_aos: BTreeMap<u64, DroneAo>,
    pub supply_share: BTreeMap<(u8, u64), f32>,
    pub presentation_hints: Vec<AirPresentationSortieHint>,
    pub sorties_ok: u64,
    pub sorties_aborted_wx: u64,
    pub(crate) sortie_acc_s: f32,
}

impl MissionBook {
    #[must_use]
    pub fn active_mission_count(&self) -> u32 {
        self.drone_aos.values().filter(|a| !a.paused).count() as u32
            + self.air_op_zones.values().filter(|z| !z.paused).count() as u32
    }
}

const SORTIE_PULSE_S: f32 = 5.0;
pub(crate) const LINK_FLOOR: f32 = 0.35;
pub(crate) const SENSOR_FLOOR: f32 = 0.35;

fn apply_intents(book: &mut MissionBook, intents: Vec<(MissionIntentId, MissionIntent)>) {
    for (_, intent) in intents {
        match intent {
            MissionIntent::UpsertAirOpZone(z) => {
                book.air_op_zones.insert(z.id, z);
            }
            MissionIntent::UpsertDroneAo(a) => {
                book.drone_aos.insert(a.id, a);
            }
            MissionIntent::RemoveAirOpZone { id } => {
                book.air_op_zones.remove(&id);
            }
            MissionIntent::RemoveDroneAo { id } => {
                book.drone_aos.remove(&id);
                book.supply_share.retain(|&(_, ao), _| ao != id);
            }
            MissionIntent::PauseDroneAo { id, paused } => {
                if let Some(a) = book.drone_aos.get_mut(&id) {
                    a.paused = paused;
                }
            }
            MissionIntent::SetSupplyShare {
                faction_slot,
                ao_id,
                share,
            } => {
                book.supply_share
                    .insert((faction_slot, ao_id), share.clamp(0.0, 1.0));
            }
        }
    }
}

fn default_modality(role: DroneRole) -> LinkModality {
    match role {
        DroneRole::FpvStrike | DroneRole::SwarmMember => LinkModality::Radio,
        DroneRole::ReconLoiter => LinkModality::SatRelay,
        DroneRole::AttritCruise => LinkModality::Autonomy,
        DroneRole::MedAttack | DroneRole::Interceptor => LinkModality::Radio,
    }
}

fn effective_modality(
    pkg: &DronePackage,
    role: DroneRole,
    research: &ResearchCapabilityBook,
) -> LinkModality {
    let mut m = pkg.modality;
    if matches!(m, LinkModality::Fiber) && !research.unlocked(research_ids::COMMS_FIBER_OPS) {
        m = LinkModality::Radio;
    }
    let auto_cap = research.max_uas_autonomy_level();
    let level = pkg.autonomy_level.min(auto_cap);
    if level >= 2 {
        m = LinkModality::Autonomy;
    } else if matches!(role, DroneRole::AttritCruise) && level >= 1 {
        m = LinkModality::Autonomy;
    }
    let _ = default_modality(role);
    m
}

fn effective_sensor(pkg: &DronePackage, research: &ResearchCapabilityBook) -> SensorKind {
    match pkg.sensor {
        SensorKind::Ir if !research.unlocked(research_ids::SENSOR_SEEKER_IR) => SensorKind::Eo,
        other => other,
    }
}

/// Pulse sorties for all active drone AOs (pure-ish core for tests + system).
/// Returns physical flight launches (DR-1) for successful sorties.
/// Uses the embedded air-vehicle catalog; the system passes the loaded one via
/// [`pulse_drone_sorties_with_catalog`].
#[allow(clippy::too_many_arguments)]
pub fn pulse_drone_sorties(
    book: &mut MissionBook,
    mods: &mut DroneCombatModifiers,
    packages: &mut [(Entity, &Formation, &mut DronePackage)],
    tuning: &AirOpsTuning,
    stations: Option<&WeatherPollingStations>,
    research: &ResearchCapabilityBook,
    doctrine: &FactionDroneDoctrine,
    smoke_by_chunk: Option<&HashMap<IVec2, f32>>,
    faction_allowed: &dyn Fn(u8) -> bool,
) -> Vec<DroneSortieLaunch> {
    pulse_drone_sorties_with_catalog(
        book,
        mods,
        packages,
        tuning,
        stations,
        research,
        doctrine,
        smoke_by_chunk,
        faction_allowed,
        super::air_vehicle_catalog::AirVehicleCatalog::embedded(),
    )
}

/// [`pulse_drone_sorties`] with an explicit catalog (DR-3 generation pick).
#[allow(clippy::too_many_arguments)]
pub fn pulse_drone_sorties_with_catalog(
    book: &mut MissionBook,
    mods: &mut DroneCombatModifiers,
    packages: &mut [(Entity, &Formation, &mut DronePackage)],
    tuning: &AirOpsTuning,
    stations: Option<&WeatherPollingStations>,
    research: &ResearchCapabilityBook,
    doctrine: &FactionDroneDoctrine,
    smoke_by_chunk: Option<&HashMap<IVec2, f32>>,
    faction_allowed: &dyn Fn(u8) -> bool,
    catalog: &super::air_vehicle_catalog::AirVehicleCatalog,
) -> Vec<DroneSortieLaunch> {
    *mods = DroneCombatModifiers::default();
    book.presentation_hints.clear();

    let mut aos: Vec<DroneAo> = book.drone_aos.values().cloned().collect();
    aos.sort_by(|a, b| {
        b.priority
            .partial_cmp(&a.priority)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });

    let cells = UVec2::splat(SMOKE_SAMPLE_CELLS_PER_CHUNK);
    let empty_smoke = HashMap::new();
    let smoke_map = smoke_by_chunk.unwrap_or(&empty_smoke);
    let tm = TILE_METRES_GAMEPLAY.max(1e-3);

    let mut recon_ok = 0u32;
    let mut fpv_ok = 0u32;
    let mut cruise_ok = 0u32;
    let mut cuas_ok = 0u32;
    let mut launches = Vec::new();

    for ao in aos {
        if ao.paused || !faction_allowed(ao.faction_slot) {
            continue;
        }
        if matches!(ao.role, DroneRole::AttritCruise)
            && !research.unlocked(research_ids::MANUF_CRUISE_LINE)
        {
            // Soft gate: cruise attrition sorties need manuf.cruise_line (shared with plants).
            continue;
        }
        let c = ao.centroid_tile();
        let mut best: Option<(usize, i32)> = None;
        for (i, (_, f, p)) in packages.iter().enumerate() {
            if f.faction_slot != ao.faction_slot || p.count(ao.role) == 0 {
                continue;
            }
            let d = (f.tile - c).abs().x + (f.tile - c).abs().y;
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        let Some((idx, _)) = best else {
            continue;
        };
        let (launcher_e, f, pkg) = &mut packages[idx];
        let modality = effective_modality(pkg, ao.role, research);
        let sensor = effective_sensor(pkg, research);
        let profile = tuning.profile_or_default(ao.role.air_ops_profile());
        let sample = stations
            .filter(|s| s.ready)
            .map(|s| s.sample_at_tile(c))
            .unwrap_or_default();
        // Smoke baked into MissionSenseFrame (CQ-69); no live AtmosphereClipmapStack read.
        let smoke01 = smoke01_at_tile(c, cells, smoke_map, None);
        // D2: research resist into envelope floors (implemented via higher effective resist in checks).
        let link_r = research.link_resist(profile.link_resist);
        let sens_r = research.sensor_resist(profile.sensor_resist);
        let mut gated_profile = profile.clone();
        gated_profile.link_resist = link_r;
        gated_profile.sensor_resist = sens_r;
        let ok = sortie_envelopes_ok(
            &sample,
            &gated_profile,
            smoke01,
            modality,
            sensor,
            LINK_FLOOR,
            SENSOR_FLOOR,
        ) && !evaluate_grounding(&sample, &gated_profile, None).is_grounded();

        let wind = sample.wind_mps;
        let heading = if wind.length_squared() > 1e-4 {
            wind.normalize()
        } else {
            Vec2::X
        };
        book.presentation_hints.push(AirPresentationSortieHint {
            mission_id: ao.id,
            role_mass: ao.role.is_mass(),
            wind_mps: wind,
            heading,
            path_samples_m: Vec::new(),
            sortie_tick: book.sorties_ok.wrapping_add(book.sorties_aborted_wx),
        });

        if !ok {
            book.sorties_aborted_wx = book.sorties_aborted_wx.wrapping_add(1);
            continue;
        }

        let expend = matches!(
            ao.role,
            DroneRole::FpvStrike
                | DroneRole::AttritCruise
                | DroneRole::SwarmMember
                | DroneRole::MedAttack
                | DroneRole::Interceptor
        );
        if expend && pkg.take(ao.role, 1) == 0 {
            continue;
        }
        // DR-3: the spent airframe comes off the newest stocked generation.
        let catalog_id = if expend {
            pkg.take_newest_catalog(ao.role, catalog)
        } else {
            catalog.newest_stocked_for_role(ao.role, &pkg.by_catalog).map(str::to_string)
        };

        book.sorties_ok = book.sorties_ok.wrapping_add(1);
        match ao.role {
            DroneRole::ReconLoiter => recon_ok += 1,
            DroneRole::FpvStrike | DroneRole::SwarmMember => fpv_ok += 1,
            DroneRole::AttritCruise | DroneRole::MedAttack => cruise_ok += 1,
            DroneRole::Interceptor => cuas_ok += 1,
        }
        if matches!(ao.mission, DroneMissionKind::CuasScreen) {
            cuas_ok += 1;
        }

        // DR-1: physical flight so radars / engagement can see the airframe.
        let origin_xz = Vec2::new(f.tile.x as f32 + 0.5, f.tile.y as f32 + 0.5) * tm;
        let target_xz = Vec2::new(c.x as f32 + 0.5, c.y as f32 + 0.5) * tm;
        let wind_opt = stations.filter(|s| s.ready).map(|_| MissileBallisticWind {
            sample,
            drift_coef: 0.35,
            max_wind_mps: 25.0,
        });
        // Only enqueue when path has length (same tile → skip zero-range).
        if (target_xz - origin_xz).length_squared() > 1.0 {
            launches.push(DroneSortieLaunch {
                faction_slot: ao.faction_slot,
                origin_xz,
                target_xz,
                role: ao.role,
                wind: wind_opt,
                launcher_id: Some(launcher_e.to_bits()),
                catalog_id,
            });
        }
    }

    // D6: doctrine scales strike effects per first active AO faction (or slot 0).
    let doc = doctrine_for_book(book, doctrine);
    let strike_scale = doctrine_effect_scale(doc);

    if recon_ok > 0 {
        mods.recon_detect_mul = (1.0 + 0.08 * recon_ok as f32).min(1.35);
    }
    if fpv_ok > 0 {
        // Doctrine scales the *bonus*, never pulls baseline firepower below 1.
        mods.fpv_firepower_mul = (1.0 + 0.10 * fpv_ok as f32 * strike_scale).min(1.50);
    }
    let raw_cruise = if cruise_ok > 0 {
        (0.15 * cruise_ok as f32 * strike_scale).clamp(0.0, 1.0)
    } else {
        0.0
    };
    // D3: each CUAS intercept cuts cruise threat.
    mods.cuas_intercepts = cuas_ok;
    let cut = (0.12 * cuas_ok as f32).min(raw_cruise);
    mods.cruise_threat = (raw_cruise - cut).clamp(0.0, 1.0);
    launches
}

fn doctrine_for_book(
    book: &MissionBook,
    doctrine: &FactionDroneDoctrine,
) -> crate::strategic::DroneDoctrine {
    book.drone_aos
        .values()
        .next()
        .map(|a| doctrine.get(a.faction_slot))
        .unwrap_or_else(|| doctrine.get(0))
}

fn refresh_dump(book: &MissionBook, dump: &mut DroneMissionDump) {
    dump.missions_active = book.active_mission_count();
    dump.ao_count = book.drone_aos.len() as u32;
    dump.sorties_aborted_wx = book.sorties_aborted_wx;
    dump.sorties_ok = book.sorties_ok;
}

/// One successful drone sortie → physical flight (DR-1).
#[derive(Clone, Debug)]
pub struct DroneSortieLaunch {
    pub faction_slot: u8,
    pub origin_xz: Vec2,
    pub target_xz: Vec2,
    pub role: DroneRole,
    pub wind: Option<MissileBallisticWind>,
    pub launcher_id: Option<u64>,
    /// DR-3: stocked base catalog id spent for this sortie (`None` → role / faction default).
    pub catalog_id: Option<String>,
}

/// Drained by [`apply_drone_sortie_launches_system`] into [`FlightLaunchQueue`].
#[derive(Resource, Default, Debug)]
pub struct DroneSortieLaunchQueue {
    pub pending: Vec<DroneSortieLaunch>,
}

/// Metres/step + warhead stub by role (DR-1 v1 profiles).
#[must_use]
/// Cross-domain sense for drone/missile pulses (RULE-NARROW-SYSTEMS §3.4).
/// Sole writer: [`publish_mission_sense_frame_system`].
#[derive(Resource, Debug, Clone, Default)]
pub struct MissionSenseFrame {
    pub ready: bool,
    pub stations: WeatherPollingStations,
    pub smoke_by_chunk: HashMap<IVec2, f32>,
    /// Bit `i` set ⇒ faction slot `i` may pulse sorties (slots ≥64 always allowed).
    pub faction_sortie_mask: u64,
}

impl MissionSenseFrame {
    #[must_use]
    pub fn allows_faction(&self, slot: u8) -> bool {
        if !self.ready {
            return true;
        }
        if slot >= 64 {
            return true;
        }
        self.faction_sortie_mask & (1u64 << slot) != 0
    }

    #[must_use]
    pub fn stations_ready(&self) -> Option<&WeatherPollingStations> {
        self.ready.then_some(&self.stations).filter(|s| s.ready)
    }
}

/// Publish weather / attention / smoke into [`MissionSenseFrame`] (CQ-69).
pub fn publish_mission_sense_frame_system(
    stations: Option<Res<WeatherPollingStations>>,
    attention: Option<Res<SimAttentionFrame>>,
    atmosphere: Option<Res<AtmosphereFrame>>,
    smoke_q: Query<(&Chunk, &ChunkSmokeField)>,
    mut frame: ResMut<MissionSenseFrame>,
) {
    let mut smoke = collect_chunk_smoke_density(&smoke_q);
    if let Some(atmo) = atmosphere.as_deref() {
        // Fill gaps for polled weather chunks from AtmosphereFrame smoke.
        if let Some(st) = stations.as_deref() {
            for &chunk in st.by_chunk.keys() {
                smoke
                    .entry(chunk)
                    .or_insert_with(|| smoke01_at_chunk_from_frame(chunk, atmo));
            }
        }
    }
    let mut mask = u64::MAX;
    if let Some(att) = attention.as_deref() {
        mask = 0;
        for slot in 0u8..64 {
            if att.tier_for_faction_slot(slot).allows_sortie_pulse() {
                mask |= 1u64 << slot;
            }
        }
    }
    frame.stations = stations.as_deref().cloned().unwrap_or_default();
    frame.smoke_by_chunk = smoke;
    frame.faction_sortie_mask = mask;
    frame.ready = true;
}

/// Mission-domain writers. Cross-domain side effects stay on
/// [`MissileSortieLaunchQueue`] → owner apply (RULE-NARROW-SYSTEMS §3.2).
#[derive(SystemParam)]
pub struct MissionStepWriters<'w> {
    pub queue: ResMut<'w, MissionIntentQueue>,
    pub book: ResMut<'w, MissionBook>,
    pub mods: ResMut<'w, DroneCombatModifiers>,
    pub dump: ResMut<'w, DroneMissionDump>,
    pub missile_dump: ResMut<'w, MissileSortieDump>,
    pub launch_q: ResMut<'w, super::missile_supply::MissileSortieLaunchQueue>,
    pub drone_launch_q: ResMut<'w, DroneSortieLaunchQueue>,
}

/// Mission-domain reads + one published sense frame (CQ-69).
#[derive(SystemParam)]
pub struct MissionStepReads<'w> {
    pub clock: Res<'w, CombatClock>,
    pub tuning: Res<'w, AirOpsTuning>,
    pub research: Res<'w, ResearchCapabilityBook>,
    pub doctrine: Res<'w, FactionDroneDoctrine>,
    pub sense: Res<'w, MissionSenseFrame>,
    pub catalog: Option<Res<'w, super::air_vehicle_catalog::AirVehicleCatalog>>,
}

#[derive(SystemParam)]
pub struct MissionStepQueries<'w, 's> {
    pub packages: Query<'w, 's, (Entity, &'static Formation, &'static mut DronePackage)>,
    pub missile_packages:
        Query<'w, 's, (Entity, &'static Formation, &'static mut MissilePackage)>,
}

/// Sole writer of [`MissionBook`], [`DroneCombatModifiers`], [`DroneMissionDump`].
/// Also pulses P6 missile sorties (consumes [`MissilePackage`]; updates [`MissileSortieDump`]).
pub fn step_drone_missions_system(
    mut w: MissionStepWriters,
    r: MissionStepReads,
    mut q: MissionStepQueries,
) {
    apply_intents(&mut w.book, w.queue.drain());

    if r.clock.dt_s <= 0.0 {
        refresh_dump(&w.book, &mut w.dump);
        return;
    }
    w.book.sortie_acc_s += r.clock.dt_s;
    if w.book.sortie_acc_s < SORTIE_PULSE_S {
        refresh_dump(&w.book, &mut w.dump);
        return;
    }
    w.book.sortie_acc_s = 0.0;

    let allow = |slot: u8| r.sense.allows_faction(slot);
    let stations = r.sense.stations_ready();
    let smoke_by_chunk = &r.sense.smoke_by_chunk;

    let mut rows: Vec<(Entity, Formation, DronePackage)> = q
        .packages
        .iter_mut()
        .map(|(e, f, p)| (e, f.clone(), p.clone()))
        .collect();
    rows.sort_by_key(|(e, _, _)| e.to_bits());

    {
        let mut refs: Vec<(Entity, &Formation, &mut DronePackage)> = rows
            .iter_mut()
            .map(|(e, f, p)| (*e, &*f, p))
            .collect();
        let catalog = r
            .catalog
            .as_deref()
            .unwrap_or_else(|| super::air_vehicle_catalog::AirVehicleCatalog::embedded());
        let drone_launches = pulse_drone_sorties_with_catalog(
            &mut w.book,
            &mut w.mods,
            &mut refs,
            &r.tuning,
            stations,
            &r.research,
            &r.doctrine,
            Some(smoke_by_chunk),
            &allow,
            catalog,
        );
        w.drone_launch_q.pending.extend(drone_launches);
    }

    for (e, _, p) in &rows {
        if let Ok((_, _, mut live)) = q.packages.get_mut(*e) {
            *live = p.clone();
        }
    }

    // P6: AirOpZone sorties consume nearest missile magazine under weather envelope.
    let mut m_rows: Vec<(Entity, Formation, MissilePackage)> = q
        .missile_packages
        .iter_mut()
        .map(|(e, f, p)| (e, f.clone(), p.clone()))
        .collect();
    m_rows.sort_by_key(|(e, _, _)| e.to_bits());
    let mut launches = Vec::new();
    {
        let mut refs: Vec<(Entity, &Formation, &mut MissilePackage)> = m_rows
            .iter_mut()
            .map(|(e, f, p)| (*e, &*f, p))
            .collect();
        // AD-3: SAMs stay on interceptor sites — air-op sorties only spend GenericCruise.
        launches.extend(pulse_missile_sorties(
            &w.book,
            &mut w.missile_dump,
            &mut refs,
            &r.tuning,
            stations,
            MissileClass::GenericCruise,
            &allow,
        ));
    }
    for (e, _, p) in &m_rows {
        if let Ok((_, _, mut live)) = q.missile_packages.get_mut(*e) {
            *live = p.clone();
        }
    }

    w.launch_q.pending.extend(launches);

    w.dump.samples = w.dump.samples.wrapping_add(1);
    refresh_dump(&w.book, &mut w.dump);
}

/// JetFuel (order-sim units, tonnes) a front spends per launched drone sortie.
pub const JET_FUEL_PER_SORTIE: u32 = 1;

/// DR-1: enqueue drone flights from successful sorties (separate system — SystemParam budget).
pub fn apply_drone_sortie_launches_system(
    mut launch_q: ResMut<DroneSortieLaunchQueue>,
    catalog: Option<Res<super::air_vehicle_catalog::AirVehicleCatalog>>,
    mut flights: Option<ResMut<super::ballistics::FlightLaunchQueue>>,
    mut audio: Option<ResMut<crate::audio::AudioOneShotQueue>>,
    mut fuel_pool: ResMut<super::front_stock_pool::FrontStockPoolFrame>,
    mut stock_requests: MessageWriter<crate::economy::logistics::orders::LogisticsOrderRequest>,
    mut warned_short: Local<bool>,
) {
    if launch_q.pending.is_empty() {
        return;
    }
    let launches = std::mem::take(&mut launch_q.pending);
    // Each launched sortie burns JetFuel from its side's front stock. A shortfall is logged once and
    // the sortie still flies this pass; a later pass may gate sorties on JetFuel.
    for launch in &launches {
        let took = fuel_pool.pool.consume_tag_up_to(
            launch.faction_slot,
            "JetFuel",
            JET_FUEL_PER_SORTIE,
            &mut stock_requests,
        );
        if took < JET_FUEL_PER_SORTIE && !*warned_short {
            *warned_short = true;
            warn!(
                "drone sortie for faction {} flew without JetFuel in front stock (not gated yet)",
                launch.faction_slot
            );
        }
    }
    let Some(flights) = flights.as_mut() else {
        return;
    };
    // DR-0: speed / blast / class resolve from the catalog id bound to the drone role.
    let catalog = catalog
        .as_deref()
        .unwrap_or_else(|| super::air_vehicle_catalog::AirVehicleCatalog::embedded());
    for launch in launches {
        if let Some(audio) = audio.as_mut() {
            audio.push_combat(
                crate::audio::AudioOneShotKind::MissileLaunch,
                launch.origin_xz,
            );
        }
        // DR-3: fly the stocked generation; DR-4: as this faction's variant of it when one exists.
        // No catalog stock → the faction's preferred id, else the global role bind.
        let stats = match launch.catalog_id.as_deref() {
            Some(base) => catalog.flight_stats(catalog.faction_flown_id(
                launch.faction_slot,
                launch.role,
                base,
            )),
            None => match catalog.preferred_drone_id(launch.faction_slot, launch.role) {
                Some(id) => catalog.flight_stats(id),
                None => catalog.slot_stats(launch.role),
            },
        };
        let blast = stats.blast.unwrap_or(super::air_vehicle_catalog::AirVehicleBlast {
            radius_m: 0.5,
            peak_damage: 0.0,
            penetration_m: 0.0,
        });
        flights.enqueue(super::ballistics::FlightLaunchRequest {
            origin: launch.origin_xz,
            target: launch.target_xz,
            speed_m_per_step: stats.speed_m_per_step,
            blast_radius_m: blast.radius_m,
            peak_damage: blast.peak_damage,
            penetration_m: blast.penetration_m,
            kind: super::ballistics::BallisticKind::Missile,
            class: stats.class,
            faction_slot: launch.faction_slot,
            launcher_id: launch.launcher_id,
            wind: launch.wind,
            interceptor: None,
            is_decoy: stats.is_decoy,
            manoeuvre_amp_m: 0.0,
        });
    }
}

/// FIDELITY-1: enqueue flights + audio from missile sorties (separate system — SystemParam budget).
/// Ballistics sole writer applies [`FlightLaunchQueue`] (AD-0).
pub fn apply_missile_sortie_launches_system(
    mut launch_q: ResMut<super::missile_supply::MissileSortieLaunchQueue>,
    warheads: Option<Res<super::warheads::WarheadCatalog>>,
    catalog: Option<Res<super::air_vehicle_catalog::AirVehicleCatalog>>,
    mut flights: Option<ResMut<super::ballistics::FlightLaunchQueue>>,
    mut audio: Option<ResMut<crate::audio::AudioOneShotQueue>>,
) {
    if launch_q.pending.is_empty() {
        return;
    }
    let launches = std::mem::take(&mut launch_q.pending);
    // DR-0: air-op sorties spend the GenericCruise magazine — class + speed from its catalog id.
    let stats = catalog
        .as_deref()
        .unwrap_or_else(|| super::air_vehicle_catalog::AirVehicleCatalog::embedded())
        .slot_stats(MissileClass::GenericCruise);
    let wh = warheads
        .as_ref()
        .map(|c| c.default_def().clone())
        .unwrap_or_else(|| super::warheads::WarheadCatalog::default().default_def().clone());
    for launch in launches {
        if let Some(audio) = audio.as_mut() {
            audio.push_warning(
                crate::audio::AudioOneShotKind::LaunchWarning,
                Some(launch.origin_xz),
            );
            audio.push_combat(
                crate::audio::AudioOneShotKind::MissileLaunch,
                launch.origin_xz,
            );
        }
        if let Some(q) = flights.as_mut() {
            // Radius/damage from warhead table (DF-7); speed/class from the catalog entry.
            let mut req = super::ballistics::FlightLaunchRequest::cruise_subsonic(
                launch.origin_xz,
                launch.target_xz,
                stats.speed_m_per_step,
                wh.blast_radius_m,
                wh.peak_damage,
                wh.penetration_m,
                super::ballistics::BallisticKind::Missile,
                launch.faction_slot,
                launch.wind,
            );
            req.class = stats.class;
            q.enqueue(req);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::balance::UnitKind;
    use crate::combat::drone_doctrine::FactionDroneDoctrine;
    use crate::research::ResearchCapabilityBook;
    use crate::systems::weather::WeatherSample;

    fn ao(id: u64, role: DroneRole) -> DroneAo {
        DroneAo {
            id,
            faction_slot: 0,
            min: IVec2::new(0, 0),
            max: IVec2::new(10, 10),
            mission: DroneMissionKind::Hunt,
            role,
            priority: 1.0,
            weight: 1.0,
            paused: false,
        }
    }

    #[test]
    fn intent_upserts_ao() {
        let mut q = MissionIntentQueue::default();
        let mut book = MissionBook::default();
        q.enqueue(MissionIntent::UpsertDroneAo(ao(7, DroneRole::ReconLoiter)))
            .unwrap();
        apply_intents(&mut book, q.drain());
        assert_eq!(book.drone_aos.len(), 1);
        assert_eq!(book.active_mission_count(), 1);
    }

    #[test]
    fn calm_recon_sortie_raises_detect_mul() {
        let mut book = MissionBook::default();
        book.drone_aos.insert(1, ao(1, DroneRole::ReconLoiter));
        let mut mods = DroneCombatModifiers::default();
        let f = Formation::new(0, UnitKind::Recon, IVec2::new(5, 5));
        let mut pkg = DronePackage::with_count(DroneRole::ReconLoiter, 3);
        pkg.modality = LinkModality::SatRelay;
        let e = Entity::from_bits(1);
        let mut rows = vec![(e, &f, &mut pkg)];
        let _ = pulse_drone_sorties(
            &mut book,
            &mut mods,
            &mut rows,
            &AirOpsTuning::default(),
            None,
            &ResearchCapabilityBook::default(),
            &FactionDroneDoctrine::default(),
            None,
            &|_| true,
        );
        assert!(book.sorties_ok >= 1);
        assert!(mods.recon_detect_mul > 1.0);
        assert_eq!(pkg.count(DroneRole::ReconLoiter), 3, "recon does not expend");
        assert!(!book.presentation_hints.is_empty());
    }

    #[test]
    fn storm_sample_fails_fpv_envelopes() {
        let tuning = AirOpsTuning::default();
        let profile = tuning.profile_or_default(AirOpsProfileId::DroneFpv);
        let storm = WeatherSample {
            wind_mps: Vec2::new(25.0, 0.0),
            gust_mps: 28.0,
            visibility_m: 200.0,
            fog: 0.9,
            lightning: 0.9,
            ..Default::default()
        };
        assert!(!sortie_envelopes_ok(
            &storm,
            profile,
            0.9,
            LinkModality::Radio,
            SensorKind::Eo,
            LINK_FLOOR,
            SENSOR_FLOOR,
        ));
    }

    #[test]
    fn fpv_expends_stock_on_success() {
        let mut book = MissionBook::default();
        book.drone_aos.insert(1, ao(1, DroneRole::FpvStrike));
        let mut mods = DroneCombatModifiers::default();
        let f = Formation::new(0, UnitKind::Infantry, IVec2::new(5, 5));
        let mut pkg = DronePackage::with_count(DroneRole::FpvStrike, 2);
        let e = Entity::from_bits(3);
        let mut rows = vec![(e, &f, &mut pkg)];
        let _ = pulse_drone_sorties(
            &mut book,
            &mut mods,
            &mut rows,
            &AirOpsTuning::default(),
            None,
            &ResearchCapabilityBook::default(),
            &FactionDroneDoctrine::default(),
            None,
            &|_| true,
        );
        assert_eq!(pkg.count(DroneRole::FpvStrike), 1);
        assert!(mods.fpv_firepower_mul > 1.0);
    }

    #[test]
    fn cuas_interceptor_cuts_cruise_threat() {
        let mut book = MissionBook::default();
        book.drone_aos.insert(
            1,
            DroneAo {
                id: 1,
                faction_slot: 0,
                min: IVec2::ZERO,
                max: IVec2::new(10, 10),
                mission: DroneMissionKind::Strike,
                role: DroneRole::AttritCruise,
                priority: 1.0,
                weight: 1.0,
                paused: false,
            },
        );
        book.drone_aos.insert(
            2,
            DroneAo {
                id: 2,
                faction_slot: 0,
                min: IVec2::ZERO,
                max: IVec2::new(10, 10),
                mission: DroneMissionKind::CuasScreen,
                role: DroneRole::Interceptor,
                priority: 2.0,
                weight: 1.0,
                paused: false,
            },
        );
        let mut mods = DroneCombatModifiers::default();
        let f = Formation::new(0, UnitKind::AirDefense, IVec2::new(5, 5));
        let mut pkg = DronePackage::default();
        pkg.counts[DroneRole::AttritCruise.index()] = 2;
        pkg.counts[DroneRole::Interceptor.index()] = 2;
        let e = Entity::from_bits(9);
        let mut rows = vec![(e, &f, &mut pkg)];
        let mut research = ResearchCapabilityBook::default();
        research.unlock(crate::research::ids::MANUF_CRUISE_LINE);
        let _ = pulse_drone_sorties(
            &mut book,
            &mut mods,
            &mut rows,
            &AirOpsTuning::default(),
            None,
            &research,
            &FactionDroneDoctrine::default(),
            None,
            &|_| true,
        );
        assert!(mods.cuas_intercepts >= 1);
    }

    #[test]
    fn dense_smoke_aborts_radio_fpv() {
        let mut book = MissionBook::default();
        book.drone_aos.insert(1, ao(1, DroneRole::FpvStrike));
        let mut mods = DroneCombatModifiers::default();
        let f = Formation::new(0, UnitKind::Infantry, IVec2::new(5, 5));
        let mut pkg = DronePackage::with_count(DroneRole::FpvStrike, 2);
        pkg.modality = LinkModality::Radio;
        pkg.sensor = SensorKind::Eo;
        let e = Entity::from_bits(11);
        let mut rows = vec![(e, &f, &mut pkg)];
        let mut smoke = HashMap::new();
        // AO centroid (5,5) → chunk (0,0) at 16 cells/chunk.
        smoke.insert(IVec2::ZERO, 1.0);
        let _ = pulse_drone_sorties(
            &mut book,
            &mut mods,
            &mut rows,
            &AirOpsTuning::default(),
            None,
            &ResearchCapabilityBook::default(),
            &FactionDroneDoctrine::default(),
            Some(&smoke),
            &|_| true,
        );
        assert!(book.sorties_aborted_wx >= 1);
        assert_eq!(pkg.count(DroneRole::FpvStrike), 2, "aborted sortie does not expend");
    }

    #[test]
    fn successful_fpv_sortie_enqueues_drone_flight() {
        let mut book = MissionBook::default();
        book.drone_aos.insert(1, ao(1, DroneRole::FpvStrike));
        let mut mods = DroneCombatModifiers::default();
        // Offset from AO centroid (5,5) so origin≠target and launch is enqueued.
        let f = Formation::new(0, UnitKind::Infantry, IVec2::new(0, 0));
        let mut pkg = DronePackage::with_count(DroneRole::FpvStrike, 2);
        let e = Entity::from_bits(42);
        let mut rows = vec![(e, &f, &mut pkg)];
        let launches = pulse_drone_sorties(
            &mut book,
            &mut mods,
            &mut rows,
            &AirOpsTuning::default(),
            None,
            &ResearchCapabilityBook::default(),
            &FactionDroneDoctrine::default(),
            None,
            &|_| true,
        );
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].role, DroneRole::FpvStrike);
        assert_eq!(launches[0].launcher_id, Some(42));
    }

    /// DR-3: a mixed G1/G2 package spends the newest generation first, then falls back.
    #[test]
    fn dr3_sortie_spends_newest_generation_first() {
        let mut book = MissionBook::default();
        book.drone_aos.insert(1, ao(1, DroneRole::AttritCruise));
        let f = Formation::new(0, UnitKind::Infantry, IVec2::new(0, 0));
        let mut pkg = DronePackage::with_catalog("owa_prop_g1", DroneRole::AttritCruise, 1);
        pkg.counts[DroneRole::AttritCruise.index()] = 2;
        pkg.credit_catalog("owa_prop_g2", 1);
        let mut research = ResearchCapabilityBook::default();
        research.unlock(crate::research::ids::MANUF_CRUISE_LINE);
        let mut spent = Vec::new();
        for _ in 0..2 {
            let mut mods = DroneCombatModifiers::default();
            let mut rows = vec![(Entity::from_bits(5), &f, &mut pkg)];
            let launches = pulse_drone_sorties(
                &mut book,
                &mut mods,
                &mut rows,
                &AirOpsTuning::default(),
                None,
                &research,
                &FactionDroneDoctrine::default(),
                None,
                &|_| true,
            );
            assert_eq!(launches.len(), 1);
            spent.push(launches[0].catalog_id.clone());
        }
        assert_eq!(
            spent,
            vec![Some("owa_prop_g2".to_string()), Some("owa_prop_g1".to_string())]
        );
        assert_eq!(pkg.count(DroneRole::AttritCruise), 0);
        assert!(pkg.by_catalog.is_empty());
    }

    /// DR-3 + DR-4: stocked G1 flies as faction 1's mass variant; G2 has no variant and flies as G2.
    #[test]
    fn dr3_faction_flown_id_maps_base_to_variant() {
        let cat = crate::combat::AirVehicleCatalog::embedded();
        assert_eq!(
            cat.faction_flown_id(1, DroneRole::AttritCruise, "owa_prop_g1"),
            "owa_prop_mass_f1"
        );
        assert_eq!(
            cat.faction_flown_id(0, DroneRole::AttritCruise, "owa_prop_g1"),
            "owa_prop_g1"
        );
        assert_eq!(
            cat.faction_flown_id(1, DroneRole::AttritCruise, "owa_prop_g2"),
            "owa_prop_g2"
        );
    }

    #[test]
    fn apply_drone_sortie_launches_fills_ballistics() {
        use crate::audio::AudioOneShotQueue;
        use crate::combat::ballistics::{
            apply_flight_queues_system, BallisticFlightBook, FlightClass, FlightGuideQueue,
            FlightKillQueue, FlightLaunchQueue,
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<DroneSortieLaunchQueue>()
            .init_resource::<super::super::front_stock_pool::FrontStockPoolFrame>()
            .add_message::<crate::economy::logistics::orders::LogisticsOrderRequest>()
            .init_resource::<FlightLaunchQueue>()
            .init_resource::<FlightKillQueue>()
            .init_resource::<FlightGuideQueue>()
            .init_resource::<BallisticFlightBook>()
            .init_resource::<AudioOneShotQueue>()
            .add_systems(
                Update,
                (
                    apply_drone_sortie_launches_system,
                    apply_flight_queues_system,
                )
                    .chain(),
            );
        app.world_mut()
            .resource_mut::<DroneSortieLaunchQueue>()
            .pending
            .push(DroneSortieLaunch {
                faction_slot: 1,
                origin_xz: Vec2::new(2.0, 3.0),
                target_xz: Vec2::new(40.0, 50.0),
                role: DroneRole::FpvStrike,
                wind: None,
                launcher_id: Some(7),
                catalog_id: None,
            });
        app.update();
        assert!(app
            .world()
            .resource::<DroneSortieLaunchQueue>()
            .pending
            .is_empty());
        let book = app.world().resource::<BallisticFlightBook>();
        assert_eq!(book.flights.len(), 1);
        assert_eq!(book.flights[0].class, FlightClass::DroneOneway);
        assert!((book.flights[0].speed_m_per_step - 64.0).abs() < 1e-3);
        assert_eq!(book.flights[0].faction_slot, 1);
    }

    /// DR-4: two factions launching the same role fly different catalog variants.
    #[test]
    fn dr4_sortie_launch_uses_faction_preferred_variant() {
        use crate::combat::ballistics::{
            apply_flight_queues_system, BallisticFlightBook, FlightGuideQueue, FlightKillQueue,
            FlightLaunchQueue,
        };

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<DroneSortieLaunchQueue>()
            .init_resource::<super::super::front_stock_pool::FrontStockPoolFrame>()
            .add_message::<crate::economy::logistics::orders::LogisticsOrderRequest>()
            .init_resource::<FlightLaunchQueue>()
            .init_resource::<FlightKillQueue>()
            .init_resource::<FlightGuideQueue>()
            .init_resource::<BallisticFlightBook>()
            .add_systems(
                Update,
                (
                    apply_drone_sortie_launches_system,
                    apply_flight_queues_system,
                )
                    .chain(),
            );
        for slot in [0u8, 1u8] {
            app.world_mut()
                .resource_mut::<DroneSortieLaunchQueue>()
                .pending
                .push(DroneSortieLaunch {
                    faction_slot: slot,
                    origin_xz: Vec2::new(2.0, 3.0),
                    target_xz: Vec2::new(400.0, 500.0),
                    role: DroneRole::AttritCruise,
                    wind: None,
                    launcher_id: None,
                    catalog_id: None,
                });
        }
        app.update();
        let book = app.world().resource::<BallisticFlightBook>();
        assert_eq!(book.flights.len(), 2);
        let dmg = |slot: u8| {
            book.flights
                .iter()
                .find(|f| f.faction_slot == slot)
                .map(|f| f.peak_damage)
                .expect("flight for slot")
        };
        // Faction 1 flies `owa_prop_mass_f1` (heavier warhead) vs faction 0 `owa_prop_g1`.
        assert!(dmg(1) > dmg(0), "slot1 {} vs slot0 {}", dmg(1), dmg(0));
    }

    #[test]
    fn apply_missile_sortie_launches_fills_ballistics_and_audio() {
        use crate::audio::AudioOneShotQueue;
        use crate::combat::ballistics::{
            apply_flight_queues_system, BallisticFlightBook, FlightClass, FlightGuideQueue,
            FlightKillQueue, FlightLaunchQueue,
        };
        use crate::combat::missile_supply::{MissileSortieLaunch, MissileSortieLaunchQueue};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<MissileSortieLaunchQueue>()
            .init_resource::<FlightLaunchQueue>()
            .init_resource::<FlightKillQueue>()
            .init_resource::<FlightGuideQueue>()
            .init_resource::<BallisticFlightBook>()
            .init_resource::<AudioOneShotQueue>()
            .add_systems(
                Update,
                (
                    apply_missile_sortie_launches_system,
                    apply_flight_queues_system,
                )
                    .chain(),
            );
        app.world_mut()
            .resource_mut::<MissileSortieLaunchQueue>()
            .pending
            .push(MissileSortieLaunch {
                faction_slot: 0,
                origin_xz: Vec2::new(1.0, 2.0),
                target_xz: Vec2::new(10.0, 12.0),
                wind: None,
            });
        app.update();
        assert!(
            app.world()
                .resource::<MissileSortieLaunchQueue>()
                .pending
                .is_empty()
        );
        assert!(
            app.world()
                .resource::<FlightLaunchQueue>()
                .pending
                .is_empty()
        );
        let book = app.world().resource::<BallisticFlightBook>();
        assert_eq!(book.flights.len(), 1);
        assert_eq!(book.flights[0].class, FlightClass::CruiseSubsonic);
        assert!((book.flights[0].speed_m_per_step - 128.0).abs() < 1e-3);
        assert!(
            !app.world()
                .resource::<AudioOneShotQueue>()
                .pending
                .is_empty()
        );
    }

    #[test]
    fn dormant_faction_gate_skips_missile_pulse() {
        let book = MissionBook::default();
        let mut dump = MissileSortieDump::default();
        let f = Formation::new(0, UnitKind::Infantry, IVec2::ZERO);
        let mut pkg = MissilePackage::default();
        let e = Entity::from_bits(3);
        let mut rows = vec![(e, &f, &mut pkg)];
        let launches = pulse_missile_sorties(
            &book,
            &mut dump,
            &mut rows,
            &AirOpsTuning::default(),
            None,
            MissileClass::SamShort,
            &|_| false,
        );
        assert!(launches.is_empty());
    }
    #[test]
    fn tac11_scripted_group_package_emits_cooperative_aos() {
        let intents = script_group_package_intents(0, 10, IVec2::new(0, 0), IVec2::new(4, 4));
        assert_eq!(intents.len(), 2);
        match &intents[0] {
            MissionIntent::UpsertDroneAo(ao) => {
                assert_eq!(ao.mission, DroneMissionKind::Recon);
                assert_eq!(ao.role, DroneRole::ReconLoiter);
            }
            _ => panic!("expected recon ao"),
        }
        match &intents[1] {
            MissionIntent::UpsertDroneAo(ao) => {
                assert_eq!(ao.mission, DroneMissionKind::Strike);
                assert_eq!(ao.id, 11);
            }
            _ => panic!("expected strike ao"),
        }
        let mut q = MissionIntentQueue::default();
        for i in intents {
            q.enqueue(i).unwrap();
        }
        assert_eq!(q.len(), 2);
    }


    /// DR-3: one sortie then one refill through the real sink keeps role and catalog counts level.
    #[test]
    fn dr3_sortie_then_refill_balances_role_and_catalog_counts() {
        use crate::combat::capability_toe::{CapabilityToeRegistry, DroneRoleToe};
        use crate::combat::front_stock_pool::FrontStockPool;
        use crate::economy::logistics::orders::LogisticsOrderRequest;

        // No BOM lines: the real refill kernel runs without a front stock site.
        fn refill(
            toe: Res<CapabilityToeRegistry>,
            mut pool: Local<FrontStockPool>,
            mut packages: Query<(Entity, &Formation, &mut DronePackage)>,
            mut requests: MessageWriter<LogisticsOrderRequest>,
        ) {
            crate::combat::drone_supply::refill_drone_packages_sink(
                &toe,
                &mut pool,
                &mut packages,
                &mut requests,
            );
        }

        let role = DroneRole::AttritCruise;
        let mut book = MissionBook::default();
        book.drone_aos.insert(1, ao(1, role));
        let f = Formation::new(0, UnitKind::Infantry, IVec2::new(0, 0));
        let mut pkg = DronePackage::with_catalog("owa_prop_g1", role, 1);
        pkg.counts[role.index()] = 2;
        pkg.credit_catalog("owa_prop_g2", 1);
        let mut research = ResearchCapabilityBook::default();
        research.unlock(crate::research::ids::MANUF_CRUISE_LINE);
        let mut mods = DroneCombatModifiers::default();
        let mut rows = vec![(Entity::from_bits(5), &f, &mut pkg)];
        let launches = pulse_drone_sorties(
            &mut book,
            &mut mods,
            &mut rows,
            &AirOpsTuning::default(),
            None,
            &research,
            &FactionDroneDoctrine::default(),
            None,
            &|_| true,
        );
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].catalog_id.as_deref(), Some("owa_prop_g2"));
        drop(rows);
        assert_eq!(pkg.count(role), 1, "one airframe off the role");
        assert_eq!(pkg.by_catalog.values().sum::<u32>(), 1, "and one off the catalog");
        assert_eq!(pkg.count_catalog("owa_prop_g1"), 1);

        let mut toe = CapabilityToeRegistry::default();
        toe.drone.insert(role, DroneRoleToe { toe_count: 2, lines: Vec::new() });
        let mut app = App::new();
        app.add_message::<LogisticsOrderRequest>()
            .insert_resource(toe)
            .add_systems(Update, refill);
        let entity = app.world_mut().spawn((f, pkg)).id();
        app.update();

        let after = app.world().get::<DronePackage>(entity).expect("package");
        assert_eq!(after.count(role), 2);
        // Refill credits the role's bound id, not the generation that was spent.
        assert_eq!(after.count_catalog("owa_prop_g1"), 2);
        assert_eq!(after.count_catalog("owa_prop_g2"), 0);
        assert_eq!(after.by_catalog.values().sum::<u32>(), after.count(role));
    }

    /// DR-3: FPV and swarm share the `fpv` family but each role owns its bound airframe.
    #[test]
    fn dr3_swarm_sortie_spends_the_swarm_airframe() {
        use crate::combat::toe_refill::TopUpPackage;

        let mut pkg = DronePackage::default();
        pkg.bump(DroneRole::FpvStrike);
        pkg.bump(DroneRole::SwarmMember);
        let mut book = MissionBook::default();
        book.drone_aos.insert(1, ao(1, DroneRole::SwarmMember));
        let mut mods = DroneCombatModifiers::default();
        let f = Formation::new(0, UnitKind::Infantry, IVec2::new(0, 0));
        let mut rows = vec![(Entity::from_bits(6), &f, &mut pkg)];
        let launches = pulse_drone_sorties(
            &mut book,
            &mut mods,
            &mut rows,
            &AirOpsTuning::default(),
            None,
            &ResearchCapabilityBook::default(),
            &FactionDroneDoctrine::default(),
            None,
            &|_| true,
        );
        assert_eq!(launches.len(), 1);
        assert_eq!(launches[0].catalog_id.as_deref(), Some("swarm_quad_g1"));
        assert_eq!(pkg.count(DroneRole::SwarmMember), 0);
        assert_eq!(pkg.count_catalog("swarm_quad_g1"), 0);
        assert_eq!(pkg.count_catalog("fpv_radio_g1"), 1);
    }
}
