//! AD-1 — air-defence counters + catalog plugin.
//!
//! The threat catalog itself is the unified DR-0 air-vehicle catalog
//! ([`super::air_vehicle_catalog`], `assets/configs/combat/air_vehicles_v1.ron`); this plugin
//! loads it once at startup (sole writer) next to the AD dump counters.

use std::collections::BTreeMap;

use bevy::prelude::*;

use super::air_vehicle_catalog::load_air_vehicle_catalog;

/// AD-1 dump counters — launched / leaked (impacted) by class. Detected/engaged fill in AD-2+.
#[derive(Resource, Clone, Debug, Default)]
pub struct AirDefenseCounters {
    pub launched_by_class: BTreeMap<String, u64>,
    pub leaked_by_class: BTreeMap<String, u64>,
    pub intercepted_by_class: BTreeMap<String, u64>,
    pub detected: u64,
    pub engaged: u64,
}

impl AirDefenseCounters {
    pub fn note_launch(&mut self, class_id: &str) {
        *self.launched_by_class.entry(class_id.into()).or_insert(0) += 1;
    }

    pub fn note_leak(&mut self, class_id: &str) {
        *self.leaked_by_class.entry(class_id.into()).or_insert(0) += 1;
    }

    pub fn note_intercept(&mut self, class_id: &str) {
        *self.intercepted_by_class.entry(class_id.into()).or_insert(0) += 1;
    }

    #[must_use]
    pub fn launched_total(&self) -> u64 {
        self.launched_by_class.values().sum()
    }

    #[must_use]
    pub fn leaked_total(&self) -> u64 {
        self.leaked_by_class.values().sum()
    }
}

pub struct MissileCatalogPlugin;

impl Plugin for MissileCatalogPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(load_air_vehicle_catalog())
            .init_resource::<AirDefenseCounters>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_tally_launch_and_leak() {
        let mut c = AirDefenseCounters::default();
        c.note_launch("cruise_subsonic");
        c.note_launch("cruise_subsonic");
        c.note_leak("cruise_subsonic");
        assert_eq!(c.launched_total(), 2);
        assert_eq!(c.leaked_total(), 1);
    }
}
