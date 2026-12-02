//! General research / capability ledger (PLAN-SCENARIO-VS-SYSTEMS + PLAN-DRONE-FAMILIES DR-2
//! + PLAN-RESEARCH-KNOWLEDGE-FLOW-v1 + PLAN-ENGINEERING-QUALITY-FLOWS-v1).
//!
//! One catalog, **per-faction** unlock / progress / mastery state. Knowledge is fluid:
//! institutes, funding, and staff raise retention; shocks and under-capacity erode it.
//! Design-point flows / doctrine / batches live in [`engineering`].
//! Sole writer: this module's command apply + progress/retention tick. Scenario cheats and
//! AI enqueue through [`ResearchCommandQueue`].

pub mod engineering;

pub use engineering::{
    DesignPointBook, DesignRecipe, EngineeringAspect, EngineeringCmd, EngineeringCommandQueue,
    EngineeringFrame, EngineeringQualityPlugin, EngineeringStream, EngineeringUiFilter,
    EngineeringWindowRequest, ProductionBatchRecord, ProductionDoctrine,
};

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use bevy::prelude::*;
use serde::Deserialize;

use crate::systems::sim_control::{ensure_sim_step_clock, SimControlSystemSet, SimStepClock};

pub const CAPABILITIES_RON: &str = "assets/configs/research/capabilities_v1.ron";

/// Research points accrued per sim step toward the active project (deterministic).
pub const RESEARCH_POINTS_PER_STEP: f32 = 1.0;

/// Mastery at or above this counts as held / unlocked.
pub const RETAIN_UNLOCK: f32 = 0.85;
/// Mastery below this strips the unlock (knowledge lost; re-research allowed).
pub const RETAIN_LOST: f32 = 0.45;
/// Per-step mastery decay when capacity rate is near zero (no labs / funding / staff).
pub const MASTERY_DECAY_STARVED: f32 = 0.004;
/// Mild per-step decay even with capacity (institutional attrition).
pub const MASTERY_DECAY_BASE: f32 = 0.0004;

/// Well-known capability ids (must match RON).
pub mod ids {
    pub const COMMS_FIBER_OPS: &str = "comms.fiber_ops";
    pub const COMMS_LINK_HARDENING: &str = "comms.link_hardening";
    pub const SAT_DOWNLINK_BASIC: &str = "sat.downlink_basic";
    pub const UAS_AUTONOMY_L2: &str = "uas.autonomy_l2";
    pub const UAS_AUTONOMY_L3: &str = "uas.autonomy_l3";
    pub const SENSOR_SEEKER_IR: &str = "sensor.seeker_ir";
    pub const MANUF_UAS_ASSEMBLY: &str = "manuf.uas_assembly";
    pub const MANUF_CRUISE_LINE: &str = "manuf.cruise_line";
    /// Jet one-way-attack propulsion / airframe (DR-2 accept id).
    pub const OWA_JET: &str = "uas.owa_jet";
    pub const WX_RESIST_LINK: &str = "wx.resist_link";
    pub const WX_RESIST_SENSOR: &str = "wx.resist_sensor";
    pub const NUCLEAR_GEN_II_PLUS: &str = "nuclear_gen_ii_plus_v1";
}

#[derive(Debug, Clone, Deserialize)]
struct CapabilitiesFile {
    #[serde(default)]
    #[allow(dead_code)] // file-format tag, parsed for validation only
    schema_version: u32,
    #[serde(default)]
    capabilities: Vec<CapabilityDefRon>,
}

#[derive(Debug, Clone, Deserialize)]
struct CapabilityDefRon {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    prerequisites: Vec<String>,
    #[serde(default = "default_research_cost")]
    cost: f32,
    #[serde(default = "default_research_time_steps")]
    time_steps: u32,
}

fn default_research_cost() -> f32 {
    40.0
}

fn default_research_time_steps() -> u32 {
    40
}

#[derive(Clone, Debug)]
pub struct CapabilityDef {
    pub id: String,
    pub label: String,
    pub domain: String,
    pub prerequisites: Vec<String>,
    /// Research points required to unlock when driven (not scenario cheat).
    pub cost: f32,
    /// Nominal sim steps at [`RESEARCH_POINTS_PER_STEP`] (docs / pacing; cost is authoritative).
    pub time_steps: u32,
}

/// Per-faction unlock + active project + mastery retention. Written only by research systems.
#[derive(Clone, Debug, Default)]
pub struct FactionResearchState {
    pub unlocked: HashSet<String>,
    /// How well the faction still holds each capability (0..1). Unlock requires ≥ [`RETAIN_UNLOCK`].
    pub mastery: HashMap<String, f32>,
    /// Accumulated points toward [`Self::active`] (0 when idle).
    pub progress_points: f32,
    /// Capability id currently being researched.
    pub active: Option<String>,
    pub multipliers: HashMap<String, f32>,
}

