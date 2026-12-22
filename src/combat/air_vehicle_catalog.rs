//! DR-0 / AD-1 / DR-4 — unified air-vehicle catalog (`assets/configs/combat/air_vehicles_v1.ron`).
//!
//! One data catalog for everything that flies: threat classes (scenario `LaunchSalvo` ids),
//! drone package slots, missile magazine slots, interceptors and glide bodies
//! ([`plan_drone_families_v1.md`](../dev/plan_drone_families_v1.md) §2).
//!
//! **One kernel, typed adapters:** [`AirVehicleCatalog::flight_stats`] resolves any catalog id to
//! [`AirVehicleFlightStats`]; [`AirVehicleSlot`] adapters ([`DroneRole`], [`MissileClass`]) only
//! map a package slot to the catalog id bound to it in data (`drone_role:` / `magazine:`).
//! DR-4: `faction_variant_of` + `faction_slot` yield per-faction preferred ids via
//! [`AirVehicleCatalog::preferred_drone_id`].
//! Combat readers (drone sorties, missile sorties, scenario salvos, AI planner) never carry their
//! own speed / blast tables.
//!
//! Sole writer: startup ([`super::missile_catalog::MissileCatalogPlugin`]); read-only after.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

use bevy::prelude::*;
use serde::Deserialize;

use super::capability_toe::MissileClass;
use super::drone_missions::DroneRole;
use super::flight_kinematics::FlightClass;
use crate::systems::weather::AirOpsProfileId;

pub const AIR_VEHICLES_RON: &str = "assets/configs/combat/air_vehicles_v1.ron";

const EMBEDDED: &str = include_str!("../../assets/configs/combat/air_vehicles_v1.ron");

#[derive(Debug, Clone, Deserialize)]
struct AirVehiclesFile {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    catalog_id: String,
    #[serde(default)]
    vehicles: Vec<AirVehicleRow>,
}

#[derive(Debug, Clone, Deserialize)]
struct AirVehicleRow {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    family: String,
    #[serde(default = "default_generation")]
    generation: u8,
    #[serde(default)]
    role: String,
    #[serde(default)]
    profile: String,
    #[serde(default)]
    propulsion: String,
    #[serde(default = "default_cruise_mps")]
    cruise_mps: f32,
    #[serde(default)]
    legacy_speed_m_per_step: Option<f32>,
    #[serde(default)]
    range_m: f32,
    #[serde(default)]
    warhead: String,
    #[serde(default = "default_rcs")]
    rcs_m2: f32,
    #[serde(default = "default_ir")]
    ir: f32,
    #[serde(default)]
    flight_class: Option<String>,
    #[serde(default)]
    blast_radius_m: Option<f32>,
    #[serde(default)]
    peak_damage: Option<f32>,
    #[serde(default)]
    penetration_m: Option<f32>,
    #[serde(default)]
    decoy: bool,
    #[serde(default)]
    air_ops_profile: Option<AirOpsProfileId>,
    #[serde(default)]
    drone_role: Option<String>,
    #[serde(default)]
    magazine: Option<String>,
    /// DR-4: clone this base id then apply optional delta_* overlays.
    #[serde(default)]
    faction_variant_of: Option<String>,
    /// When set with a drone_role on the base (not on the variant), prefer this id for the slot.
    #[serde(default)]
    faction_slot: Option<u8>,
    #[serde(default)]
    delta_cruise_mps: Option<f32>,
    #[serde(default)]
    delta_range_m: Option<f32>,
    #[serde(default)]
    delta_rcs_m2: Option<f32>,
    #[serde(default)]
    delta_ir: Option<f32>,
    #[serde(default)]
    delta_peak_damage: Option<f32>,
}

fn default_generation() -> u8 {
    1
}
fn default_cruise_mps() -> f32 {
    250.0
}
fn default_rcs() -> f32 {
    0.3
}
fn default_ir() -> f32 {
    0.4
}

/// Own blast numbers carried by drone / magazine entries (threat entries use the warhead table).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirVehicleBlast {
    pub radius_m: f32,
    pub peak_damage: f32,
    pub penetration_m: f32,
}

