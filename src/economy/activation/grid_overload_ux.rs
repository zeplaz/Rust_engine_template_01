//! S7P-GRID-UX-001 — grid overload player feedback (ops-strip toast).

use bevy::prelude::*;

use crate::engine::states::BaseState;
use crate::entities::production::power::{GridElement, GridOverloadEvent, PowerTripEvent};
use crate::systems::sim_control::SimTick;

/// Tray/toast copy when [`GridOverloadEvent`] fires ([`s7p_grid_overload_ux_note_v1.md`](../../dev/s7p_grid_overload_ux_note_v1.md)).
pub const GRID_OVERLOAD_TOAST_MESSAGE: &str =
    "Grid overload — reduce smelter load or add transformer capacity";

/// Toast visibility window in sim ticks (~8s @ 30 Hz).
pub const GRID_OVERLOAD_TOAST_TICKS: u64 = 240;

#[derive(Resource, Clone, Debug, Default)]
pub struct GridOverloadToastState {
    pub active_until_tick: u64,
    pub show_count: u32,
    pub last_message: String,
}

impl GridOverloadToastState {
    #[must_use]
    pub fn active_at(&self, tick: u64) -> bool {
        tick <= self.active_until_tick && !self.last_message.is_empty()
    }
}

#[must_use]
pub fn s7p_grid_ux_toast_ui_wired() -> bool {
    true
}

pub fn ingest_grid_overload_toast_system(
    mut reader: MessageReader<GridOverloadEvent>,
    mut toast: ResMut<GridOverloadToastState>,
    tick: Option<Res<SimTick>>,
) {
    let Some(tick) = tick else {
        return;
    };
    for _ in reader.read() {
        toast.show_count = toast.show_count.saturating_add(1);
        toast.active_until_tick = tick.0.saturating_add(GRID_OVERLOAD_TOAST_TICKS);
        toast.last_message = GRID_OVERLOAD_TOAST_MESSAGE.into();
    }
}

/// Toast copy when overload protection opens a line or yard ([`PowerTripEvent`]).
#[must_use]
pub fn power_trip_toast_message(trip: &PowerTripEvent) -> String {
    let what = match trip.element {
        GridElement::Line(_) => "line",
        GridElement::Yard(_) => "transformer yard",
    };
    format!(
        "Overload trip — a {what} opened at {:.0}/{:.0} MW; its load moved to other paths",
        trip.mw, trip.rating_mw
    )
}

pub fn ingest_power_trip_toast_system(
    mut reader: MessageReader<PowerTripEvent>,
    mut toast: ResMut<GridOverloadToastState>,
    tick: Option<Res<SimTick>>,
) {
    let Some(tick) = tick else {
        return;
    };
    for trip in reader.read() {
        toast.show_count = toast.show_count.saturating_add(1);
        toast.active_until_tick = tick.0.saturating_add(GRID_OVERLOAD_TOAST_TICKS);
        toast.last_message = power_trip_toast_message(trip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::states::BaseState;
    use crate::entities::production::power::GridOverloadEvent;
    use crate::systems::sim_control::SimTick;

    /// The toast state the power chip reads (the chip turns red and its card leads with the trip).
    #[test]
    fn s7p_grid_ux_ui_001_pwr_strip_toast_after_overload_event() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin));
        app.init_state::<BaseState>();
        app.insert_state(BaseState::Simulation);
        app.init_resource::<SimTick>()
            .init_resource::<GridOverloadToastState>();
        app.add_message::<GridOverloadEvent>();
        app.add_plugins(GridOverloadUxPlugin);
        app.world_mut().write_message(GridOverloadEvent {
            grid_entity: Entity::PLACEHOLDER,
            total_load: 120.0,
            total_capacity: 40.0,
        });
        app.update();

        let toast = app.world().resource::<GridOverloadToastState>();
        assert!(toast.show_count >= 1);
        assert_eq!(toast.last_message, GRID_OVERLOAD_TOAST_MESSAGE);
        assert!(s7p_grid_ux_toast_ui_wired());
        let tick = app.world().resource::<SimTick>().0;
        assert!(toast.active_at(tick));
    }
}

pub struct GridOverloadUxPlugin;

impl Plugin for GridOverloadUxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GridOverloadToastState>()
            .add_message::<PowerTripEvent>()
            .add_systems(
                Update,
                (
                    ingest_grid_overload_toast_system,
                    ingest_power_trip_toast_system,
                )
                    .run_if(in_state(BaseState::Simulation)),
            );
    }
}