/// Labs / funding / staff that determine research rate and knowledge retention.
#[derive(Clone, Debug)]
pub struct ResearchCapacity {
    /// Operational research institutes (labs / universities).
    pub labs: u32,
    /// Funding fraction 0..1 (budget for research).
    pub funding_01: f32,
    /// Staffed fraction 0..1 (scientists / technicians available).
    pub staff_01: f32,
}

impl Default for ResearchCapacity {
    fn default() -> Self {
        Self {
            labs: 1,
            funding_01: 1.0,
            staff_01: 1.0,
        }
    }
}

impl ResearchCapacity {
    /// Combined rate multiplier for progress accrual (and inverse of starvation decay).
    #[must_use]
    pub fn rate(&self) -> f32 {
        let labs = self.labs as f32;
        (labs * self.funding_01.clamp(0.0, 1.0) * self.staff_01.clamp(0.0, 1.0)).clamp(0.0, 4.0)
    }
}

/// Per-faction research capacity snapshot. Written by research systems (commands) only.
#[derive(Resource, Clone, Debug, Default)]
pub struct ResearchCapacityBook {
    pub by_faction: BTreeMap<u8, ResearchCapacity>,
}

impl ResearchCapacityBook {
    #[must_use]
    pub fn capacity(&self, slot: u8) -> ResearchCapacity {
        self.by_faction
            .get(&slot)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_capacity(&mut self, slot: u8, cap: ResearchCapacity) {
        self.by_faction.insert(slot, cap);
    }
}

/// Instant unlock (scenario / tests). Bypasses cost; still records mastery 1.0.
#[derive(Clone, Debug)]
pub struct ResearchUnlockCmd {
    pub faction_slot: u8,
    pub capability_id: String,
}

/// Set (or replace) the faction's active research project. Driver accrues until unlock.
#[derive(Clone, Debug)]
pub struct ResearchFocusCmd {
    pub faction_slot: u8,
    pub capability_id: String,
}

/// Knowledge / capacity shock (destroyed institute, funding cut, staff deaths).
#[derive(Clone, Debug)]
pub enum ResearchShockCmd {
    /// Destroy one institute: labs −1 and mastery hit on all held knowledge.
    InstituteLost { faction_slot: u8 },
    /// Set funding fraction (0..1).
    FundingCut { faction_slot: u8, funding_01: f32 },
    /// Multiply staff fraction (attrition / deaths).
    StaffDeaths { faction_slot: u8, staff_mul: f32 },
    /// Direct mastery hit on one capability (targeted loss).
    MasteryHit {
        faction_slot: u8,
        capability_id: String,
        mastery_mul: f32,
    },
}

/// Cross-domain writes into the research ledger (AI + scenario). Drained by research systems.
#[derive(Resource, Clone, Debug, Default)]
pub struct ResearchCommandQueue {
    pub unlocks: Vec<ResearchUnlockCmd>,
    pub focus: Vec<ResearchFocusCmd>,
    pub shocks: Vec<ResearchShockCmd>,
}

impl ResearchCommandQueue {
    pub fn unlock(&mut self, faction_slot: u8, capability_id: impl Into<String>) {
        self.unlocks.push(ResearchUnlockCmd {
            faction_slot,
            capability_id: capability_id.into(),
        });
    }

    pub fn focus(&mut self, faction_slot: u8, capability_id: impl Into<String>) {
        self.focus.push(ResearchFocusCmd {
            faction_slot,
            capability_id: capability_id.into(),
        });
    }

    pub fn shock(&mut self, cmd: ResearchShockCmd) {
        self.shocks.push(cmd);
    }

    pub fn institute_lost(&mut self, faction_slot: u8) {
        self.shock(ResearchShockCmd::InstituteLost { faction_slot });
    }

    pub fn funding_cut(&mut self, faction_slot: u8, funding_01: f32) {
        self.shock(ResearchShockCmd::FundingCut {
            faction_slot,
            funding_01,
        });
    }

    pub fn staff_deaths(&mut self, faction_slot: u8, staff_mul: f32) {
        self.shock(ResearchShockCmd::StaffDeaths {
            faction_slot,
            staff_mul,
        });
    }
}

/// Sole writer: [`apply_research_commands_system`] + [`tick_research_progress_system`].
///
/// Facade methods [`unlocked`](Self::unlocked) / [`unlock`](Self::unlock) target faction slot 0
/// so legacy consumers (drones, manuf yield) keep compiling without a faction context.
#[derive(Resource, Clone, Debug, Default)]
pub struct ResearchCapabilityBook {
    pub by_faction: BTreeMap<u8, FactionResearchState>,
    /// Progress 0..1 mirror for slot 0 (compat with older readers of `progress`).
    pub progress: HashMap<String, f32>,
    /// Slot-0 multipliers mirror (compat).
    pub multipliers: HashMap<String, f32>,
    /// Slot-0 unlocked mirror for cheap `unlocked` without map lookup churn in hot paths.
    pub unlocked: HashSet<String>,
    pub catalog: Vec<CapabilityDef>,
    pub revision: u64,
}

impl ResearchCapabilityBook {
    fn ensure_faction(&mut self, slot: u8) -> &mut FactionResearchState {
        self.by_faction.entry(slot).or_default()
    }