/// One catalog entry (read-only after load).
#[derive(Clone, Debug)]
pub struct AirVehicleDef {
    pub id: String,
    pub label: String,
    pub family: String,
    pub generation: u8,
    /// Doctrine / UI role (`strike`, `fpv`, `loiter`, `recon`, `interceptor`, `decoy`, `glide`).
    pub role: String,
    pub profile: String,
    pub propulsion: String,
    pub class: FlightClass,
    pub cruise_mps: f32,
    pub range_m: f32,
    pub warhead: String,
    pub rcs_m2: f32,
    pub ir: f32,
    pub legacy_speed_m_per_step: Option<f32>,
    pub blast: Option<AirVehicleBlast>,
    pub decoy: bool,
    pub air_ops_profile: Option<AirOpsProfileId>,
    pub drone_role: Option<DroneRole>,
    pub magazine: Option<MissileClass>,
    /// Base id when this entry is a DR-4 faction variant.
    pub faction_variant_of: Option<String>,
    pub faction_slot: Option<u8>,
}

impl AirVehicleDef {
    /// Metres per 1 s sim step for launches of this entry.
    #[must_use]
    pub fn speed_m_per_step(&self) -> f32 {
        self.legacy_speed_m_per_step
            .unwrap_or(self.cruise_mps)
            .max(1.0)
    }
}

/// Resolved launch numbers for a catalog id (the shared kernel output).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirVehicleFlightStats {
    pub class: FlightClass,
    pub speed_m_per_step: f32,
    /// `None` ⇒ caller stamps blast from the warhead table.
    pub blast: Option<AirVehicleBlast>,
    pub is_decoy: bool,
}

/// Unified air-vehicle catalog resource.
#[derive(Resource, Clone, Debug)]
pub struct AirVehicleCatalog {
    pub by_id: BTreeMap<String, AirVehicleDef>,
    drone_slots: BTreeMap<DroneRole, String>,
    magazine_slots: BTreeMap<MissileClass, String>,
    /// DR-4: `(faction_slot, role) → catalog id` preferred over the global drone_role bind.
    faction_drone_prefs: BTreeMap<(u8, DroneRole), String>,
    pub schema_version: u32,
    pub catalog_id: String,
}

impl Default for AirVehicleCatalog {
    fn default() -> Self {
        Self::embedded().clone()
    }
}

impl AirVehicleCatalog {
    /// Embedded copy of the shipped RON (fallback when disk read / parse fails, and for tests).
    #[must_use]
    pub fn embedded() -> &'static AirVehicleCatalog {
        static CAT: OnceLock<AirVehicleCatalog> = OnceLock::new();
        CAT.get_or_init(|| parse_air_vehicles_ron(EMBEDDED).expect("embedded air_vehicles_v1.ron"))
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&AirVehicleDef> {
        self.by_id.get(id)
    }

    /// Kernel: catalog id → launch numbers. Unknown ids fall back to the class-shaped entry.
    #[must_use]
    pub fn flight_stats(&self, id: &str) -> AirVehicleFlightStats {
        let def = self
            .get(id)
            .or_else(|| self.get(FlightClass::from_catalog_id(id).catalog_id()))
            .or_else(|| Self::embedded().get(FlightClass::from_catalog_id(id).catalog_id()));
        match def {
            Some(d) => AirVehicleFlightStats {
                class: d.class,
                speed_m_per_step: d.speed_m_per_step(),
                blast: d.blast,
                is_decoy: d.decoy,
            },
            None => AirVehicleFlightStats {
                class: FlightClass::from_catalog_id(id),
                speed_m_per_step: 1.0,
                blast: None,
                is_decoy: false,
            },
        }
    }

    #[must_use]
    pub fn class_of(&self, id: &str) -> FlightClass {
        self.flight_stats(id).class
    }

    #[must_use]
    pub fn speed_m_per_step(&self, id: &str) -> f32 {
        self.flight_stats(id).speed_m_per_step
    }

    /// Catalog id bound to a package slot (adapter → kernel).
    #[must_use]
    pub fn slot_id<S: AirVehicleSlot>(&self, slot: S) -> Option<&str> {
        slot.bound_id(self)
    }

    /// Launch numbers for a package slot.
    #[must_use]
    pub fn slot_stats<S: AirVehicleSlot>(&self, slot: S) -> AirVehicleFlightStats {
        let id = self
            .slot_id(slot)
            .or_else(|| slot.bound_id(Self::embedded()))
            .unwrap_or_default();
        self.flight_stats(id)
    }

    #[must_use]
    pub fn slot_def<S: AirVehicleSlot>(&self, slot: S) -> Option<&AirVehicleDef> {
        self.slot_id(slot).and_then(|id| self.get(id))
    }

