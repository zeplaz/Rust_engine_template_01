//! Actual writer deltas over the reported simulation tick window.
use bevy::prelude::*;
use std::collections::{BTreeMap, HashMap};
#[derive(Clone, Debug, Default)]
pub struct ProductionMeasurement {
    pub tick: u64,
    pub ticks: u32,
    pub produced_by_tag: BTreeMap<String, f32>,
    /// None means consumption is not modelled by this writer.
    pub consumed_by_tag: Option<BTreeMap<String, f32>>,
}
#[derive(Resource, Default)]
pub struct FlowProductionMeasurements {
    pub by_entity: HashMap<Entity, ProductionMeasurement>,
}
#[derive(Resource, Default)]
pub struct ManufacturingProductionMeasurements {
    pub by_entity: HashMap<Entity, ProductionMeasurement>,
}