    #[must_use]
    pub fn faction(&self, slot: u8) -> Option<&FactionResearchState> {
        self.by_faction.get(&slot)
    }

    #[must_use]
    pub fn mastery_for(&self, slot: u8, id: &str) -> f32 {
        self.by_faction
            .get(&slot)
            .and_then(|f| f.mastery.get(id).copied())
            .unwrap_or(0.0)
    }

    #[must_use]
    pub fn unlocked_for(&self, slot: u8, id: &str) -> bool {
        self.by_faction
            .get(&slot)
            .is_some_and(|f| f.unlocked.contains(id))
    }

    #[must_use]
    pub fn unlocked(&self, id: &str) -> bool {
        self.unlocked_for(0, id)
    }

    #[must_use]
    pub fn all_unlocked_for<'a>(&self, slot: u8, ids: impl IntoIterator<Item = &'a str>) -> bool {
        ids.into_iter().all(|id| self.unlocked_for(slot, id))
    }

    #[must_use]
    pub fn all_unlocked<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> bool {
        self.all_unlocked_for(0, ids)
    }

    /// Force-unlock for `slot` (scenario cheat / tests). Ignores prerequisites and cost.
    /// Sets mastery to 1.0 (full retention).
    pub fn unlock_for(&mut self, slot: u8, id: impl Into<String>) {
        let id = id.into();
        let fac = self.ensure_faction(slot);
        fac.mastery.insert(id.clone(), 1.0);
        let newly = fac.unlocked.insert(id.clone());
        if fac.active.as_deref() == Some(id.as_str()) {
            fac.active = None;
            fac.progress_points = 0.0;
        }
        if newly || slot == 0 {
            self.revision = self.revision.wrapping_add(1);
            if slot == 0 {
                self.unlocked.insert(id.clone());
                self.progress.insert(id, 1.0);
            }
        }
    }

    /// Apply a mastery multiplier and sync unlock set from retention thresholds.
    pub fn apply_mastery_mul(&mut self, slot: u8, id: &str, mul: f32) {
        let held = {
            let fac = self.ensure_faction(slot);
            let cur = fac.mastery.get(id).copied().unwrap_or(0.0);
            let next = (cur * mul.clamp(0.0, 1.0)).clamp(0.0, 1.0);
            fac.mastery.insert(id.to_string(), next);
            sync_unlock_from_mastery(fac, id);
            (next, fac.unlocked.contains(id))
        };
        self.revision = self.revision.wrapping_add(1);
        if slot == 0 {
            if held.1 {
                self.unlocked.insert(id.to_string());
            } else {
                self.unlocked.remove(id);
            }
            self.progress.insert(id.to_string(), held.0);
        }
    }

    pub fn unlock(&mut self, id: impl Into<String>) {
        self.unlock_for(0, id);
    }

    pub fn set_multiplier_for(&mut self, slot: u8, id: impl Into<String>, value: f32) {
        let id = id.into();
        self.ensure_faction(slot)
            .multipliers
            .insert(id.clone(), value);
        self.revision = self.revision.wrapping_add(1);
        if slot == 0 {
            self.multipliers.insert(id, value);
        }
    }

    pub fn set_multiplier(&mut self, id: impl Into<String>, value: f32) {
        self.set_multiplier_for(0, id, value);
    }

    #[must_use]
    pub fn multiplier_for(&self, slot: u8, id: &str) -> f32 {
        self.by_faction
            .get(&slot)
            .and_then(|f| f.multipliers.get(id).copied())
            .unwrap_or(0.0)
    }

    #[must_use]
    pub fn multiplier(&self, id: &str) -> f32 {
        self.multiplier_for(0, id)
    }

    /// Manufacturing yield scale; default 1.0 when unset.
    #[must_use]
    pub fn yield_mul_for(&self, slot: u8, id: &str) -> f32 {
        self.by_faction
            .get(&slot)
            .and_then(|f| f.multipliers.get(id).copied())
            .unwrap_or(1.0)
            .max(0.0)
    }

    #[must_use]
    pub fn yield_mul(&self, id: &str) -> f32 {
        self.yield_mul_for(0, id)
    }

    #[must_use]
    pub fn link_resist(&self, base: f32) -> f32 {
        (base + self.multiplier(ids::WX_RESIST_LINK)).clamp(0.0, 0.85)
    }

    #[must_use]
    pub fn sensor_resist(&self, base: f32) -> f32 {
        (base + self.multiplier(ids::WX_RESIST_SENSOR)).clamp(0.0, 0.85)
    }

    #[must_use]
    pub fn max_uas_autonomy_level_for(&self, slot: u8) -> u8 {
        if self.unlocked_for(slot, ids::UAS_AUTONOMY_L3) {
            3
        } else if self.unlocked_for(slot, ids::UAS_AUTONOMY_L2) {
            2
        } else {
            1
        }
    }