    /// Drone roles in catalog order (one per bound entry).
    pub fn drone_roles(&self) -> impl Iterator<Item = DroneRole> + '_ {
        self.drone_slots.keys().copied()
    }

    /// Magazine classes in catalog order (one per bound entry).
    pub fn magazine_classes(&self) -> impl Iterator<Item = MissileClass> + '_ {
        self.magazine_slots.keys().copied()
    }

    /// DR-3: newest-generation catalog id in `stock` that flies `role` (same family as the
    /// role's bound entry, base ids only), never an airframe bound to another role. Ties break by id so the pick is deterministic.
    #[must_use]
    pub fn newest_stocked_for_role<'a>(
        &self,
        role: DroneRole,
        stock: &'a std::collections::BTreeMap<String, u32>,
    ) -> Option<&'a str> {
        let family = self.slot_def(role)?.family.as_str();
        stock
            .iter()
            .filter(|(_, &n)| n > 0)
            .filter_map(|(id, _)| self.get(id).map(|d| (id.as_str(), d)))
            .filter(|(_, d)| d.family == family && d.faction_variant_of.is_none())
            .filter(|(_, d)| d.drone_role.is_none_or(|bound| bound == role))
            .max_by(|(ia, a), (ib, b)| a.generation.cmp(&b.generation).then_with(|| ib.cmp(ia)))
            .map(|(id, _)| id)
    }

    /// DR-3 + DR-4: the id a faction actually flies for a stocked base id — the faction's
    /// variant of that base when it has one, else the base id itself.
    #[must_use]
    pub fn faction_flown_id<'a>(&'a self, faction_slot: u8, role: DroneRole, base_id: &'a str) -> &'a str {
        match self.preferred_drone_id(faction_slot, role) {
            Some(p) if self.get(p).and_then(|d| d.faction_variant_of.as_deref()) == Some(base_id) => p,
            _ => base_id,
        }
    }

    /// DR-4: faction-preferred drone catalog id, else the global `drone_role` bind.
    #[must_use]
    pub fn preferred_drone_id(&self, faction_slot: u8, role: DroneRole) -> Option<&str> {
        self.faction_drone_prefs
            .get(&(faction_slot, role))
            .map(|s| s.as_str())
            .or_else(|| self.slot_id(role))
    }
}

/// Typed adapter: a package slot kind bound to one catalog id in data.
pub trait AirVehicleSlot: Copy {
    fn bound_id(self, catalog: &AirVehicleCatalog) -> Option<&str>;
}

impl AirVehicleSlot for DroneRole {
    fn bound_id(self, catalog: &AirVehicleCatalog) -> Option<&str> {
        catalog.drone_slots.get(&self).map(String::as_str)
    }
}

impl AirVehicleSlot for MissileClass {
    fn bound_id(self, catalog: &AirVehicleCatalog) -> Option<&str> {
        catalog.magazine_slots.get(&self).map(String::as_str)
    }
}

impl FlightClass {
    /// Map a catalog / scenario id to a kinematic profile (heuristic for ids without `flight_class`).
    #[must_use]
    pub fn from_catalog_id(id: &str) -> Self {
        match id {
            "cruise_subsonic" => Self::CruiseSubsonic,
            "cruise_supersonic" => Self::CruiseSupersonic,
            "srbm_ballistic" => Self::SrbmBallistic,
            "quasi_ballistic" => Self::QuasiBallistic,
            "hypersonic_glide" => Self::HypersonicGlide,
            "rocket_artillery" => Self::RocketArtillery,
            "shell" => Self::Shell,
            "drone_oneway" => Self::DroneOneway,
            other if other.contains("supersonic") => Self::CruiseSupersonic,
            other if other.contains("srbm") => Self::SrbmBallistic,
            other if other.contains("quasi") => Self::QuasiBallistic,
            other if other.contains("hypersonic") || other.contains("glide") => {
                Self::HypersonicGlide
            }
            other if other.contains("drone") => Self::DroneOneway,
            other if other.contains("rocket") => Self::RocketArtillery,
            _ => Self::CruiseSubsonic,
        }
    }

