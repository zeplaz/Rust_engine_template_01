//! DR-3 — UAS final-assembly line: plant builds one air-vehicle catalog id; retool delay on switch.
//!
//! Sole writers: [`tick_uas_assembly_retool_system`] (retool countdown / commit) and
//! [`super::manufacturing_plugin::tick_manufacturing_nodes`] (credits buffers while not retooling).
//! Never mutates combat packages — plant stock only.

use bevy::prelude::*;

use crate::systems::sim_control::SimStepClock;

/// Default product when a UAS assembly plant activates (DR-0 catalog id).
pub const UAS_DEFAULT_PRODUCT_ID: &str = "owa_prop_g1";
/// Second generation used by retool tests / doctrine upgrades.
pub const UAS_G2_PRODUCT_ID: &str = "owa_prop_g2";
/// Sim steps to retool between catalog generations (1 Hz clock).
pub const UAS_DEFAULT_RETOOL_TICKS: u32 = 60;

/// Plant-local assembly target. Attach with [`ManufacturingNode`] on `uas_final_assembly`.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct UasAssemblyLine {
    /// Catalog id currently being built (credits go here).
    pub active_catalog_id: String,
    /// When set, plant is retooling toward this id.
    pub pending_catalog_id: Option<String>,
    pub retool_ticks_remaining: u32,
}

impl Default for UasAssemblyLine {
    fn default() -> Self {
        Self::new(UAS_DEFAULT_PRODUCT_ID)
    }
}

impl UasAssemblyLine {
    #[must_use]
    pub fn new(active_catalog_id: impl Into<String>) -> Self {
        Self {
            active_catalog_id: active_catalog_id.into(),
            pending_catalog_id: None,
            retool_ticks_remaining: 0,
        }
    }

    #[must_use]
    pub fn is_retooling(&self) -> bool {
        self.retool_ticks_remaining > 0 || self.pending_catalog_id.is_some()
    }

    /// Queue a generation switch. Returns false if already on `next` or same pending.
    pub fn request_retool(&mut self, next: impl Into<String>, retool_ticks: u32) -> bool {
        let next = next.into();
        if next.is_empty() || next == self.active_catalog_id {
            return false;
        }
        if self.pending_catalog_id.as_deref() == Some(next.as_str()) {
            return false;
        }
        self.pending_catalog_id = Some(next);
        self.retool_ticks_remaining = retool_ticks.max(1);
        true
    }
}

/// Countdown retool; on zero, commit pending → active (production pauses while retooling).
pub fn tick_uas_assembly_retool_system(
    clock: Res<SimStepClock>,
    mut lines: Query<&mut UasAssemblyLine>,
) {
    let due = clock.due;
    if due == 0 {
        return;
    }
    for mut line in &mut lines {
        if line.retool_ticks_remaining == 0 {
            continue;
        }
        line.retool_ticks_remaining = line.retool_ticks_remaining.saturating_sub(due);
        if line.retool_ticks_remaining == 0 {
            if let Some(next) = line.pending_catalog_id.take() {
                line.active_catalog_id = next;
            }
        }
    }
}

/// Bundle helper for activation (final-assembly plants only).
#[must_use]
pub fn uas_assembly_line_for_catalog(building_catalog_id: &str) -> Option<UasAssemblyLine> {
    match building_catalog_id {
        "uas_final_assembly" | "uas_assembly_plant" => Some(UasAssemblyLine::default()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::sim_control::{
        SimControlSystemSet, SimStepClockPlugin, SimTimeMicros, SIM_STEP_MICROS,
    };

    fn step_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<SimTimeMicros>()
            .add_plugins(SimStepClockPlugin)
            .add_systems(
                Update,
                tick_uas_assembly_retool_system.after(SimControlSystemSet::AdvanceSimTick),
            );
        app.update();
        app
    }

    fn step(app: &mut App) {
        app.world_mut().resource_mut::<SimTimeMicros>().0 += SIM_STEP_MICROS;
        app.update();
    }

    #[test]
    fn retool_switches_active_after_delay() {
        let mut app = step_app();
        let e = app
            .world_mut()
            .spawn(UasAssemblyLine::new(UAS_DEFAULT_PRODUCT_ID))
            .id();
        {
            let mut line = app.world_mut().get_mut::<UasAssemblyLine>(e).unwrap();
            assert!(line.request_retool(UAS_G2_PRODUCT_ID, 3));
            assert!(line.is_retooling());
            assert_eq!(line.active_catalog_id, UAS_DEFAULT_PRODUCT_ID);
        }
        for _ in 0..3 {
            step(&mut app);
        }
        let line = app.world().get::<UasAssemblyLine>(e).unwrap();
        assert!(!line.is_retooling());
        assert_eq!(line.active_catalog_id, UAS_G2_PRODUCT_ID);
        assert!(line.pending_catalog_id.is_none());
    }

    #[test]
    fn request_retool_rejects_same_id() {
        let mut line = UasAssemblyLine::new("owa_prop_g1");
        assert!(!line.request_retool("owa_prop_g1", 10));
        assert_eq!(line.retool_ticks_remaining, 0);
    }
}