    #[must_use]
    pub fn max_uas_autonomy_level(&self) -> u8 {
        self.max_uas_autonomy_level_for(0)
    }

    #[must_use]
    pub fn catalog_get(&self, id: &str) -> Option<&CapabilityDef> {
        self.catalog.iter().find(|c| c.id == id)
    }

    /// True when every prerequisite id is unlocked for `slot`.
    #[must_use]
    pub fn prereqs_met_for(&self, slot: u8, id: &str) -> bool {
        let Some(def) = self.catalog_get(id) else {
            return false;
        };
        self.all_unlocked_for(slot, def.prerequisites.iter().map(String::as_str))
    }

    /// Start (or retarget) research for `slot`. Returns false if unknown, already unlocked, or prereqs missing.
    pub fn try_focus(&mut self, slot: u8, id: &str) -> bool {
        if self.unlocked_for(slot, id) {
            return false;
        }
        if !self.prereqs_met_for(slot, id) {
            return false;
        }
        if self.catalog_get(id).is_none() {
            return false;
        }
        let fac = self.ensure_faction(slot);
        if fac.active.as_deref() != Some(id) {
            fac.active = Some(id.into());
            fac.progress_points = 0.0;
            self.revision = self.revision.wrapping_add(1);
        }
        true
    }

    /// Catalog entries the faction may start now (prereqs met, not unlocked), stable catalog order.
    #[must_use]
    pub fn researchable_for(&self, slot: u8) -> Vec<&CapabilityDef> {
        self.catalog
            .iter()
            .filter(|c| !self.unlocked_for(slot, &c.id) && self.prereqs_met_for(slot, &c.id))
            .collect()
    }
}

/// Shared read stubs — prove sat/comms/manuf consume the same ledger (not drone-only).
#[derive(Resource, Clone, Debug, Default)]
pub struct ResearchConsumerStubs {
    pub sat_downlink_ready: bool,
    pub comms_fiber_ready: bool,
    pub manuf_uas_yield: f32,
    pub manuf_cruise_line: bool,
    pub owa_jet: bool,
}

pub fn sync_research_consumer_stubs_system(
    book: Res<ResearchCapabilityBook>,
    mut stubs: ResMut<ResearchConsumerStubs>,
) {
    stubs.sat_downlink_ready = book.unlocked(ids::SAT_DOWNLINK_BASIC);
    stubs.comms_fiber_ready = book.unlocked(ids::COMMS_FIBER_OPS);
    stubs.manuf_uas_yield = book.yield_mul(ids::MANUF_UAS_ASSEMBLY);
    stubs.manuf_cruise_line = book.unlocked(ids::MANUF_CRUISE_LINE);
    stubs.owa_jet = book.unlocked(ids::OWA_JET);
}

fn sync_unlock_from_mastery(fac: &mut FactionResearchState, id: &str) {
    let m = fac.mastery.get(id).copied().unwrap_or(0.0);
    if m >= RETAIN_UNLOCK {
        fac.unlocked.insert(id.to_string());
    } else if m < RETAIN_LOST {
        fac.unlocked.remove(id);
    }
}

/// Drain AI / scenario commands into the book (sole writer with the progress tick).
pub fn apply_research_commands_system(
    mut queue: ResMut<ResearchCommandQueue>,
    mut book: ResMut<ResearchCapabilityBook>,
    capacity: Option<ResMut<ResearchCapacityBook>>,
) {
    if queue.unlocks.is_empty() && queue.focus.is_empty() && queue.shocks.is_empty() {
        return;
    }
    let unlocks = std::mem::take(&mut queue.unlocks);
    let focus = std::mem::take(&mut queue.focus);
    let shocks = std::mem::take(&mut queue.shocks);
    for cmd in unlocks {
        book.unlock_for(cmd.faction_slot, cmd.capability_id);
    }
    for cmd in focus {
        let _ = book.try_focus(cmd.faction_slot, &cmd.capability_id);
    }
    if shocks.is_empty() {
        return;
    }
    // Shocks need capacity; harnesses without the book still apply unlock/focus.
    let Some(mut capacity) = capacity else {
        return;
    };
    for shock in shocks {
        apply_research_shock(&mut book, &mut capacity, shock);
    }
}