    #[must_use]
    pub fn catalog_id(self) -> &'static str {
        match self {
            Self::CruiseSubsonic => "cruise_subsonic",
            Self::CruiseSupersonic => "cruise_supersonic",
            Self::SrbmBallistic => "srbm_ballistic",
            Self::QuasiBallistic => "quasi_ballistic",
            Self::HypersonicGlide => "hypersonic_glide",
            Self::RocketArtillery => "rocket_artillery",
            Self::Shell => "shell",
            Self::DroneOneway => "drone_oneway",
        }
    }

    /// Class-shaped speed from the shipped catalog (used when no catalog resource is present).
    #[must_use]
    pub fn default_speed_m_per_step(self) -> f32 {
        AirVehicleCatalog::embedded().speed_m_per_step(self.catalog_id())
    }
}

fn class_from_row(id: &str, profile: &str, explicit: Option<&str>) -> FlightClass {
    if let Some(name) = explicit {
        return FlightClass::from_catalog_id(name);
    }
    let from_id = FlightClass::from_catalog_id(id);
    if from_id != FlightClass::CruiseSubsonic || id == "cruise_subsonic" {
        return from_id;
    }
    match profile {
        "glide" => FlightClass::HypersonicGlide,
        "ballistic" => FlightClass::SrbmBallistic,
        _ => FlightClass::CruiseSubsonic,
    }
}

fn row_to_def(r: &AirVehicleRow) -> Result<AirVehicleDef, String> {
    let drone_role = match r.drone_role.as_deref() {
        Some(s) => Some(DroneRole::parse(s).ok_or_else(|| format!("{}: drone_role {s}", r.id))?),
        None => None,
    };
    let magazine = match r.magazine.as_deref() {
        Some(s) => Some(MissileClass::parse(s).ok_or_else(|| format!("{}: magazine {s}", r.id))?),
        None => None,
    };
    let blast = r.blast_radius_m.map(|radius_m| AirVehicleBlast {
        radius_m,
        peak_damage: r.peak_damage.unwrap_or(0.0).max(0.0),
        penetration_m: r.penetration_m.unwrap_or(0.0).max(0.0),
    });
    Ok(AirVehicleDef {
        class: class_from_row(&r.id, &r.profile, r.flight_class.as_deref()),
        label: r.label.clone(),
        family: r.family.clone(),
        generation: r.generation,
        role: r.role.clone(),
        profile: r.profile.clone(),
        propulsion: r.propulsion.clone(),
        cruise_mps: r.cruise_mps.max(1.0),
        range_m: r.range_m.max(0.0),
        warhead: if r.warhead.is_empty() {
            "medium".into()
        } else {
            r.warhead.clone()
        },
        rcs_m2: r.rcs_m2.max(0.01),
        ir: r.ir.max(0.0),
        legacy_speed_m_per_step: r.legacy_speed_m_per_step,
        blast,
        decoy: r.decoy,
        air_ops_profile: r.air_ops_profile,
        drone_role,
        magazine,
        faction_variant_of: r.faction_variant_of.clone(),
        faction_slot: r.faction_slot,
        id: r.id.clone(),
    })
}

fn apply_variant_deltas(base: &AirVehicleDef, r: &AirVehicleRow) -> AirVehicleDef {
    let mut def = base.clone();
    def.id = r.id.clone();
    if !r.label.is_empty() {
        def.label = r.label.clone();
    }
    def.faction_variant_of = r.faction_variant_of.clone();
    def.faction_slot = r.faction_slot;
    // Variants do not re-bind global drone_role / magazine slots.
    def.drone_role = None;
    def.magazine = None;
    if let Some(v) = r.delta_cruise_mps {
        def.cruise_mps = v.max(1.0);
        def.legacy_speed_m_per_step = Some(v.max(1.0));
    }
    if let Some(v) = r.delta_range_m {
        def.range_m = v.max(0.0);
    }
    if let Some(v) = r.delta_rcs_m2 {
        def.rcs_m2 = v.max(0.01);
    }
    if let Some(v) = r.delta_ir {
        def.ir = v.max(0.0);
    }
    if let Some(v) = r.delta_peak_damage {
        if let Some(b) = def.blast.as_mut() {
            b.peak_damage = v.max(0.0);
        } else {
            def.blast = Some(AirVehicleBlast {
                radius_m: r.blast_radius_m.unwrap_or(24.0),
                peak_damage: v.max(0.0),
                penetration_m: r.penetration_m.unwrap_or(1.5),
            });
        }
    }
    def
}

