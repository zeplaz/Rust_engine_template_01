//! PLAN-ENGINEERING-QUALITY-FLOWS-v1 — design points, flows, doctrine, batches, recipes.
//!
//! Sole writer: systems in this module (+ command apply). Manuf / combat / UI read recipes
//! and [`EngineeringFrame`]; UI enqueues cmds only.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::systems::sim_control::SimStepClock;

use super::{ResearchCapacityBook, ResearchSystemSet};

/// Repo-relative path of the doctrine table.
pub const ENGINEERING_DOCTRINE_RON: &str = "assets/configs/research/engineering_doctrine_v1.ron";
const EMBEDDED_ENGINEERING_DOCTRINE: &str =
    include_str!("../../assets/configs/research/engineering_doctrine_v1.ron");

/// Design points earned per sim step from labs at capacity rate 1.0 (split by flow weights).
pub const DP_LAB_INCOME_PER_STEP: f32 = 0.35;
/// Base DP from producing one unit (before diminishing returns).
pub const DP_PER_UNIT_BASE: f32 = 0.85;
/// DP from one field-usage / failure feedback event.
pub const DP_FIELD_FEEDBACK: f32 = 0.55;
/// Cost in DP to raise one aspect by 0.05.
pub const DP_ASPECT_STEP_COST: f32 = 2.0;
pub const ASPECT_STEP: f32 = 0.05;

/// Seven base figures of one doctrine.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoctrineBase {
    pub doctrine: ProductionDoctrine,
    pub cost: f32,
    pub time: f32,
    pub throughput: f32,
    pub quality: f32,
    pub variance: f32,
    pub failure: f32,
    pub spares: f32,
}

/// Figures `recipe_from_design` and the design-point ledger read. Clamps stay in code.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineeringDoctrineTable {
    pub schema_version: u32,
    pub table_id: String,
    #[serde(default = "default_dp_lab")]
    pub dp_lab_income_per_step: f32,
    #[serde(default = "default_dp_unit")]
    pub dp_per_unit_base: f32,
    #[serde(default = "default_dp_field")]
    pub dp_field_feedback: f32,
    #[serde(default = "default_dp_step_cost")]
    pub dp_aspect_step_cost: f32,
    #[serde(default = "default_aspect_step")]
    pub aspect_step: f32,
    #[serde(default = "default_learn_rate")]
    pub learn_rate: f32,
    #[serde(default = "default_line_sqrt")]
    pub line_sqrt_scale: f32,
    #[serde(default = "default_line_bias")]
    pub line_bias: f32,
    #[serde(default = "default_retool_mul")]
    pub retool_cost_time_mul: f32,
    #[serde(default = "default_retool_quality")]
    pub retool_quality_penalty: f32,
    #[serde(default = "default_opt_cost")]
    pub opt_cost: f32,
    #[serde(default = "default_opt_time")]
    pub opt_time: f32,
    #[serde(default = "default_learn_thru")]
    pub learn_throughput: f32,
    #[serde(default = "default_std_thru")]
    pub std_throughput: f32,
    #[serde(default = "default_quality_aspect")]
    pub quality_aspect: f32,
    #[serde(default = "default_adapt_quality")]
    pub adapt_quality: f32,
    #[serde(default = "default_learn_quality")]
    pub learn_quality: f32,
    #[serde(default = "default_std_variance")]
    pub std_variance: f32,
    #[serde(default = "default_quality_fail")]
    pub quality_fail: f32,
    #[serde(default = "default_std_fail")]
    pub std_fail: f32,
    #[serde(default = "default_adapt_fail")]
    pub adapt_fail: f32,
    #[serde(default = "default_failure_bias")]
    pub failure_bias: f32,
    #[serde(default = "default_spare_aspect")]
    pub spare_aspect: f32,
    #[serde(default = "default_std_spare")]
    pub std_spare: f32,
    #[serde(default = "default_iterate_spare")]
    pub iterate_spare_penalty: f32,
    #[serde(default = "default_doctrines")]
    pub doctrines: Vec<DoctrineBase>,
}

fn default_dp_lab() -> f32 { 0.35 }
fn default_dp_unit() -> f32 { 0.85 }
fn default_dp_field() -> f32 { 0.55 }
fn default_dp_step_cost() -> f32 { 2.0 }
fn default_aspect_step() -> f32 { 0.05 }
fn default_learn_rate() -> f32 { 0.04 }
fn default_line_sqrt() -> f32 { 0.35 }
fn default_line_bias() -> f32 { 0.65 }
fn default_retool_mul() -> f32 { 1.25 }
fn default_retool_quality() -> f32 { 0.08 }
fn default_opt_cost() -> f32 { 0.25 }
fn default_opt_time() -> f32 { 0.2 }
fn default_learn_thru() -> f32 { 0.5 }
fn default_std_thru() -> f32 { 0.25 }
fn default_quality_aspect() -> f32 { 0.35 }
fn default_adapt_quality() -> f32 { 0.1 }
fn default_learn_quality() -> f32 { 0.15 }
fn default_std_variance() -> f32 { 0.6 }
fn default_quality_fail() -> f32 { 0.35 }
fn default_std_fail() -> f32 { 0.25 }
fn default_adapt_fail() -> f32 { 0.15 }
fn default_failure_bias() -> f32 { 0.35 }
fn default_spare_aspect() -> f32 { 0.4 }
fn default_std_spare() -> f32 { 0.25 }
fn default_iterate_spare() -> f32 { 0.12 }
fn default_doctrines() -> Vec<DoctrineBase> {
    vec![
        DoctrineBase { doctrine: ProductionDoctrine::Prototype, cost: 1.45, time: 1.55, throughput: 0.45, quality: 0.62, variance: 0.22, failure: 0.22, spares: 0.18 },
        DoctrineBase { doctrine: ProductionDoctrine::Iterate, cost: 1.2, time: 1.25, throughput: 0.75, quality: 0.58, variance: 0.18, failure: 0.18, spares: 0.28 },
        DoctrineBase { doctrine: ProductionDoctrine::Mass, cost: 0.85, time: 0.8, throughput: 1.15, quality: 0.52, variance: 0.08, failure: 0.1, spares: 0.55 },
    ]
}

impl Default for EngineeringDoctrineTable {
    fn default() -> Self {
        parse_engineering_doctrine(EMBEDDED_ENGINEERING_DOCTRINE)
            .expect("embedded engineering_doctrine_v1.ron must parse")
    }
}