fn apply_research_shock(
    book: &mut ResearchCapabilityBook,
    capacity: &mut ResearchCapacityBook,
    shock: ResearchShockCmd,
) {
    match shock {
        ResearchShockCmd::InstituteLost { faction_slot } => {
            let mut cap = capacity.capacity(faction_slot);
            cap.labs = cap.labs.saturating_sub(1);
            capacity.set_capacity(faction_slot, cap);
            let ids: Vec<String> = book
                .faction(faction_slot)
                .map(|f| f.mastery.keys().cloned().collect())
                .unwrap_or_default();
            for id in ids {
                book.apply_mastery_mul(faction_slot, &id, 0.55);
            }
        }
        ResearchShockCmd::FundingCut {
            faction_slot,
            funding_01,
        } => {
            let mut cap = capacity.capacity(faction_slot);
            cap.funding_01 = funding_01.clamp(0.0, 1.0);
            capacity.set_capacity(faction_slot, cap);
        }
        ResearchShockCmd::StaffDeaths {
            faction_slot,
            staff_mul,
        } => {
            let mut cap = capacity.capacity(faction_slot);
            cap.staff_01 = (cap.staff_01 * staff_mul.clamp(0.0, 1.0)).clamp(0.0, 1.0);
            capacity.set_capacity(faction_slot, cap);
            let ids: Vec<String> = book
                .faction(faction_slot)
                .map(|f| f.mastery.keys().cloned().collect())
                .unwrap_or_default();
            for id in ids {
                book.apply_mastery_mul(faction_slot, &id, 0.85 + 0.15 * staff_mul.clamp(0.0, 1.0));
            }
        }
        ResearchShockCmd::MasteryHit {
            faction_slot,
            capability_id,
            mastery_mul,
        } => {
            book.apply_mastery_mul(faction_slot, &capability_id, mastery_mul);
        }
    }
}

/// Accrue points on each faction's active project; decay mastery; unlock when cost is met.
pub fn tick_research_progress_system(
    clock: Res<SimStepClock>,
    capacity: Option<Res<ResearchCapacityBook>>,
    mut book: ResMut<ResearchCapabilityBook>,
) {
    let due = clock.due;
    if due == 0 {
        return;
    }
    let due_f = due as f32;
    let empty_cap = ResearchCapacityBook::default();
    let capacity_ref = capacity.as_deref().unwrap_or(&empty_cap);
    let slots: Vec<u8> = {
        let mut s: Vec<u8> = book.by_faction.keys().copied().collect();
        for k in capacity_ref.by_faction.keys() {
            if !s.contains(k) {
                s.push(*k);
            }
        }
        s
    };
    for slot in slots {
        let rate = capacity_ref.capacity(slot).rate();
        // Retention: starve → fast decay; funded labs → mild institutional attrition only.
        let decay = if rate < 0.15 {
            MASTERY_DECAY_STARVED
        } else {
            MASTERY_DECAY_BASE / rate.max(0.25)
        } * due_f;
        if decay > 0.0 {
            let ids: Vec<String> = book
                .faction(slot)
                .map(|f| f.mastery.keys().cloned().collect())
                .unwrap_or_default();
            for id in ids {
                let sync = {
                    let fac = book.ensure_faction(slot);
                    let cur = fac.mastery.get(&id).copied().unwrap_or(0.0);
                    if cur <= 0.0 {
                        None
                    } else if fac.active.as_deref() == Some(id.as_str()) {
                        // Active project is being reinforced — skip decay for that id.
                        None
                    } else {
                        let next = (cur - decay).clamp(0.0, 1.0);
                        fac.mastery.insert(id.clone(), next);
                        sync_unlock_from_mastery(fac, &id);
                        Some((next, fac.unlocked.contains(&id)))
                    }
                };
                let Some((next, held)) = sync else {
                    continue;
                };
                if slot == 0 {
                    if held {
                        book.unlocked.insert(id.clone());
                    } else {
                        book.unlocked.remove(&id);
                    }
                    book.progress.insert(id, next);
                }
                book.revision = book.revision.wrapping_add(1);
            }
        }

        let Some(active_id) = book
            .by_faction
            .get(&slot)
            .and_then(|f| f.active.clone())
        else {
            continue;
        };
        let Some(cost) = book.catalog_get(&active_id).map(|c| c.cost.max(0.0)) else {
            if let Some(fac) = book.by_faction.get_mut(&slot) {
                fac.active = None;
                fac.progress_points = 0.0;
            }
            continue;
        };
        let add = RESEARCH_POINTS_PER_STEP * due_f * rate.max(0.0);
        let fac = book.ensure_faction(slot);
        fac.progress_points = (fac.progress_points + add).max(0.0);
        let pts = fac.progress_points;
        if slot == 0 {
            let frac = if cost > 0.0 {
                (pts / cost).clamp(0.0, 1.0)
            } else {
                1.0
            };
            book.progress.insert(active_id.clone(), frac);
        }
        if pts + f32::EPSILON >= cost {
            book.unlock_for(slot, active_id);
        } else {
            book.revision = book.revision.wrapping_add(1);
        }
    }
}

/// Catalog used by unit tests (same as on-disk defaults when RON is missing).
#[must_use]
pub fn tests_catalog() -> Vec<CapabilityDef> {
    default_catalog()
}

fn load_catalog_from_disk() -> Vec<CapabilityDef> {
    let path = Path::new(CAPABILITIES_RON);
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return default_catalog(),
    };
    match ron::from_str::<CapabilitiesFile>(&text) {
        Ok(f) => f
            .capabilities
            .into_iter()
            .map(|c| CapabilityDef {
                id: c.id,
                label: c.label,
                domain: c.domain,
                prerequisites: c.prerequisites,
                cost: c.cost.max(0.0),
                time_steps: c.time_steps.max(1),
            })
            .collect(),
        Err(_) => default_catalog(),
    }
}