fn build_catalog(file: AirVehiclesFile) -> Result<AirVehicleCatalog, String> {
    let mut by_id = BTreeMap::new();
    let mut drone_slots = BTreeMap::new();
    let mut magazine_slots = BTreeMap::new();
    let mut faction_drone_prefs = BTreeMap::new();

    let (bases, variants): (Vec<_>, Vec<_>) = file
        .vehicles
        .into_iter()
        .partition(|r| r.faction_variant_of.is_none());

    for r in bases {
        let def = row_to_def(&r)?;
        if let Some(role) = def.drone_role {
            if let Some(prev) = drone_slots.insert(role, r.id.clone()) {
                return Err(format!("drone_role {role:?} bound twice ({prev}, {})", r.id));
            }
        }
        if let Some(class) = def.magazine {
            if let Some(prev) = magazine_slots.insert(class, r.id.clone()) {
                return Err(format!("magazine {class:?} bound twice ({prev}, {})", r.id));
            }
        }
        if by_id.insert(r.id.clone(), def).is_some() {
            return Err(format!("duplicate id {}", r.id));
        }
    }

    for r in variants {
        let base_id = r
            .faction_variant_of
            .as_deref()
            .ok_or_else(|| format!("{}: missing faction_variant_of", r.id))?;
        let base = by_id
            .get(base_id)
            .ok_or_else(|| format!("{}: unknown base {base_id}", r.id))?
            .clone();
        let Some(role) = base.drone_role else {
            return Err(format!(
                "{}: base {base_id} has no drone_role for faction pref",
                r.id
            ));
        };
        let Some(slot) = r.faction_slot else {
            return Err(format!("{}: faction variant needs faction_slot", r.id));
        };
        let def = apply_variant_deltas(&base, &r);
        if let Some(prev) = faction_drone_prefs.insert((slot, role), r.id.clone()) {
            return Err(format!(
                "faction {slot} role {role:?} pref twice ({prev}, {})",
                r.id
            ));
        }
        if by_id.insert(r.id.clone(), def).is_some() {
            return Err(format!("duplicate id {}", r.id));
        }
    }

    if by_id.is_empty() {
        return Err("no vehicles".into());
    }
    Ok(AirVehicleCatalog {
        by_id,
        drone_slots,
        magazine_slots,
        faction_drone_prefs,
        schema_version: file.schema_version,
        catalog_id: file.catalog_id,
    })
}

pub fn parse_air_vehicles_ron(text: &str) -> Result<AirVehicleCatalog, String> {
    let file: AirVehiclesFile = ron::from_str(text).map_err(|e| e.to_string())?;
    build_catalog(file)
}

pub fn parse_air_vehicles_json(text: &str) -> Result<AirVehicleCatalog, String> {
    let file: AirVehiclesFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
    build_catalog(file)
}

/// Load from disk, dispatching on extension (`.ron` preferred, `.json` for interchange).
pub fn load_air_vehicle_catalog_from_path(path: &Path) -> Result<AirVehicleCatalog, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    match path.extension().and_then(|e| e.to_str()) {
        Some("json") => parse_air_vehicles_json(&text),
        _ => parse_air_vehicles_ron(&text),
    }
}