impl EngineeringDoctrineTable {
    #[must_use]
    pub fn doctrine(&self, doctrine: ProductionDoctrine) -> DoctrineBase {
        self.doctrines
            .iter()
            .copied()
            .find(|d| d.doctrine == doctrine)
            .unwrap_or(DoctrineBase {
                doctrine,
                cost: 1.0,
                time: 1.0,
                throughput: 1.0,
                quality: 0.5,
                variance: 0.1,
                failure: 0.1,
                spares: 0.3,
            })
    }
}

fn parse_engineering_doctrine(text: &str) -> Result<EngineeringDoctrineTable, String> {
    ron::from_str(text).map_err(|e| format!("engineering doctrine RON parse: {e}"))
}

fn doctrine_slot() -> &'static Mutex<EngineeringDoctrineTable> {
    static SLOT: OnceLock<Mutex<EngineeringDoctrineTable>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(load_engineering_doctrine()))
}

/// Loaded table: disk file when present, else the compiled-in default.
#[must_use]
pub fn doctrine_table() -> EngineeringDoctrineTable {
    doctrine_slot().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn repo_asset_path(rel: &str) -> PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .map(|root| root.join(rel))
        .unwrap_or_else(|| PathBuf::from(rel))
}

fn load_engineering_doctrine() -> EngineeringDoctrineTable {
    let path = repo_asset_path(ENGINEERING_DOCTRINE_RON);
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_engineering_doctrine(&text).unwrap_or_else(|_| EngineeringDoctrineTable::default()),
        Err(_) => EngineeringDoctrineTable::default(),
    }
}