fn default_catalog() -> Vec<CapabilityDef> {
    [
        (
            ids::COMMS_FIBER_OPS,
            "Fiber-optic C2",
            "comms",
            &[][..],
            30.0,
            30,
        ),
        (
            ids::SAT_DOWNLINK_BASIC,
            "Satellite downlink",
            "sat",
            &[],
            40.0,
            40,
        ),
        (
            ids::UAS_AUTONOMY_L2,
            "UAS autonomy L2",
            "uas",
            &[],
            50.0,
            50,
        ),
        (
            ids::UAS_AUTONOMY_L3,
            "UAS autonomy L3",
            "uas",
            &[ids::UAS_AUTONOMY_L2],
            70.0,
            70,
        ),
        (
            ids::SENSOR_SEEKER_IR,
            "IR seeker",
            "sensor",
            &[],
            40.0,
            40,
        ),
        (
            ids::MANUF_UAS_ASSEMBLY,
            "UAS assembly",
            "manuf",
            &[],
            40.0,
            40,
        ),
        (
            ids::MANUF_CRUISE_LINE,
            "Cruise line",
            "manuf",
            &[ids::MANUF_UAS_ASSEMBLY],
            60.0,
            60,
        ),
        (
            ids::OWA_JET,
            "OWA jet",
            "uas",
            &[ids::MANUF_CRUISE_LINE],
            80.0,
            80,
        ),
        (
            ids::WX_RESIST_LINK,
            "WX link resist",
            "wx",
            &[],
            20.0,
            20,
        ),
        (
            ids::WX_RESIST_SENSOR,
            "WX sensor resist",
            "wx",
            &[],
            20.0,
            20,
        ),
        (
            ids::NUCLEAR_GEN_II_PLUS,
            "Nuclear Gen II+",
            "power",
            &[],
            100.0,
            100,
        ),
    ]
    .into_iter()
    .map(|(id, label, domain, prereqs, cost, time_steps)| CapabilityDef {
        id: id.into(),
        label: label.into(),
        domain: domain.into(),
        prerequisites: prereqs.iter().map(|s| (*s).into()).collect(),
        cost,
        time_steps,
    })
    .collect()
}