/// Shipped catalog; falls back to the embedded copy (with a warning) on read / parse failure.
#[must_use]
pub fn load_air_vehicle_catalog() -> AirVehicleCatalog {
    match load_air_vehicle_catalog_from_path(Path::new(AIR_VEHICLES_RON)) {
        Ok(c) => c,
        Err(e) => {
            warn!("air_vehicles catalog: {e}; using embedded");
            AirVehicleCatalog::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::ballistics::InterceptorKind;

    #[test]
    fn disk_catalog_loads_and_matches_embedded() {
        let disk = load_air_vehicle_catalog_from_path(Path::new(AIR_VEHICLES_RON)).unwrap();
        assert_eq!(disk.catalog_id, "air_vehicles_v1");
        assert_eq!(disk.by_id.len(), AirVehicleCatalog::embedded().by_id.len());
    }

    #[test]
    fn json_dispatch_parses_same_schema() {
        let cat = parse_air_vehicles_json(
            r#"{"schema_version":2,"catalog_id":"j","vehicles":[
                {"id":"owa_test","flight_class":"drone_oneway","cruise_mps":50.0,
                 "drone_role":"AttritCruise","blast_radius_m":20.0,"peak_damage":60.0}]}"#,
        )
        .unwrap();
        let s = cat.slot_stats(DroneRole::AttritCruise);
        assert_eq!(s.class, FlightClass::DroneOneway);
        assert!((s.speed_m_per_step - 50.0).abs() < 1e-3);
        assert_eq!(s.blast.unwrap().radius_m, 20.0);
    }

    /// Every id the game uses exists: all package slots, all scenario / planner threat classes.
    #[test]
    fn every_used_id_exists() {
        let cat = load_air_vehicle_catalog();
        for role in DroneRole::ALL {
            let def = cat.slot_def(role).unwrap_or_else(|| panic!("no entry for {role:?}"));
            assert_eq!(def.class, FlightClass::DroneOneway, "{}", def.id);
            assert!(def.blast.is_some(), "{} needs blast numbers", def.id);
            assert_eq!(def.air_ops_profile, Some(role.air_ops_profile()), "{}", def.id);
        }
        assert_eq!(cat.drone_roles().count(), DroneRole::ALL.len());
        for class in MissileClass::ALL {
            assert!(cat.slot_def(class).is_some(), "no entry for {class:?}");
        }
        assert_eq!(cat.magazine_classes().count(), MissileClass::ALL.len());
        for class in [
            FlightClass::CruiseSubsonic,
            FlightClass::CruiseSupersonic,
            FlightClass::SrbmBallistic,
            FlightClass::QuasiBallistic,
            FlightClass::HypersonicGlide,
            FlightClass::DroneOneway,
            FlightClass::RocketArtillery,
        ] {
            let def = cat.get(class.catalog_id()).expect(class.catalog_id());
            assert_eq!(def.class, class);
        }
        // AI planner threat ids (all waves).
        for wave in 0..4u8 {
            for line in super::super::air_defense::plan_ai_salvo_wave(7, wave, 3) {
                assert!(cat.get(line.class_id).is_some(), "planner id {} missing", line.class_id);
            }
        }
        // Scenario `LaunchSalvo { class: "…" }` ids in every shipped scenario.
        let mut stack = vec![std::path::PathBuf::from("assets/scenarios")];
        let mut scanned = 0;
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("ron") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                if !text.contains("LaunchSalvo") {
                    continue;
                }
                scanned += 1;
                for chunk in text.split("class:").skip(1) {
                    let Some(id) = chunk.trim_start().strip_prefix('"').and_then(|c| c.split('"').next())
                    else {
                        continue;
                    };
                    assert!(cat.get(id).is_some(), "{}: class {id} missing", path.display());
                }
            }
        }
        assert!(scanned >= 1, "no LaunchSalvo scenarios scanned");
    }

    /// Behaviour lock: the catalog reproduces the pre-DR-0 hard-coded numbers.
    #[test]
    fn catalog_keeps_legacy_numbers() {
        let cat = load_air_vehicle_catalog();
        let legacy: [(DroneRole, (f32, f32, f32, f32)); 6] = [
            (DroneRole::ReconLoiter, (48.0, 0.5, 0.0, 0.0)),
            (DroneRole::FpvStrike, (64.0, 8.0, 25.0, 0.5)),
            (DroneRole::SwarmMember, (64.0, 8.0, 25.0, 0.5)),
            (DroneRole::MedAttack, (72.0, 16.0, 45.0, 1.0)),
            (DroneRole::AttritCruise, (80.0, 24.0, 70.0, 1.5)),
            (DroneRole::Interceptor, (96.0, 4.0, 10.0, 0.2)),
        ];
        for (role, (speed, radius, damage, pen)) in legacy {
            let s = cat.slot_stats(role);
            let b = s.blast.unwrap();
            assert_eq!(
                (s.speed_m_per_step, b.radius_m, b.peak_damage, b.penetration_m),
                (speed, radius, damage, pen),
                "{role:?}"
            );
            assert!(!s.is_decoy);
        }
        let sortie = cat.slot_stats(MissileClass::GenericCruise);
        assert_eq!(sortie.class, FlightClass::CruiseSubsonic);
        assert_eq!(sortie.speed_m_per_step, 128.0);
        assert!(sortie.blast.is_none(), "air-op sortie blast stays on the warhead table");
        for kind in [
            InterceptorKind::SamShort,
            InterceptorKind::SamMedium,
            InterceptorKind::AbmTerminal,
        ] {
            assert_eq!(
                cat.slot_stats(kind.missile_class()).speed_m_per_step,
                kind.speed_m_per_step(),
                "{kind:?}"
            );
        }
        assert_eq!(cat.speed_m_per_step("cruise_subsonic"), 180.0);
        assert_eq!(cat.speed_m_per_step("drone_oneway"), 55.0);
        assert!(cat.speed_m_per_step("hypersonic_glide") > 1000.0);
        assert_eq!(cat.class_of("srbm_ballistic"), FlightClass::SrbmBallistic);
        // Unknown ids keep the AD-1 heuristic.
        assert_eq!(cat.class_of("my_quasi_x"), FlightClass::QuasiBallistic);
    }

    #[test]
    fn duplicate_slot_binding_is_rejected() {
        let err = parse_air_vehicles_ron(
            r#"(vehicles: [
                (id: "a", drone_role: Some("FpvStrike")),
                (id: "b", drone_role: Some("FpvStrike")),
            ])"#,
        )
        .unwrap_err();
        assert!(err.contains("bound twice"), "{err}");
    }

    #[test]
    fn dr4_faction_variant_prefers_mass_owa_for_slot_1() {
        let cat = AirVehicleCatalog::embedded();
        assert_eq!(
            cat.preferred_drone_id(0, DroneRole::AttritCruise),
            Some("owa_prop_g1")
        );
        assert_eq!(
            cat.preferred_drone_id(1, DroneRole::AttritCruise),
            Some("owa_prop_mass_f1")
        );
        let mass = cat.get("owa_prop_mass_f1").expect("mass variant");
        assert_eq!(mass.faction_variant_of.as_deref(), Some("owa_prop_g1"));
        assert_eq!(mass.faction_slot, Some(1));
        assert!((mass.cruise_mps - 70.0).abs() < 1e-3);
        assert!(mass.blast.expect("blast").peak_damage >= 90.0);
        // Two factions resolve different ids in one catalog.
        assert_ne!(
            cat.preferred_drone_id(0, DroneRole::AttritCruise),
            cat.preferred_drone_id(1, DroneRole::AttritCruise)
        );
    }

    #[test]
    fn dr4_every_shipped_variant_and_preference_resolves() {
        let disk = load_air_vehicle_catalog_from_path(Path::new(AIR_VEHICLES_RON)).unwrap();
        for cat in [&disk, AirVehicleCatalog::embedded()] {
            let mut variants = 0;
            for def in cat.by_id.values() {
                let Some(base_id) = def.faction_variant_of.as_deref() else {
                    continue;
                };
                variants += 1;
                let base = cat.get(base_id).unwrap_or_else(|| panic!("{}: base {base_id}", def.id));
                let role = base.drone_role.unwrap_or_else(|| panic!("{base_id}: no drone_role"));
                let slot = def.faction_slot.unwrap_or_else(|| panic!("{}: no faction_slot", def.id));
                assert_eq!(cat.preferred_drone_id(slot, role), Some(def.id.as_str()));
                assert_eq!(cat.faction_flown_id(slot, role, base_id), def.id);
            }
            assert!(variants >= 1, "no faction variant rows");
            assert_eq!(cat.faction_drone_prefs.len(), variants);
            for id in cat
                .faction_drone_prefs
                .values()
                .chain(cat.drone_slots.values())
                .chain(cat.magazine_slots.values())
            {
                assert!(cat.get(id).is_some(), "unresolved catalog id {id}");
            }
            for slot in 0..=u8::MAX {
                for role in DroneRole::ALL {
                    let id = cat.preferred_drone_id(slot, role).expect("preferred id");
                    assert!(cat.get(id).is_some(), "faction {slot} {role:?}: {id}");
                }
            }
        }
    }

    #[test]
    fn dr4_unknown_faction_or_id_takes_the_documented_fallback() {
        let cat = AirVehicleCatalog::embedded();
        for role in DroneRole::ALL {
            assert_eq!(cat.preferred_drone_id(200, role), cat.slot_id(role), "{role:?}");
        }
        assert_eq!(
            cat.faction_flown_id(200, DroneRole::AttritCruise, "owa_prop_g1"),
            "owa_prop_g1"
        );
        assert_eq!(
            cat.faction_flown_id(1, DroneRole::AttritCruise, "no_such_airframe"),
            "no_such_airframe"
        );
        assert!(cat.get("no_such_airframe").is_none());
        // Unknown ids fall back to the class-shaped entry.
        assert_eq!(cat.flight_stats("no_such_airframe"), cat.flight_stats("cruise_subsonic"));
        assert_eq!(cat.flight_stats("lost_drone_x"), cat.flight_stats("drone_oneway"));
    }
}