/// Replace the loaded table (tests). Production loads once at first use.
pub fn set_doctrine_table(table: EngineeringDoctrineTable) {
    *doctrine_slot().lock().unwrap_or_else(|e| e.into_inner()) = table;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EngineeringStream {
    Civil,
    Military,
    Power,
    Logistics,
    Comms,
}

impl EngineeringStream {
    pub const ALL: [Self; 5] = [
        Self::Civil,
        Self::Military,
        Self::Power,
        Self::Logistics,
        Self::Comms,
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Civil => "civil",
            Self::Military => "military",
            Self::Power => "power",
            Self::Logistics => "logistics",
            Self::Comms => "comms",
        }
    }

    #[must_use]
    pub fn from_capability_domain(domain: &str) -> Self {
        match domain {
            "power" => Self::Power,
            "comms" | "sat" => Self::Comms,
            "manuf" | "uas" | "sensor" => Self::Military,
            "wx" => Self::Logistics,
            _ => Self::Civil,
        }
    }

    #[must_use]
    pub fn from_blueprint_id(blueprint_id: &str) -> Self {
        let b = blueprint_id.to_ascii_lowercase();
        if b.contains("uas") || b.contains("missile") || b.contains("cruise") || b.contains("sam")
        {
            Self::Military
        } else if b.contains("power") || b.contains("hydro") || b.contains("nuclear") {
            Self::Power
        } else if b.contains("fiber") || b.contains("comms") {
            Self::Comms
        } else if b.contains("truck") || b.contains("rail") || b.contains("concrete") {
            Self::Logistics
        } else {
            Self::Civil
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EngineeringAspect {
    Quality,
    Optimization,
    Standardization,
    Spares,
    FieldAdapt,
}

impl EngineeringAspect {
    pub const ALL: [Self; 5] = [
        Self::Quality,
        Self::Optimization,
        Self::Standardization,
        Self::Spares,
        Self::FieldAdapt,
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quality => "quality",
            Self::Optimization => "optimization",
            Self::Standardization => "standardization",
            Self::Spares => "spares",
            Self::FieldAdapt => "field_adapt",
        }
    }
}

/// WWII-style production posture per design.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ProductionDoctrine {
    Prototype,
    Iterate,
    #[default]
    Mass,
}

impl ProductionDoctrine {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prototype => "prototype",
            Self::Iterate => "iterate",
            Self::Mass => "mass",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AspectTiers {
    pub quality: f32,
    pub optimization: f32,
    pub standardization: f32,
    pub spares: f32,
    pub field_adapt: f32,
}

impl AspectTiers {
    #[must_use]
    pub fn get(&self, a: EngineeringAspect) -> f32 {
        match a {
            EngineeringAspect::Quality => self.quality,
            EngineeringAspect::Optimization => self.optimization,
            EngineeringAspect::Standardization => self.standardization,
            EngineeringAspect::Spares => self.spares,
            EngineeringAspect::FieldAdapt => self.field_adapt,
        }
        .clamp(0.0, 1.0)
    }

    pub fn set(&mut self, a: EngineeringAspect, v: f32) {
        let v = v.clamp(0.0, 1.0);
        match a {
            EngineeringAspect::Quality => self.quality = v,
            EngineeringAspect::Optimization => self.optimization = v,
            EngineeringAspect::Standardization => self.standardization = v,
            EngineeringAspect::Spares => self.spares = v,
            EngineeringAspect::FieldAdapt => self.field_adapt = v,
        }
    }

    pub fn add(&mut self, a: EngineeringAspect, delta: f32) {
        self.set(a, self.get(a) + delta);
    }

    pub fn scale_all(&mut self, mul: f32) {
        for a in EngineeringAspect::ALL {
            self.set(a, self.get(a) * mul.clamp(0.0, 1.0));
        }
    }
}

/// Saved with the game: a field missing from an older save takes the value of a fresh design.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DesignEngineeringState {
    pub design_id: String,
    pub stream: EngineeringStream,
    pub doctrine: ProductionDoctrine,
    pub aspects: AspectTiers,
    pub units_produced: u64,
    /// Finished output not yet in a batch, always below one unit. Without it a line that makes
    /// less than one unit per step would never record anything.
    pub unrecorded_units: f32,
    pub scale_lines: u32,
    pub recipe_rev: u32,
    pub last_batch_quality: f32,
    pub spare_depth_01: f32,
    pub failure_bias_01: f32,
    /// Sim steps of retooling left after a doctrine change.
    pub retool_ticks_remaining: u32,
}

impl Default for DesignEngineeringState {
    fn default() -> Self {
        Self::new("", EngineeringStream::Civil)
    }
}

impl DesignEngineeringState {
    #[must_use]
    pub fn new(design_id: impl Into<String>, stream: EngineeringStream) -> Self {
        Self {
            design_id: design_id.into(),
            stream,
            doctrine: ProductionDoctrine::Mass,
            aspects: AspectTiers::default(),
            units_produced: 0,
            unrecorded_units: 0.0,
            scale_lines: 1,
            recipe_rev: 0,
            last_batch_quality: 0.55,
            spare_depth_01: 0.35,
            failure_bias_01: 0.15,
            retool_ticks_remaining: 0,
        }
    }
}

/// Effective manuf modifiers derived from doctrine + aspects + learning.
#[derive(Clone, Debug)]
pub struct DesignRecipe {
    pub cost_mul: f32,
    pub time_mul: f32,
    pub throughput_mul: f32,
    pub quality_mean: f32,
    pub quality_var: f32,
    pub failure_rate: f32,
    pub spare_availability: f32,
    pub retool_active: bool,
}

impl Default for DesignRecipe {
    fn default() -> Self {
        Self {
            cost_mul: 1.0,
            time_mul: 1.0,
            throughput_mul: 1.0,
            quality_mean: 0.55,
            quality_var: 0.12,
            failure_rate: 0.12,
            spare_availability: 0.4,
            retool_active: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProductionBatchRecord {
    pub batch_id: u64,
    pub design_id: String,
    pub faction_slot: u8,
    pub quality_01: f32,
    pub recipe_rev: u32,
    pub failure_bias: f32,
    pub doctrine: ProductionDoctrine,
    pub sim_step: u64,
}

/// Name prefix of the made-up designs that hold a whole stream's aspects. No plant builds them.
const STREAM_DESIGN_PREFIX: &str = "__stream.";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FactionEngineeringState {
    /// Unspent design points by stream.
    pub pool_by_stream: BTreeMap<EngineeringStream, f32>,
    /// Flow weights by aspect within each stream (sum ≈ 1).
    pub flow_by_stream: BTreeMap<EngineeringStream, BTreeMap<EngineeringAspect, f32>>,
    pub designs: BTreeMap<String, DesignEngineeringState>,
    pub recent_batches: Vec<ProductionBatchRecord>,
    pub next_batch_id: u64,
    /// Ring buffer of DP income samples for charts (oldest first).
    pub dp_income_history: Vec<f32>,
    pub volume_history: Vec<u64>,
}

impl FactionEngineeringState {
    fn ensure_flow(&mut self, stream: EngineeringStream) {
        self.flow_by_stream.entry(stream).or_insert_with(|| {
            let mut m = BTreeMap::new();
            let w = 1.0 / EngineeringAspect::ALL.len() as f32;
            for a in EngineeringAspect::ALL {
                m.insert(a, w);
            }
            m
        });
        self.pool_by_stream.entry(stream).or_insert(0.0);
    }

    /// The designs this faction's plants have built.
    pub fn plant_designs(&self) -> impl Iterator<Item = &DesignEngineeringState> + '_ {
        self.designs
            .values()
            .filter(|d| !d.design_id.starts_with(STREAM_DESIGN_PREFIX))
    }

    #[must_use]
    pub fn pool(&self, stream: EngineeringStream) -> f32 {
        self.pool_by_stream.get(&stream).copied().unwrap_or(0.0)
    }

    pub fn ensure_design(
        &mut self,
        design_id: &str,
        stream: EngineeringStream,
    ) -> &mut DesignEngineeringState {
        if !self.designs.contains_key(design_id) {
            self.designs
                .insert(design_id.into(), DesignEngineeringState::new(design_id, stream));
        }
        self.designs.get_mut(design_id).expect("just inserted")
    }
}

/// Sole engineering ledger (per faction).
#[derive(Resource, Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DesignPointBook {
    pub by_faction: BTreeMap<u8, FactionEngineeringState>,
    pub revision: u64,
}

impl DesignPointBook {
    fn ensure_faction(&mut self, slot: u8) -> &mut FactionEngineeringState {
        self.by_faction.entry(slot).or_default()
    }

    #[must_use]
    pub fn faction(&self, slot: u8) -> Option<&FactionEngineeringState> {
        self.by_faction.get(&slot)
    }

    /// Make a book read from a save safe to use: a damaged figure must not reach plant output.
    #[must_use]
    pub fn checked_after_load(mut self) -> Self {
        let share = |v: f32, fallback: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { fallback };
        for fac in self.by_faction.values_mut() {
            fac.pool_by_stream.retain(|_, points| points.is_finite() && *points >= 0.0);
            fac.dp_income_history.retain(|points| points.is_finite());
            for flow in fac.flow_by_stream.values_mut() {
                flow.retain(|_, weight| weight.is_finite() && *weight >= 0.0);
            }
            for (id, d) in &mut fac.designs {
                let fresh = DesignEngineeringState::new(id.clone(), d.stream);
                for a in EngineeringAspect::ALL {
                    let tier = share(d.aspects.get(a), 0.0);
                    d.aspects.set(a, tier);
                }
                d.unrecorded_units = share(d.unrecorded_units, 0.0);
                d.last_batch_quality = share(d.last_batch_quality, fresh.last_batch_quality);
                d.spare_depth_01 = share(d.spare_depth_01, fresh.spare_depth_01);
                d.failure_bias_01 = share(d.failure_bias_01, fresh.failure_bias_01);
                d.scale_lines = d.scale_lines.max(1);
                d.design_id = fresh.design_id;
            }
        }
        self
    }

    /// Count retooling down in sim steps. Batches are the wrong clock: a slow line makes few, and
    /// two plants of one design would finish the same retool in half the time.
    pub fn advance_retool(&mut self, steps: u32) {
        for fac in self.by_faction.values_mut() {
            for d in fac.designs.values_mut() {
                d.retool_ticks_remaining = d.retool_ticks_remaining.saturating_sub(steps);
            }
        }
    }

    pub fn earn_dp(&mut self, slot: u8, stream: EngineeringStream, amount: f32) {
        if amount <= 0.0 {
            return;
        }
        let fac = self.ensure_faction(slot);
        fac.ensure_flow(stream);
        // Split earned DP: portion banks in pool; portion auto-applies via flow weights.
        let bank = amount * 0.45;
        let auto = amount - bank;
        *fac.pool_by_stream.entry(stream).or_insert(0.0) += bank;
        let weights = fac
            .flow_by_stream
            .get(&stream)
            .cloned()
            .unwrap_or_default();
        // Apply auto spend onto a virtual "stream aspects" held on a synthetic design key.
        let synth = format!("{STREAM_DESIGN_PREFIX}{}", stream.as_str());
        {
            let d = fac.ensure_design(&synth, stream);
            for a in EngineeringAspect::ALL {
                let w = weights.get(&a).copied().unwrap_or(0.0);
                if w > 0.0 {
                    let table = doctrine_table();
                    let steps = (auto * w) / table.dp_aspect_step_cost;
                    d.aspects.add(a, steps * table.aspect_step);
                }
            }
        }
        fac.dp_income_history.push(amount);
        if fac.dp_income_history.len() > 64 {
            fac.dp_income_history.remove(0);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn set_flow_weights(
        &mut self,
        slot: u8,
        stream: EngineeringStream,
        weights: BTreeMap<EngineeringAspect, f32>,
    ) {
        let fac = self.ensure_faction(slot);
        fac.ensure_flow(stream);
        let sum: f32 = weights.values().copied().sum::<f32>().max(1e-6);
        let mut norm = BTreeMap::new();
        for a in EngineeringAspect::ALL {
            norm.insert(a, weights.get(&a).copied().unwrap_or(0.0) / sum);
        }
        fac.flow_by_stream.insert(stream, norm);
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn spend_aspect(
        &mut self,
        slot: u8,
        design_id: &str,
        stream: EngineeringStream,
        aspect: EngineeringAspect,
        steps: u32,
    ) -> bool {
        let cost = doctrine_table().dp_aspect_step_cost * steps as f32;
        let fac = self.ensure_faction(slot);
        fac.ensure_flow(stream);
        let pool = fac.pool_by_stream.entry(stream).or_insert(0.0);
        if *pool + 1e-6 < cost {
            return false;
        }
        *pool -= cost;
        let d = fac.ensure_design(design_id, stream);
        d.aspects.add(aspect, doctrine_table().aspect_step * steps as f32);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    pub fn set_doctrine(
        &mut self,
        slot: u8,
        design_id: &str,
        stream: EngineeringStream,
        doctrine: ProductionDoctrine,
    ) {
        let fac = self.ensure_faction(slot);
        let d = fac.ensure_design(design_id, stream);
        if d.doctrine != doctrine {
            d.doctrine = doctrine;
            d.recipe_rev = d.recipe_rev.wrapping_add(1);
            d.retool_ticks_remaining = match doctrine {
                ProductionDoctrine::Prototype => 8,
                ProductionDoctrine::Iterate => 20,
                ProductionDoctrine::Mass => 35,
            };
            // Mass freeze bumps standardization slightly; iterate taxes it.
            match doctrine {
                ProductionDoctrine::Mass => d.aspects.add(EngineeringAspect::Standardization, 0.05),
                ProductionDoctrine::Iterate => {
                    d.aspects.add(EngineeringAspect::Standardization, -0.08);
                    d.spare_depth_01 = (d.spare_depth_01 * 0.85).clamp(0.0, 1.0);
                }
                ProductionDoctrine::Prototype => {}
            }
            self.revision = self.revision.wrapping_add(1);
        }
    }

    #[must_use]
    pub fn recipe_for(&self, slot: u8, design_id: &str) -> DesignRecipe {
        let Some(fac) = self.faction(slot) else {
            return DesignRecipe::default();
        };
        let Some(d) = fac.designs.get(design_id) else {
            return DesignRecipe::default();
        };
        recipe_from_design(d)
    }

    /// Add one sim step of finished output. Whole units are stamped as a batch and the fraction is
    /// kept for the next step, so nothing a slow line makes is lost.
    pub fn record_output(
        &mut self,
        slot: u8,
        design_id: &str,
        stream: EngineeringStream,
        sim_step: u64,
        amount: f32,
    ) -> Option<ProductionBatchRecord> {
        if !amount.is_finite() || amount <= 0.0 {
            return None;
        }
        let d = self.ensure_faction(slot).ensure_design(design_id, stream);
        let total = d.unrecorded_units + amount;
        let units = total.floor();
        d.unrecorded_units = total - units;
        if units < 1.0 {
            return None;
        }
        Some(self.record_production(slot, design_id, stream, sim_step, units as u32))
    }

    /// Record production volume; returns stamped batch.
    pub fn record_production(
        &mut self,
        slot: u8,
        design_id: &str,
        stream: EngineeringStream,
        sim_step: u64,
        units: u32,
    ) -> ProductionBatchRecord {
        let fac = self.ensure_faction(slot);
        let batch_id = fac.next_batch_id;
        fac.next_batch_id = fac.next_batch_id.wrapping_add(1);
        let (quality, failure_bias, recipe_rev, doctrine) = {
            let d = fac.ensure_design(design_id, stream);
            d.units_produced = d.units_produced.saturating_add(units as u64);
            let recipe = recipe_from_design(d);
            // Deterministic quality sample from mean/var + unit count.
            let wobble = ((batch_id.wrapping_mul(2654435761) % 1000) as f32 / 1000.0 - 0.5)
                * recipe.quality_var
                * 2.0;
            let quality = (recipe.quality_mean + wobble).clamp(0.05, 0.98);
            d.last_batch_quality = quality;
            d.failure_bias_01 = recipe.failure_rate;
            d.spare_depth_01 = recipe.spare_availability;
            (quality, recipe.failure_rate, d.recipe_rev, d.doctrine)
        };
        // Learning DP from volume (diminishing).
        let produced = fac
            .designs
            .get(design_id)
            .map(|d| d.units_produced)
            .unwrap_or(1);
        let diminish = 1.0 / (1.0 + (produced as f32).sqrt() * 0.08);
        let doctrine_learn = fac
            .designs
            .get(design_id)
            .map(|d| match d.doctrine {
                ProductionDoctrine::Prototype => 1.6,
                ProductionDoctrine::Iterate => 1.15,
                ProductionDoctrine::Mass => 0.75,
            })
            .unwrap_or(1.0);
        let earn = doctrine_table().dp_per_unit_base * units as f32 * diminish * doctrine_learn;
        self.earn_dp(slot, stream, earn);

        let fac = self.ensure_faction(slot);
        fac.volume_history.push(
            fac.designs
                .get(design_id)
                .map(|d| d.units_produced)
                .unwrap_or(0),
        );
        if fac.volume_history.len() > 64 {
            fac.volume_history.remove(0);
        }
        let rec = ProductionBatchRecord {
            batch_id,
            design_id: design_id.into(),
            faction_slot: slot,
            quality_01: quality,
            recipe_rev,
            failure_bias,
            doctrine,
            sim_step,
        };
        fac.recent_batches.push(rec.clone());
        if fac.recent_batches.len() > 48 {
            fac.recent_batches.remove(0);
        }
        self.revision = self.revision.wrapping_add(1);
        rec
    }

    pub fn field_feedback(&mut self, slot: u8, design_id: &str, stream: EngineeringStream) {
        {
            let fac = self.ensure_faction(slot);
            let d = fac.ensure_design(design_id, stream);
            d.aspects.add(EngineeringAspect::FieldAdapt, 0.02);
        }
        self.earn_dp(slot, stream, doctrine_table().dp_field_feedback);
    }

    pub fn note_scale_line(&mut self, slot: u8, design_id: &str, stream: EngineeringStream) {
        let fac = self.ensure_faction(slot);
        let d = fac.ensure_design(design_id, stream);
        d.scale_lines = d.scale_lines.saturating_add(1);
        let rush_penalty = if d.aspects.standardization < 0.25 {
            0.08
        } else {
            0.0
        };
        d.failure_bias_01 = (d.failure_bias_01 + rush_penalty).clamp(0.0, 0.85);
        self.revision = self.revision.wrapping_add(1);
        self.earn_dp(slot, stream, 1.2);
    }
}

/// Safety clamps on recipe outputs. Named so a config change cannot leave the sim unbounded.
const RECIPE_COST_TIME_MIN: f32 = 0.45;
const RECIPE_COST_TIME_MAX: f32 = 2.2;
const RECIPE_THROUGHPUT_MIN: f32 = 0.2;
const RECIPE_THROUGHPUT_MAX: f32 = 2.5;
const RECIPE_QUALITY_MIN: f32 = 0.1;
const RECIPE_QUALITY_MAX: f32 = 0.95;
const RECIPE_VARIANCE_MIN: f32 = 0.02;
const RECIPE_VARIANCE_MAX: f32 = 0.35;
const RECIPE_FAILURE_MIN: f32 = 0.02;
const RECIPE_FAILURE_MAX: f32 = 0.75;
const RECIPE_SPARES_MIN: f32 = 0.05;
const RECIPE_SPARES_MAX: f32 = 0.98;

#[must_use]
pub fn recipe_from_design(d: &DesignEngineeringState) -> DesignRecipe {
    recipe_from_design_table(d, &doctrine_table())
}

#[must_use]
pub fn recipe_from_design_table(d: &DesignEngineeringState, table: &EngineeringDoctrineTable) -> DesignRecipe {
    let q = d.aspects.quality;
    let opt = d.aspects.optimization;
    let std = d.aspects.standardization;
    let sp = d.aspects.spares;
    let adapt = d.aspects.field_adapt;
    let learn = (d.units_produced as f32).ln_1p() * table.learn_rate;
    let lines = (d.scale_lines as f32).max(1.0);
    let base = table.doctrine(d.doctrine);

    let retool = d.retool_ticks_remaining > 0;
    let retool_mul = if retool { table.retool_cost_time_mul } else { 1.0 };

    DesignRecipe {
        cost_mul: (base.cost * (1.0 - opt * table.opt_cost) * retool_mul).clamp(RECIPE_COST_TIME_MIN, RECIPE_COST_TIME_MAX),
        time_mul: (base.time * (1.0 - opt * table.opt_time) * retool_mul).clamp(RECIPE_COST_TIME_MIN, RECIPE_COST_TIME_MAX),
        throughput_mul: (base.throughput * (1.0 + learn * table.learn_throughput + std * table.std_throughput)
            * (lines.sqrt() * table.line_sqrt_scale + table.line_bias))
            .clamp(RECIPE_THROUGHPUT_MIN, RECIPE_THROUGHPUT_MAX),
        quality_mean: (base.quality + q * table.quality_aspect + adapt * table.adapt_quality + learn * table.learn_quality
            - if retool { table.retool_quality_penalty } else { 0.0 })
            .clamp(RECIPE_QUALITY_MIN, RECIPE_QUALITY_MAX),
        quality_var: (base.variance * (1.0 - std * table.std_variance)).clamp(RECIPE_VARIANCE_MIN, RECIPE_VARIANCE_MAX),
        failure_rate: (base.failure * (1.0 - q * table.quality_fail - std * table.std_fail - adapt * table.adapt_fail)
            + d.failure_bias_01 * table.failure_bias)
            .clamp(RECIPE_FAILURE_MIN, RECIPE_FAILURE_MAX),
        spare_availability: (base.spares + sp * table.spare_aspect + std * table.std_spare
            - if matches!(d.doctrine, ProductionDoctrine::Iterate) {
                table.iterate_spare_penalty
            } else {
                0.0
            })
            .clamp(RECIPE_SPARES_MIN, RECIPE_SPARES_MAX),
        retool_active: retool,
    }
}

#[derive(Clone, Debug)]
pub enum EngineeringCmd {
    SetFlow {
        faction_slot: u8,
        stream: EngineeringStream,
        weights: BTreeMap<EngineeringAspect, f32>,
    },
    SpendAspect {
        faction_slot: u8,
        design_id: String,
        stream: EngineeringStream,
        aspect: EngineeringAspect,
        steps: u32,
    },
    SetDoctrine {
        faction_slot: u8,
        design_id: String,
        stream: EngineeringStream,
        doctrine: ProductionDoctrine,
    },
    FieldFeedback {
        faction_slot: u8,
        design_id: String,
        stream: EngineeringStream,
    },
    NoteScaleLine {
        faction_slot: u8,
        design_id: String,
        stream: EngineeringStream,
    },
    /// Supply-chain / knowledge shock: burn pool + degrade aspects.
    SupplyShock {
        faction_slot: u8,
        stream: EngineeringStream,
        pool_mul: f32,
        aspect_mul: f32,
    },
}

#[derive(Resource, Clone, Debug, Default)]
pub struct EngineeringCommandQueue {
    pub cmds: Vec<EngineeringCmd>,
}

impl EngineeringCommandQueue {
    pub fn push(&mut self, cmd: EngineeringCmd) {
        self.cmds.push(cmd);
    }
}

pub fn apply_engineering_commands_system(
    mut queue: ResMut<EngineeringCommandQueue>,
    mut book: ResMut<DesignPointBook>,
) {
    if queue.cmds.is_empty() {
        return;
    }
    let cmds = std::mem::take(&mut queue.cmds);
    for cmd in cmds {
        match cmd {
            EngineeringCmd::SetFlow {
                faction_slot,
                stream,
                weights,
            } => book.set_flow_weights(faction_slot, stream, weights),
            EngineeringCmd::SpendAspect {
                faction_slot,
                design_id,
                stream,
                aspect,
                steps,
            } => {
                let _ = book.spend_aspect(faction_slot, &design_id, stream, aspect, steps);
            }
            EngineeringCmd::SetDoctrine {
                faction_slot,
                design_id,
                stream,
                doctrine,
            } => book.set_doctrine(faction_slot, &design_id, stream, doctrine),
            EngineeringCmd::FieldFeedback {
                faction_slot,
                design_id,
                stream,
            } => book.field_feedback(faction_slot, &design_id, stream),
            EngineeringCmd::NoteScaleLine {
                faction_slot,
                design_id,
                stream,
            } => book.note_scale_line(faction_slot, &design_id, stream),
            EngineeringCmd::SupplyShock {
                faction_slot,
                stream,
                pool_mul,
                aspect_mul,
            } => {
                let fac = book.ensure_faction(faction_slot);
                if let Some(p) = fac.pool_by_stream.get_mut(&stream) {
                    *p *= pool_mul.clamp(0.0, 1.0);
                }
                for d in fac.designs.values_mut().filter(|d| d.stream == stream) {
                    d.aspects.scale_all(aspect_mul);
                    d.spare_depth_01 *= pool_mul.clamp(0.0, 1.0);
                }
                book.revision = book.revision.wrapping_add(1);
            }
        }
    }
}

/// Runs before new commands are applied, so a doctrine set this frame gets its full retool.
pub fn tick_engineering_retool_system(clock: Res<SimStepClock>, mut book: ResMut<DesignPointBook>) {
    if clock.due > 0 {
        book.advance_retool(clock.due);
    }
}

/// Passive lab DP income scaled by research capacity.
pub fn tick_engineering_lab_income_system(
    clock: Res<SimStepClock>,
    capacity: Option<Res<ResearchCapacityBook>>,
    mut book: ResMut<DesignPointBook>,
) {
    let due = clock.due;
    if due == 0 {
        return;
    }
    let due_f = due as f32;
    let mut slots: Vec<u8> = book.by_faction.keys().copied().collect();
    // The player's labs earn even when an AI faction got its row in the book first.
    if !slots.contains(&0) {
        slots.push(0);
    }
    for slot in slots {
        let rate = capacity
            .as_ref()
            .map(|c| c.capacity(slot).rate())
            .unwrap_or(1.0);
        let income = doctrine_table().dp_lab_income_per_step * due_f * rate.max(0.0);
        if income <= 0.0 {
            continue;
        }
        // Spread lab income across streams evenly (player flow still decides aspect split).
        let per = income / EngineeringStream::ALL.len() as f32;
        for stream in EngineeringStream::ALL {
            book.earn_dp(slot, stream, per);
        }
    }
}

/// Immutable UI/read snapshot — rebuilt each tick after engineering drive.
#[derive(Resource, Clone, Debug, Default)]
pub struct EngineeringFrame {
    pub revision: u64,
    pub faction_slot: u8,
    pub streams: Vec<EngineeringStreamKpi>,
    pub designs: Vec<EngineeringDesignRow>,
    pub recent_batches: Vec<ProductionBatchRecord>,
    pub dp_income_history: Vec<f32>,
    pub volume_history: Vec<u64>,
    pub filter_stream: Option<EngineeringStream>,
    pub filter_design: Option<String>,
    /// The design the window's buttons act on. Always one of [`Self::designs`], or none.
    pub selected_design: Option<String>,
    /// Design points one aspect step costs.
    pub aspect_step_cost: f32,
}

impl EngineeringFrame {
    #[must_use]
    pub fn selected_index(&self) -> Option<usize> {
        let id = self.selected_design.as_deref()?;
        self.designs.iter().position(|d| d.design_id == id)
    }

    #[must_use]
    pub fn selected_row(&self) -> Option<&EngineeringDesignRow> {
        self.designs.get(self.selected_index()?)
    }

    /// The design after (or before) the selected one, going round at the ends.
    #[must_use]
    pub fn design_beside_selected(&self, forward: bool) -> Option<String> {
        let count = self.designs.len();
        if count == 0 {
            return None;
        }
        let at = self.selected_index().unwrap_or(0);
        let next = if forward { (at + 1) % count } else { (at + count - 1) % count };
        Some(self.designs[next].design_id.clone())
    }
}

#[derive(Clone, Debug)]
pub struct EngineeringStreamKpi {
    pub stream: EngineeringStream,
    pub pool: f32,
    pub flow: BTreeMap<EngineeringAspect, f32>,
}

#[derive(Clone, Debug)]
pub struct EngineeringDesignRow {
    pub design_id: String,
    pub stream: EngineeringStream,
    pub doctrine: ProductionDoctrine,
    pub units_produced: u64,
    pub scale_lines: u32,
    pub recipe_rev: u32,
    pub last_batch_quality: f32,
    pub spare_depth_01: f32,
    pub failure_bias_01: f32,
    pub recipe: DesignRecipe,
}

pub fn publish_engineering_frame_system(
    book: Res<DesignPointBook>,
    filter: Option<Res<EngineeringUiFilter>>,
    mut frame: ResMut<EngineeringFrame>,
) {
    let slot = filter.as_ref().map(|f| f.faction_slot).unwrap_or(0);
    let filter_stream = filter.as_ref().and_then(|f| f.stream);
    let filter_design = filter.as_ref().and_then(|f| f.design_id.clone());
    frame.faction_slot = slot;
    frame.revision = book.revision;
    frame.filter_stream = filter_stream;
    frame.filter_design = filter_design.clone();
    frame.streams.clear();
    frame.designs.clear();
    frame.recent_batches.clear();
    frame.dp_income_history.clear();
    frame.volume_history.clear();
    frame.selected_design = None;
    frame.aspect_step_cost = doctrine_table().dp_aspect_step_cost;
    let Some(fac) = book.faction(slot) else {
        return;
    };
    for stream in EngineeringStream::ALL {
        if filter_stream.is_some_and(|s| s != stream) {
            continue;
        }
        let flow = fac
            .flow_by_stream
            .get(&stream)
            .cloned()
            .unwrap_or_default();
        frame.streams.push(EngineeringStreamKpi {
            stream,
            pool: fac.pool(stream),
            flow,
        });
    }
    for d in fac.plant_designs() {
        if filter_stream.is_some_and(|s| s != d.stream) {
            continue;
        }
        if filter_design
            .as_ref()
            .is_some_and(|id| id != &d.design_id)
        {
            continue;
        }
        frame.designs.push(EngineeringDesignRow {
            design_id: d.design_id.clone(),
            stream: d.stream,
            doctrine: d.doctrine,
            units_produced: d.units_produced,
            scale_lines: d.scale_lines,
            recipe_rev: d.recipe_rev,
            last_batch_quality: d.last_batch_quality,
            spare_depth_01: d.spare_depth_01,
            failure_bias_01: d.failure_bias_01,
            recipe: recipe_from_design(d),
        });
    }
    // A chosen design can drop out of the list (stream filter, another world loaded). Fall back to
    // the first row, so the buttons never act on a design the player cannot see.
    let selected = filter
        .as_ref()
        .and_then(|f| f.selected_design.clone())
        .filter(|id| frame.designs.iter().any(|d| &d.design_id == id))
        .or_else(|| frame.designs.first().map(|d| d.design_id.clone()));
    frame.selected_design = selected;
    frame.recent_batches = fac.recent_batches.clone();
    if let Some(s) = filter_stream {
        frame
            .recent_batches
            .retain(|b| fac.designs.get(&b.design_id).is_some_and(|d| d.stream == s));
    }
    if let Some(id) = &filter_design {
        frame.recent_batches.retain(|b| &b.design_id == id);
    }
    frame.dp_income_history = fac.dp_income_history.clone();
    frame.volume_history = fac.volume_history.clone();
}

/// UI filter state (written by Engineering console / tray; does not write sim ledger).
#[derive(Resource, Clone, Debug, Default)]
pub struct EngineeringUiFilter {
    pub faction_slot: u8,
    pub stream: Option<EngineeringStream>,
    pub design_id: Option<String>,
    /// Design the player picked for the doctrine and aspect buttons.
    pub selected_design: Option<String>,
    pub window_open: bool,
}

/// Request to open/focus the Engineering window (tray Pop out).
#[derive(Resource, Clone, Debug, Default)]
pub struct EngineeringWindowRequest {
    pub open: bool,
    pub focus_stream: Option<EngineeringStream>,
}

pub struct EngineeringQualityPlugin;

impl Plugin for EngineeringQualityPlugin {
    fn build(&self, app: &mut App) {
        let _ = doctrine_table();
        app.init_resource::<DesignPointBook>()
            .init_resource::<EngineeringCommandQueue>()
            .init_resource::<EngineeringFrame>()
            .init_resource::<EngineeringUiFilter>()
            .init_resource::<EngineeringWindowRequest>()
            .add_systems(
                Update,
                (
                    tick_engineering_retool_system,
                    apply_engineering_commands_system,
                    tick_engineering_lab_income_system,
                    publish_engineering_frame_system,
                )
                    .chain()
                    .in_set(ResearchSystemSet::Drive)
                    .after(super::tick_research_progress_system),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_below_one_unit_adds_up_to_batches() {
        let mut book = DesignPointBook::default();
        let batches = (1..=12)
            .filter_map(|step| book.record_output(1, "slow_line", EngineeringStream::Military, step, 0.4))
            .count();
        let d = &book.faction(1).unwrap().designs["slow_line"];
        assert_eq!((batches, d.units_produced), (4, 4), "12 x 0.4 = 4.8 units");
        assert!((d.unrecorded_units - 0.8).abs() < 1e-3, "left over {}", d.unrecorded_units);
    }

    #[test]
    fn retool_takes_its_steps_whatever_the_number_of_batches() {
        let mut book = DesignPointBook::default();
        book.set_doctrine(0, "line", EngineeringStream::Military, ProductionDoctrine::Iterate);
        for step in 1..=5 {
            book.record_production(0, "line", EngineeringStream::Military, step, 1);
        }
        let left = |book: &DesignPointBook| book.faction(0).unwrap().designs["line"].retool_ticks_remaining;
        assert_eq!(left(&book), 20);
        book.advance_retool(15);
        assert_eq!(left(&book), 5);
        book.advance_retool(15);
        assert_eq!(left(&book), 0);
        assert!(!book.recipe_for(0, "line").retool_active);
    }

    #[test]
    fn frame_selects_a_listed_design_and_falls_back_when_it_is_gone() {
        let mut book = DesignPointBook::default();
        for id in ["mfg_a", "mfg_b"] {
            book.record_production(0, id, EngineeringStream::Military, 1, 1);
        }
        let mut app = App::new();
        app.insert_resource(book)
            .init_resource::<EngineeringFrame>()
            .init_resource::<EngineeringUiFilter>()
            .add_systems(Update, publish_engineering_frame_system);
        let mut select = |id: Option<&str>| {
            app.world_mut().resource_mut::<EngineeringUiFilter>().selected_design = id.map(Into::into);
            app.update();
            app.world().resource::<EngineeringFrame>().clone()
        };
        assert_eq!(select(None).selected_design.as_deref(), Some("mfg_a"));
        let second = select(Some("mfg_b"));
        assert_eq!(second.selected_row().unwrap().design_id, "mfg_b");
        assert_eq!(second.design_beside_selected(true).as_deref(), Some("mfg_a"));
        assert_eq!(select(Some("not_built")).selected_design.as_deref(), Some("mfg_a"));
    }

    #[test]
    fn earn_allocate_raises_stream_aspects() {
        let mut book = DesignPointBook::default();
        let mut weights = BTreeMap::new();
        weights.insert(EngineeringAspect::Quality, 1.0);
        book.set_flow_weights(0, EngineeringStream::Military, weights);
        book.earn_dp(0, EngineeringStream::Military, 20.0);
        let fac = book.faction(0).unwrap();
        let synth = fac.designs.get("__stream.military").unwrap();
        assert!(
            synth.aspects.quality > 0.0,
            "auto flow should raise quality"
        );
        assert!(fac.pool(EngineeringStream::Military) > 0.0);
    }

    #[test]
    fn spend_aspect_consumes_pool() {
        let mut book = DesignPointBook::default();
        book.earn_dp(0, EngineeringStream::Power, 50.0);
        let ok = book.spend_aspect(
            0,
            "hydro_turbine",
            EngineeringStream::Power,
            EngineeringAspect::Spares,
            2,
        );
        assert!(ok);
        let d = book
            .faction(0)
            .unwrap()
            .designs
            .get("hydro_turbine")
            .unwrap();
        assert!(d.aspects.spares >= ASPECT_STEP * 2.0 - 1e-4);
    }

    #[test]
    fn mass_vs_prototype_recipe_differs() {
        let mut book = DesignPointBook::default();
        book.set_doctrine(
            0,
            "tank_a",
            EngineeringStream::Military,
            ProductionDoctrine::Mass,
        );
        let mass = book.recipe_for(0, "tank_a");
        book.set_doctrine(
            0,
            "tank_b",
            EngineeringStream::Military,
            ProductionDoctrine::Prototype,
        );
        let proto = book.recipe_for(0, "tank_b");
        assert!(
            mass.throughput_mul > proto.throughput_mul,
            "mass should out-produce prototype"
        );
        assert!(
            proto.cost_mul > mass.cost_mul,
            "prototype should cost more"
        );
    }

    #[test]
    fn production_volume_earns_dp_and_stamps_batch() {
        let mut book = DesignPointBook::default();
        let rec = book.record_production(0, "uas_body", EngineeringStream::Military, 10, 3);
        assert_eq!(rec.design_id, "uas_body");
        assert!(rec.quality_01 > 0.0);
        let fac = book.faction(0).unwrap();
        assert!(fac.designs.get("uas_body").unwrap().units_produced >= 3);
        assert!(!fac.recent_batches.is_empty());
    }

    fn sample_design(doctrine: ProductionDoctrine, retool: bool) -> DesignEngineeringState {
        let mut d = DesignEngineeringState::new("parity", EngineeringStream::Military);
        d.doctrine = doctrine;
        d.aspects.quality = 0.4;
        d.aspects.optimization = 0.3;
        d.aspects.standardization = 0.5;
        d.aspects.spares = 0.2;
        d.aspects.field_adapt = 0.1;
        d.units_produced = 12;
        d.scale_lines = 2;
        d.failure_bias_01 = 0.15;
        d.retool_ticks_remaining = if retool { 4 } else { 0 };
        d
    }

    fn recipe_before_move(d: &DesignEngineeringState) -> DesignRecipe {
        let q = d.aspects.quality;
        let opt = d.aspects.optimization;
        let std = d.aspects.standardization;
        let sp = d.aspects.spares;
        let adapt = d.aspects.field_adapt;
        let learn = (d.units_produced as f32).ln_1p() * 0.04;
        let lines = (d.scale_lines as f32).max(1.0);
        let (cost_b, time_b, thru_b, q_b, var_b, fail_b, spare_b) = match d.doctrine {
            ProductionDoctrine::Prototype => (1.45, 1.55, 0.45, 0.62, 0.22, 0.22, 0.18),
            ProductionDoctrine::Iterate => (1.2, 1.25, 0.75, 0.58, 0.18, 0.18, 0.28),
            ProductionDoctrine::Mass => (0.85, 0.8, 1.15, 0.52, 0.08, 0.1, 0.55),
        };
        let retool = d.retool_ticks_remaining > 0;
        let retool_mul = if retool { 1.25 } else { 1.0 };
        DesignRecipe {
            cost_mul: (cost_b * (1.0 - opt * 0.25) * retool_mul).clamp(0.45, 2.2),
            time_mul: (time_b * (1.0 - opt * 0.2) * retool_mul).clamp(0.45, 2.2),
            throughput_mul: (thru_b * (1.0 + learn * 0.5 + std * 0.25) * (lines.sqrt() * 0.35 + 0.65)).clamp(0.2, 2.5),
            quality_mean: (q_b + q * 0.35 + adapt * 0.1 + learn * 0.15 - if retool { 0.08 } else { 0.0 }).clamp(0.1, 0.95),
            quality_var: (var_b * (1.0 - std * 0.6)).clamp(0.02, 0.35),
            failure_rate: (fail_b * (1.0 - q * 0.35 - std * 0.25 - adapt * 0.15) + d.failure_bias_01 * 0.35).clamp(0.02, 0.75),
            spare_availability: (spare_b + sp * 0.4 + std * 0.25
                - if matches!(d.doctrine, ProductionDoctrine::Iterate) { 0.12 } else { 0.0 })
                .clamp(0.05, 0.98),
            retool_active: retool,
        }
    }

    fn recipes_equal(a: &DesignRecipe, b: &DesignRecipe) -> bool {
        a.cost_mul == b.cost_mul
            && a.time_mul == b.time_mul
            && a.throughput_mul == b.throughput_mul
            && a.quality_mean == b.quality_mean
            && a.quality_var == b.quality_var
            && a.failure_rate == b.failure_rate
            && a.spare_availability == b.spare_availability
            && a.retool_active == b.retool_active
    }

    #[test]
    fn recipe_matches_the_figures_used_before_the_config_move() {
        set_doctrine_table(EngineeringDoctrineTable::default());
        for doctrine in [ProductionDoctrine::Prototype, ProductionDoctrine::Iterate, ProductionDoctrine::Mass] {
            for retool in [false, true] {
                let d = sample_design(doctrine, retool);
                assert!(recipes_equal(&recipe_from_design(&d), &recipe_before_move(&d)), "{doctrine:?} retool={retool}");
            }
        }
    }

    #[test]
    fn changing_one_doctrine_figure_changes_only_its_term() {
        let mut table = EngineeringDoctrineTable::default();
        let d = sample_design(ProductionDoctrine::Mass, false);
        let before = recipe_from_design_table(&d, &table);
        table.doctrines.iter_mut().find(|row| row.doctrine == ProductionDoctrine::Mass).unwrap().cost = 1.7;
        let after = recipe_from_design_table(&d, &table);
        assert_ne!(after.cost_mul, before.cost_mul);
        assert_eq!(after.time_mul, before.time_mul);
        assert_eq!(after.throughput_mul, before.throughput_mul);
        assert_eq!(after.quality_mean, before.quality_mean);
    }

    #[test]
    fn a_doctrine_file_with_a_missing_field_loads() {
        let text = r#"(schema_version: 1, table_id: "engineering_doctrine_v1")"#;
        let table = parse_engineering_doctrine(text).expect("missing fields take defaults");
        let d = sample_design(ProductionDoctrine::Mass, false);
        assert!(recipes_equal(&recipe_from_design_table(&d, &table), &recipe_before_move(&d)));
    }

    #[test]
    fn doctrine_retool_tax_on_switch() {
        let mut book = DesignPointBook::default();
        book.set_doctrine(
            0,
            "truck",
            EngineeringStream::Logistics,
            ProductionDoctrine::Mass,
        );
        book.set_doctrine(
            0,
            "truck",
            EngineeringStream::Logistics,
            ProductionDoctrine::Iterate,
        );
        let d = book.faction(0).unwrap().designs.get("truck").unwrap();
        assert!(d.retool_ticks_remaining > 0);
        assert_eq!(d.doctrine, ProductionDoctrine::Iterate);
    }
}
