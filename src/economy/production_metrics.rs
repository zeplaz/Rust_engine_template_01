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
    /// Final completed tick for each active refinery recipe, keyed by site entity.
    pub refinery_by_entity: HashMap<Entity, RefineryTickMeasurement>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefineryLimit {
    ProcessCapacity,
    CrudeSupply,
    Workforce,
    Power,
    OutputRoom,
}

/// One completed tick of the active recipe. A batch is one flow unit of crude processed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RefineryTickMeasurement {
    pub tick: u64,
    pub processed: f32,
    /// Gasoline, Diesel, JetFuel and Residue produced in the same tick.
    pub products: [f32; 4],
    pub process_capacity: f32,
    pub crude_supply: f32,
    /// Fully supplied inputs impose no separate bound.
    pub staffed_capacity: Option<f32>,
    pub powered_capacity: Option<f32>,
    pub output_room: f32,
}

impl RefineryTickMeasurement {
    fn bounds(&self) -> impl Iterator<Item = (RefineryLimit, f32)> {
        [
            (RefineryLimit::ProcessCapacity, Some(self.process_capacity)),
            (RefineryLimit::CrudeSupply, Some(self.crude_supply)),
            (RefineryLimit::Workforce, self.staffed_capacity),
            (RefineryLimit::Power, self.powered_capacity),
            (RefineryLimit::OutputRoom, Some(self.output_room)),
        ]
        .into_iter()
        .filter_map(|(stage, bound)| bound.map(|bound| (stage, bound)))
    }

    pub fn limiting_stages(&self) -> impl Iterator<Item = RefineryLimit> {
        let minimum = self.bounds().map(|(_, bound)| bound).fold(f32::INFINITY, f32::min);
        self.bounds().filter_map(move |(stage, bound)| {
            ((bound - minimum).abs() <= 4.0 * f32::EPSILON * minimum.abs().max(1.0))
                .then_some(stage)
        })
    }
}
#[derive(Resource, Default)]
pub struct ManufacturingProductionMeasurements {
    pub by_entity: HashMap<Entity, ProductionMeasurement>,
}