/// Prefer military / manuf / OWA when aggression is high; otherwise catalog order.
#[must_use]
pub fn pick_research_for_doctrine(
    book: &ResearchCapabilityBook,
    slot: u8,
    aggression: f32,
    development_focus: f32,
) -> Option<String> {
    let candidates = book.researchable_for(slot);
    if candidates.is_empty() {
        return None;
    }
    let score = |c: &CapabilityDef| -> f32 {
        let domain_bias = match c.domain.as_str() {
            "manuf" | "uas" | "sensor" => aggression,
            "power" | "comms" | "sat" => development_focus,
            _ => 0.35,
        };
        // Prefer OWA jet / cruise when aggressive; stable tie-break by catalog index.
        let named = if c.id == ids::OWA_JET {
            aggression * 1.5
        } else if c.id == ids::MANUF_CRUISE_LINE {
            aggression * 1.2
        } else if c.id == ids::MANUF_UAS_ASSEMBLY {
            (aggression + development_focus) * 0.6
        } else {
            0.0
        };
        domain_bias + named
    };
    let mut best: Option<(&CapabilityDef, f32, usize)> = None;
    for (idx, c) in candidates.into_iter().enumerate() {
        let s = score(c);
        match best {
            None => best = Some((c, s, idx)),
            Some((_, bs, bi)) if s > bs + 1e-6 || ((s - bs).abs() <= 1e-6 && idx < bi) => {
                best = Some((c, s, idx));
            }
            _ => {}
        }
    }
    best.map(|(c, _, _)| c.id.clone())
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum ResearchSystemSet {
    /// Drain command queue then tick progress.
    Drive,
}

pub struct ResearchCapabilityPlugin;

impl Plugin for ResearchCapabilityPlugin {
    fn build(&self, app: &mut App) {
        ensure_sim_step_clock(app);
        let mut book = ResearchCapabilityBook {
            catalog: load_catalog_from_disk(),
            ..Default::default()
        };
        // Baseline manuf yield so plants are not zeroed when id unset (slot 0).
        book.set_multiplier(ids::MANUF_UAS_ASSEMBLY, 1.0);
        book.ensure_faction(0);
        app.insert_resource(book)
            .init_resource::<ResearchConsumerStubs>()
            .init_resource::<ResearchCommandQueue>()
            .init_resource::<ResearchCapacityBook>()
            .configure_sets(
                Update,
                // After AI picks enqueue focus so the same sim step can start accruing.
                ResearchSystemSet::Drive
                    .after(SimControlSystemSet::AdvanceSimTick)
                    .after(crate::ai::faction::FactionAiSet::Tick),
            )
            .add_systems(
                Update,
                (
                    apply_research_commands_system,
                    tick_research_progress_system,
                    sync_research_consumer_stubs_system,
                )
                    .chain()
                    .in_set(ResearchSystemSet::Drive),
            )
            .add_plugins(EngineeringQualityPlugin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn research_capability_shared_fiber_gates_drone_and_comms_stub() {
        let mut book = ResearchCapabilityBook::default();
        assert!(!book.unlocked(ids::COMMS_FIBER_OPS));
        book.unlock(ids::COMMS_FIBER_OPS);
        assert!(book.unlocked(ids::COMMS_FIBER_OPS));
        let mut stubs = ResearchConsumerStubs::default();
        stubs.comms_fiber_ready = book.unlocked(ids::COMMS_FIBER_OPS);
        stubs.sat_downlink_ready = book.unlocked(ids::SAT_DOWNLINK_BASIC);
        assert!(stubs.comms_fiber_ready);
        assert!(!stubs.sat_downlink_ready);
        assert!(book.unlocked(ids::COMMS_FIBER_OPS));
    }

    #[test]
    fn research_capability_autonomy_and_resist() {
        let mut book = ResearchCapabilityBook::default();
        assert_eq!(book.max_uas_autonomy_level(), 1);
        book.unlock(ids::UAS_AUTONOMY_L2);
        assert_eq!(book.max_uas_autonomy_level(), 2);
        book.set_multiplier(ids::WX_RESIST_LINK, 0.5);
        assert!((book.link_resist(0.9) - 0.85).abs() < 1e-3);
        assert!((book.yield_mul(ids::MANUF_UAS_ASSEMBLY) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn no_drone_research_state_type_in_research_module() {
        let _ = std::any::type_name::<ResearchCapabilityBook>();
    }

    #[test]
    fn research_capability_plant_and_drone_share_cruise_id() {
        let mut book = ResearchCapabilityBook::default();
        assert!(!book.unlocked(ids::MANUF_CRUISE_LINE));
        book.unlock(ids::MANUF_CRUISE_LINE);
        assert!(book.all_unlocked([ids::MANUF_CRUISE_LINE]));
        let mut stubs = ResearchConsumerStubs::default();
        sync_research_consumer_stubs_system_pure(&book, &mut stubs);
        assert!(stubs.manuf_cruise_line);
    }

    #[test]
    fn research_v2_prereqs_block_focus_until_met() {
        let mut book = ResearchCapabilityBook {
            catalog: default_catalog(),
            ..Default::default()
        };
        assert!(!book.try_focus(1, ids::MANUF_CRUISE_LINE));
        assert!(book.try_focus(1, ids::MANUF_UAS_ASSEMBLY));
        book.unlock_for(1, ids::MANUF_UAS_ASSEMBLY);
        assert!(book.try_focus(1, ids::MANUF_CRUISE_LINE));
    }

    #[test]
    fn research_v2_per_faction_unlocks_are_isolated() {
        let mut book = ResearchCapabilityBook {
            catalog: default_catalog(),
            ..Default::default()
        };
        book.unlock_for(1, ids::MANUF_CRUISE_LINE);
        assert!(book.unlocked_for(1, ids::MANUF_CRUISE_LINE));
        assert!(!book.unlocked_for(2, ids::MANUF_CRUISE_LINE));
        assert!(!book.unlocked(ids::MANUF_CRUISE_LINE));
    }

    #[test]
    fn research_v2_driver_unlocks_owa_jet_after_prereq_chain() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SimStepClock>()
            .insert_resource(ResearchCapabilityBook {
                catalog: default_catalog(),
                ..Default::default()
            })
            .init_resource::<ResearchCommandQueue>()
            .init_resource::<ResearchCapacityBook>()
            .add_systems(
                Update,
                (
                    apply_research_commands_system,
                    tick_research_progress_system,
                )
                    .chain(),
            );

        let slot = 1u8;
        // Seed prereqs so focus on owa_jet is legal after cruise.
        {
            let mut book = app.world_mut().resource_mut::<ResearchCapabilityBook>();
            book.unlock_for(slot, ids::MANUF_UAS_ASSEMBLY);
            book.unlock_for(slot, ids::MANUF_CRUISE_LINE);
        }
        app.world_mut()
            .resource_mut::<ResearchCommandQueue>()
            .focus(slot, ids::OWA_JET);

        // cost 80 @ 1 pt/step → 80 steps
        for _ in 0..80 {
            {
                let mut clock = app.world_mut().resource_mut::<SimStepClock>();
                clock.due = 1;
                clock.steps = clock.steps.wrapping_add(1);
            }
            app.update();
        }
        let book = app.world().resource::<ResearchCapabilityBook>();
        assert!(
            book.unlocked_for(slot, ids::OWA_JET),
            "faction {slot} should unlock uas.owa_jet via driver"
        );
    }

    #[test]
    fn research_v2_pick_prefers_owa_path_when_aggressive() {
        let mut book = ResearchCapabilityBook {
            catalog: default_catalog(),
            ..Default::default()
        };
        book.unlock_for(1, ids::MANUF_UAS_ASSEMBLY);
        book.unlock_for(1, ids::MANUF_CRUISE_LINE);
        let id = pick_research_for_doctrine(&book, 1, 0.9, 0.2).expect("candidate");
        assert_eq!(id, ids::OWA_JET);
    }

    #[test]
    fn research_v2_command_queue_unlock_is_production_path() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(ResearchCapabilityBook {
                catalog: default_catalog(),
                ..Default::default()
            })
            .init_resource::<ResearchCommandQueue>()
            .init_resource::<ResearchCapacityBook>()
            .init_resource::<SimStepClock>()
            .add_systems(Update, apply_research_commands_system);
        app.world_mut()
            .resource_mut::<ResearchCommandQueue>()
            .unlock(0, ids::MANUF_CRUISE_LINE);
        app.update();
        assert!(app
            .world()
            .resource::<ResearchCapabilityBook>()
            .unlocked(ids::MANUF_CRUISE_LINE));
    }

    #[test]
    fn research_knowledge_starvation_loses_unlock() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(ResearchCapabilityBook {
                catalog: default_catalog(),
                ..Default::default()
            })
            .init_resource::<ResearchCommandQueue>()
            .init_resource::<ResearchCapacityBook>()
            .init_resource::<SimStepClock>()
            .add_systems(
                Update,
                (
                    apply_research_commands_system,
                    tick_research_progress_system,
                )
                    .chain(),
            );
        let slot = 1u8;
        {
            let mut book = app.world_mut().resource_mut::<ResearchCapabilityBook>();
            book.unlock_for(slot, ids::COMMS_FIBER_OPS);
            assert!(book.unlocked_for(slot, ids::COMMS_FIBER_OPS));
        }
        {
            let mut cap = app.world_mut().resource_mut::<ResearchCapacityBook>();
            cap.set_capacity(
                slot,
                ResearchCapacity {
                    labs: 0,
                    funding_01: 0.0,
                    staff_01: 0.0,
                },
            );
        }
        // Starve long enough that mastery drops below RETAIN_LOST.
        for _ in 0..200 {
            {
                let mut clock = app.world_mut().resource_mut::<SimStepClock>();
                clock.due = 1;
                clock.steps = clock.steps.wrapping_add(1);
            }
            app.update();
        }
        let book = app.world().resource::<ResearchCapabilityBook>();
        assert!(
            !book.unlocked_for(slot, ids::COMMS_FIBER_OPS),
            "starved faction must lose held knowledge"
        );
        assert!(
            book.mastery_for(slot, ids::COMMS_FIBER_OPS) < RETAIN_LOST,
            "mastery should sit below loss threshold"
        );
    }

    #[test]
    fn research_institute_lost_shock_cuts_mastery() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(ResearchCapabilityBook {
                catalog: default_catalog(),
                ..Default::default()
            })
            .init_resource::<ResearchCommandQueue>()
            .init_resource::<ResearchCapacityBook>()
            .init_resource::<SimStepClock>()
            .add_systems(Update, apply_research_commands_system);
        let slot = 2u8;
        {
            let mut book = app.world_mut().resource_mut::<ResearchCapabilityBook>();
            book.unlock_for(slot, ids::SAT_DOWNLINK_BASIC);
        }
        app.world_mut()
            .resource_mut::<ResearchCommandQueue>()
            .institute_lost(slot);
        app.update();
        let book = app.world().resource::<ResearchCapabilityBook>();
        let m = book.mastery_for(slot, ids::SAT_DOWNLINK_BASIC);
        assert!(
            (m - 0.55).abs() < 1e-3,
            "institute loss should multiply mastery by 0.55, got {m}"
        );
        let cap = app.world().resource::<ResearchCapacityBook>().capacity(slot);
        assert_eq!(cap.labs, 0, "default 1 lab minus shock → 0");
    }

    #[test]
    fn research_knowledge_can_be_re_researched_after_loss() {
        let mut book = ResearchCapabilityBook {
            catalog: default_catalog(),
            ..Default::default()
        };
        book.unlock_for(1, ids::MANUF_UAS_ASSEMBLY);
        book.apply_mastery_mul(1, ids::MANUF_UAS_ASSEMBLY, 0.0);
        assert!(!book.unlocked_for(1, ids::MANUF_UAS_ASSEMBLY));
        assert!(
            book.try_focus(1, ids::MANUF_UAS_ASSEMBLY),
            "lost knowledge must be researchable again"
        );
    }

    fn sync_research_consumer_stubs_system_pure(
        book: &ResearchCapabilityBook,
        stubs: &mut ResearchConsumerStubs,
    ) {
        stubs.sat_downlink_ready = book.unlocked(ids::SAT_DOWNLINK_BASIC);
        stubs.comms_fiber_ready = book.unlocked(ids::COMMS_FIBER_OPS);
        stubs.manuf_uas_yield = book.yield_mul(ids::MANUF_UAS_ASSEMBLY);
        stubs.manuf_cruise_line = book.unlocked(ids::MANUF_CRUISE_LINE);
        stubs.owa_jet = book.unlocked(ids::OWA_JET);
    }
}
